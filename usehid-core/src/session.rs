//! Process-local asynchronous jobs backed by one thread-owned [`AgentHID`].
//!
//! Queue acceptance is not action validation or desktop submission. Closing a
//! session cancels queued work, waits for running cleanup, and joins the worker
//! before returning, so no detached worker can mutate the desktop afterwards.

use crate::agent::{AgentErrorCode, AgentHID, AgentResult};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct JobId(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EventCursor(pub u64);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SessionConfig {
    pub max_queued_jobs: usize,
    pub max_retained_jobs: usize,
    pub max_retained_events: usize,
    pub result_ttl: Duration,
}

impl Default for SessionConfig {
    fn default() -> Self {
        Self {
            max_queued_jobs: 64,
            max_retained_jobs: 128,
            max_retained_events: 256,
            result_ttl: Duration::from_secs(60),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum JobStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Cancelled,
}

impl JobStatus {
    pub fn is_terminal(self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed | Self::Cancelled)
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct JobSnapshot {
    pub id: JobId,
    pub status: JobStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CancelJobStatus {
    Signalled,
    AlreadySignalled,
    NotCancellable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelJobOutcome {
    pub id: JobId,
    pub status: CancelJobStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionEventKind {
    Accepted,
    Started,
    Terminal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionEvent {
    pub sequence: u64,
    pub kind: SessionEventKind,
    pub job: JobSnapshot,
    /// Executed jobs embed the original receipt without flattening it. Jobs
    /// cancelled before starting have no synthetic [`AgentResult`].
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<AgentResult>,
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SessionError {
    #[error("invalid session configuration: {0}")]
    InvalidConfig(String),
    #[error("session is closed")]
    Closed,
    #[error("job queue is full")]
    QueueFull,
    #[error("unknown job: {0:?}")]
    JobNotFound(JobId),
    #[error("job result is not available before its terminal event: {0:?}")]
    JobPending(JobId),
    #[error("job was cancelled before execution and has no result: {0:?}")]
    NoResult(JobId),
    #[error("job result expired: {0:?}")]
    JobExpired(JobId),
    #[error("event cursor expired: {0:?}")]
    EventCursorExpired(EventCursor),
    #[error("a running session job must contain an act with an action_id")]
    NotCancellable,
    #[error("session worker failed: {0}")]
    WorkerFailed(String),
}

impl SessionError {
    pub fn code(&self) -> &str {
        match self {
            Self::InvalidConfig(_) => "invalid_params",
            Self::Closed => "closed",
            Self::QueueFull => "queue_full",
            Self::JobNotFound(_) => "job_not_found",
            Self::JobPending(_) => "job_pending",
            Self::NoResult(_) => "no_result",
            Self::JobExpired(_) | Self::EventCursorExpired(_) => "expired",
            Self::NotCancellable => "not_cancellable",
            Self::WorkerFailed(_) => "worker_failed",
        }
    }
}

impl From<&SessionError> for AgentErrorCode {
    fn from(error: &SessionError) -> Self {
        match error {
            SessionError::InvalidConfig(_) => Self::InvalidParams,
            SessionError::QueueFull | SessionError::WorkerFailed(_) => Self::Busy,
            SessionError::Closed
            | SessionError::JobNotFound(_)
            | SessionError::JobPending(_)
            | SessionError::NoResult(_)
            | SessionError::JobExpired(_)
            | SessionError::EventCursorExpired(_)
            | SessionError::NotCancellable => Self::InvalidParams,
        }
    }
}

type Result<T> = std::result::Result<T, SessionError>;

#[cfg(test)]
type TestExecutor = Arc<Mutex<Box<dyn FnMut(&str) -> AgentResult + Send>>>;

struct Job {
    request: String,
    status: JobStatus,
    result: Option<AgentResult>,
    completed_at: Option<Instant>,
    cancel_requested: bool,
}

struct StoredEvent {
    event: SessionEvent,
    // A TTL beyond the monotonic clock's range is retained until capacity eviction.
    expires_at: Option<Instant>,
}

struct State {
    queue: VecDeque<JobId>,
    jobs: HashMap<JobId, Job>,
    events: VecDeque<StoredEvent>,
    next_job: u64,
    next_event: u64,
    running: Option<JobId>,
    closed: bool,
    worker_finished: bool,
    worker_joined: bool,
    worker_error: Option<String>,
}

struct Shared {
    state: Mutex<State>,
    wake: Condvar,
    config: SessionConfig,
    #[cfg(test)]
    test_executor: Option<TestExecutor>,
}

/// A FIFO worker with bounded pending jobs and expiring result/event storage.
/// All HID calls, active-action cleanup, and `AgentHID` drop stay on its worker.
pub struct AgentSession {
    shared: Arc<Shared>,
    worker: Mutex<Option<JoinHandle<()>>>,
}

impl AgentSession {
    pub fn new() -> Self {
        Self::with_config(SessionConfig::default())
            .expect("default AgentSession configuration is valid")
    }

    pub fn with_config(config: SessionConfig) -> Result<Self> {
        Self::build(
            config,
            #[cfg(test)]
            None,
        )
    }

    #[cfg(test)]
    fn with_executor(
        config: SessionConfig,
        executor: impl FnMut(&str) -> AgentResult + Send + 'static,
    ) -> Result<Self> {
        Self::build(config, Some(Arc::new(Mutex::new(Box::new(executor)))))
    }

    fn build(
        config: SessionConfig,
        #[cfg(test)] test_executor: Option<TestExecutor>,
    ) -> Result<Self> {
        if config.max_queued_jobs == 0
            || config.max_retained_jobs == 0
            || config.max_retained_events == 0
            || config.result_ttl.is_zero()
        {
            return Err(SessionError::InvalidConfig(
                "queue, job/event retention, and result TTL must all be nonzero".into(),
            ));
        }
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                queue: VecDeque::new(),
                jobs: HashMap::new(),
                events: VecDeque::new(),
                next_job: 1,
                next_event: 1,
                running: None,
                closed: false,
                worker_finished: false,
                worker_joined: false,
                worker_error: None,
            }),
            wake: Condvar::new(),
            config,
            #[cfg(test)]
            test_executor,
        });
        let worker_shared = Arc::clone(&shared);
        let worker = std::thread::Builder::new()
            .name("usehid-agent-session".into())
            .spawn(move || {
                if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    worker_main(Arc::clone(&worker_shared))
                }))
                .is_err()
                {
                    fail_worker(&worker_shared, "worker thread panicked".into());
                }
            })
            .map_err(|error| SessionError::WorkerFailed(error.to_string()))?;
        Ok(Self {
            shared,
            worker: Mutex::new(Some(worker)),
        })
    }

    /// Queue one existing Agent v1 JSON request. No schema validation occurs
    /// until this job executes, and acceptance does not mean input was emitted.
    pub fn submit(&self, request: impl Into<String>) -> Result<JobId> {
        let mut state = lock(&self.shared.state)?;
        if state.closed {
            return Err(SessionError::Closed);
        }
        check_worker(&state)?;
        if state.queue.len() >= self.shared.config.max_queued_jobs {
            return Err(SessionError::QueueFull);
        }
        let id = JobId(state.next_job);
        state.next_job = state
            .next_job
            .checked_add(1)
            .ok_or_else(|| SessionError::WorkerFailed("job ID space exhausted".into()))?;
        state.jobs.insert(
            id,
            Job {
                request: request.into(),
                status: JobStatus::Queued,
                result: None,
                completed_at: None,
                cancel_requested: false,
            },
        );
        state.queue.push_back(id);
        let job = snapshot(id, &state)?;
        push_event(
            &mut state,
            SessionEventKind::Accepted,
            job,
            None,
            self.shared.config,
        );
        collect_expired(&mut state, self.shared.config);
        self.shared.wake.notify_all();
        Ok(id)
    }

    pub fn job_status(&self, id: JobId) -> Result<JobSnapshot> {
        let mut state = lock(&self.shared.state)?;
        collect_expired(&mut state, self.shared.config);
        snapshot(id, &state)
    }

    /// Return an executed job's receipt while retained. Queued cancellations
    /// return [`SessionError::NoResult`] because no core request was executed.
    pub fn result(&self, id: JobId) -> Result<AgentResult> {
        let mut state = lock(&self.shared.state)?;
        collect_expired(&mut state, self.shared.config);
        let job = state.jobs.get(&id).ok_or_else(|| missing_job(&state, id))?;
        if !job.status.is_terminal() {
            return Err(SessionError::JobPending(id));
        }
        job.result.clone().ok_or(SessionError::NoResult(id))
    }

    /// Wait only for the caller's deadline. A timeout returns the current
    /// queued/running status and never cancels the job implicitly.
    pub fn wait_for(&self, id: JobId, timeout: Option<Duration>) -> Result<JobSnapshot> {
        let deadline = timeout.and_then(|timeout| Instant::now().checked_add(timeout));
        let mut state = lock(&self.shared.state)?;
        loop {
            collect_expired(&mut state, self.shared.config);
            let current = snapshot(id, &state)?;
            if current.status.is_terminal() {
                return Ok(current);
            }
            if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                return Ok(current);
            }
            check_worker(&state)?;
            state = wait(&self.shared, state, deadline)?;
        }
    }

    /// Return events strictly after `cursor`. Sequence zero is the beginning
    /// of the session, but it expires once those events leave the replay window.
    pub fn next_event(
        &self,
        cursor: EventCursor,
        timeout: Option<Duration>,
    ) -> Result<Vec<SessionEvent>> {
        let deadline = timeout.and_then(|timeout| Instant::now().checked_add(timeout));
        let mut state = lock(&self.shared.state)?;
        loop {
            collect_expired(&mut state, self.shared.config);
            if !state.events.is_empty() {
                let oldest = state.events.front().map_or(1, |event| event.event.sequence);
                if cursor.0 < oldest - 1 {
                    return Err(SessionError::EventCursorExpired(cursor));
                }
                let events = state
                    .events
                    .iter()
                    .filter(|event| event.event.sequence > cursor.0)
                    .map(|event| event.event.clone())
                    .collect::<Vec<_>>();
                if !events.is_empty() {
                    return Ok(events);
                }
            } else if cursor.0 < state.next_event - 1 {
                return Err(SessionError::EventCursorExpired(cursor));
            }
            if cursor.0 >= state.next_event {
                return Err(SessionError::WorkerFailed(
                    "event cursor is ahead of this session".into(),
                ));
            }
            if deadline.is_some_and(|deadline| Instant::now() >= deadline) {
                return Ok(Vec::new());
            }
            if state.closed && state.worker_finished {
                return Ok(Vec::new());
            }
            check_worker(&state)?;
            state = wait(&self.shared, state, deadline)?;
        }
    }

    pub fn cancel_job(&self, id: JobId) -> Result<CancelJobOutcome> {
        let mut state = lock(&self.shared.state)?;
        let status = state
            .jobs
            .get(&id)
            .ok_or_else(|| missing_job(&state, id))?
            .status;
        match status {
            JobStatus::Queued => {
                let job = state.jobs.get_mut(&id).expect("checked job exists");
                let status = if job.cancel_requested {
                    CancelJobStatus::AlreadySignalled
                } else {
                    job.cancel_requested = true;
                    CancelJobStatus::Signalled
                };
                Ok(CancelJobOutcome { id, status })
            }
            JobStatus::Running => {
                let request = state
                    .jobs
                    .get(&id)
                    .expect("checked job exists")
                    .request
                    .clone();
                let action_id = active_action_id(&request)?;
                drop(state);
                let outcome = AgentHID::cancel_action(&action_id);
                let status = match outcome.cancel.map(|cancel| cancel.status) {
                    Some(crate::engine::CancelStatus::Signalled) => CancelJobStatus::Signalled,
                    Some(crate::engine::CancelStatus::AlreadySignalled) => {
                        CancelJobStatus::AlreadySignalled
                    }
                    _ => CancelJobStatus::NotCancellable,
                };
                Ok(CancelJobOutcome { id, status })
            }
            _ => Ok(CancelJobOutcome {
                id,
                status: CancelJobStatus::NotCancellable,
            }),
        }
    }

    /// Idempotent and safe to race with other close calls. No new job can pass
    /// the closed check after this method starts the close transition.
    pub fn close(&self) -> Result<()> {
        let handle = {
            let mut state = lock(&self.shared.state)?;
            if !state.closed {
                state.closed = true;
                let queued = state.queue.drain(..).collect::<Vec<_>>();
                for id in queued {
                    finish_cancelled(&mut state, id, self.shared.config);
                }
                collect_expired(&mut state, self.shared.config);
            }
            self.shared.wake.notify_all();
            let mut worker = lock(&self.worker)?;
            worker.take()
        };
        let joined = if let Some(handle) = handle {
            let result = handle.join();
            let mut state = lock(&self.shared.state)?;
            state.worker_finished = true;
            state.worker_joined = true;
            self.shared.wake.notify_all();
            result
        } else {
            Ok(())
        };
        let mut state = lock(&self.shared.state)?;
        while !state.worker_joined {
            state = self
                .shared
                .wake
                .wait(state)
                .map_err(|_| SessionError::WorkerFailed("session lock poisoned".into()))?;
        }
        joined.map_err(|_| SessionError::WorkerFailed("worker thread panicked".into()))?;
        check_worker(&state)
    }
}

impl Default for AgentSession {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AgentSession {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

fn lock<T>(mutex: &Mutex<T>) -> Result<MutexGuard<'_, T>> {
    mutex
        .lock()
        .map_err(|_| SessionError::WorkerFailed("session lock poisoned".into()))
}

fn wait<'a>(
    shared: &Shared,
    state: MutexGuard<'a, State>,
    deadline: Option<Instant>,
) -> Result<MutexGuard<'a, State>> {
    let result = match deadline {
        Some(deadline) => {
            let duration = deadline.saturating_duration_since(Instant::now());
            shared
                .wake
                .wait_timeout(state, duration)
                .map(|(state, _)| state)
                .map_err(|_| SessionError::WorkerFailed("session lock poisoned".into()))
        }
        None => shared
            .wake
            .wait(state)
            .map_err(|_| SessionError::WorkerFailed("session lock poisoned".into())),
    };
    result.map_err(|_| SessionError::WorkerFailed("session lock poisoned".into()))
}

fn check_worker(state: &State) -> Result<()> {
    if let Some(error) = &state.worker_error {
        Err(SessionError::WorkerFailed(error.clone()))
    } else {
        Ok(())
    }
}

fn missing_job(state: &State, id: JobId) -> SessionError {
    if id.0 == 0 || id.0 >= state.next_job {
        SessionError::JobNotFound(id)
    } else {
        SessionError::JobExpired(id)
    }
}

fn snapshot(id: JobId, state: &State) -> Result<JobSnapshot> {
    let job = state.jobs.get(&id).ok_or_else(|| missing_job(state, id))?;
    Ok(JobSnapshot {
        id,
        status: job.status,
    })
}

fn push_event(
    state: &mut State,
    kind: SessionEventKind,
    job: JobSnapshot,
    result: Option<AgentResult>,
    config: SessionConfig,
) {
    let sequence = state.next_event;
    state.next_event += 1;
    state.events.push_back(StoredEvent {
        event: SessionEvent {
            sequence,
            kind,
            job,
            result,
        },
        expires_at: Instant::now().checked_add(config.result_ttl),
    });
}

fn finish_cancelled(state: &mut State, id: JobId, config: SessionConfig) {
    if let Some(job) = state.jobs.get_mut(&id) {
        job.status = JobStatus::Cancelled;
        job.completed_at = Some(Instant::now());
    }
    let job = JobSnapshot {
        id,
        status: JobStatus::Cancelled,
    };
    push_event(state, SessionEventKind::Terminal, job, None, config);
}

fn collect_expired(state: &mut State, config: SessionConfig) {
    let now = Instant::now();
    while state.events.front().is_some_and(|event| {
        event.expires_at.is_some_and(|expires_at| expires_at <= now)
            || state.events.len() > config.max_retained_events
    }) {
        state.events.pop_front();
    }
    let mut terminal = state
        .jobs
        .iter()
        .filter(|(_, job)| job.status.is_terminal())
        .map(|(id, job)| {
            (
                *id,
                job.completed_at.expect("terminal job has completion time"),
            )
        })
        .collect::<Vec<_>>();
    terminal.sort_by_key(|(_, completed)| *completed);
    let excess = terminal
        .iter()
        .take(terminal.len().saturating_sub(config.max_retained_jobs))
        .map(|(id, _)| *id)
        .collect::<Vec<_>>();
    let remove = excess
        .into_iter()
        .chain(
            terminal
                .into_iter()
                .filter_map(|(id, completed)| (now - completed > config.result_ttl).then_some(id)),
        )
        .collect::<Vec<_>>();
    for id in remove {
        state.jobs.remove(&id);
    }
}

fn worker_main(shared: Arc<Shared>) {
    let mut agent = AgentHID::new();
    #[cfg(test)]
    agent.intercept_desktop_mutations_for_test();
    #[cfg(test)]
    let executor = shared.test_executor.clone();
    loop {
        let next = {
            let Ok(mut state) = shared.state.lock() else {
                return;
            };
            loop {
                if let Some(id) = state.queue.pop_front() {
                    if state.jobs.get(&id).is_some_and(|job| job.cancel_requested) {
                        finish_cancelled(&mut state, id, shared.config);
                        shared.wake.notify_all();
                        continue;
                    }
                    state.running = Some(id);
                    if let Some(job) = state.jobs.get_mut(&id) {
                        job.status = JobStatus::Running;
                    }
                    let request = state
                        .jobs
                        .get(&id)
                        .map(|job| job.request.clone())
                        .expect("queued job must remain until execution");
                    let job = JobSnapshot {
                        id,
                        status: JobStatus::Running,
                    };
                    push_event(
                        &mut state,
                        SessionEventKind::Started,
                        job,
                        None,
                        shared.config,
                    );
                    shared.wake.notify_all();
                    break Some((id, request));
                }
                if state.closed {
                    state.running = None;
                    state.worker_finished = true;
                    shared.wake.notify_all();
                    return;
                }
                let Ok(guard) = shared.wake.wait(state) else {
                    return;
                };
                state = guard;
            }
        };
        let Some((id, request)) = next else {
            continue;
        };
        #[cfg(not(test))]
        let result = agent.execute_json(&request);
        #[cfg(test)]
        let result = match &executor {
            Some(executor) => executor.lock().expect("test executor lock")(&request),
            None => agent.execute_json(&request),
        };
        // execute_json returns only after active-action cleanup. Publish the
        // result before its one terminal event, while HID is still worker-owned.
        if let Ok(mut state) = shared.state.lock() {
            if let Some(job) = state.jobs.get_mut(&id) {
                job.status = if result.success {
                    JobStatus::Succeeded
                } else {
                    JobStatus::Failed
                };
                job.result = Some(result.clone());
                job.completed_at = Some(Instant::now());
            }
            state.running = None;
            let job = JobSnapshot {
                id,
                status: if result.success {
                    JobStatus::Succeeded
                } else {
                    JobStatus::Failed
                },
            };
            push_event(
                &mut state,
                SessionEventKind::Terminal,
                job,
                Some(result),
                shared.config,
            );
            collect_expired(&mut state, shared.config);
            shared.wake.notify_all();
        } else {
            return;
        }
    }
}

fn fail_worker(shared: &Shared, error: String) {
    let Ok(mut state) = shared.state.lock() else {
        return;
    };
    state.worker_error = Some(error);
    let mut failed = state.running.take().into_iter().collect::<Vec<_>>();
    failed.extend(state.queue.drain(..));
    for id in failed {
        let result = AgentResult::err(
            AgentErrorCode::BackendError,
            "session worker stopped before completing the job",
        );
        if let Some(job) = state.jobs.get_mut(&id) {
            job.status = JobStatus::Failed;
            job.result = Some(result.clone());
            job.completed_at = Some(Instant::now());
        }
        let job = JobSnapshot {
            id,
            status: JobStatus::Failed,
        };
        push_event(
            &mut state,
            SessionEventKind::Terminal,
            job,
            Some(result),
            shared.config,
        );
    }
    state.worker_finished = true;
    shared.wake.notify_all();
}

fn active_action_id(request: &str) -> Result<String> {
    let request: serde_json::Value =
        serde_json::from_str(request).map_err(|_| SessionError::NotCancellable)?;
    if request.get("action").and_then(|action| action.as_str()) != Some("act") {
        return Err(SessionError::NotCancellable);
    }
    request
        .get("action_id")
        .and_then(|id| id.as_str())
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .ok_or(SessionError::NotCancellable)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    fn config() -> SessionConfig {
        SessionConfig {
            max_queued_jobs: 8,
            max_retained_jobs: 32,
            max_retained_events: 64,
            result_ttl: Duration::from_secs(30),
        }
    }

    fn terminal(session: &AgentSession, id: JobId) -> JobSnapshot {
        session
            .wait_for(id, Some(Duration::from_secs(2)))
            .expect("job wait")
    }

    fn wait_for_events(session: &AgentSession, cursor: u64, count: usize) -> Vec<SessionEvent> {
        let mut cursor = EventCursor(cursor);
        let mut collected = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(2);
        while collected.len() < count && Instant::now() < deadline {
            let events = session
                .next_event(cursor, Some(Duration::from_millis(50)))
                .expect("next event");
            cursor = EventCursor(events.last().map_or(cursor.0, |event| event.sequence));
            collected.extend(events);
        }
        assert_eq!(collected.len(), count, "events: {collected:?}");
        collected
    }

    #[test]
    fn invalid_configuration_and_unknown_ids_or_future_cursors_are_rejected() {
        let invalid = [
            SessionConfig {
                max_queued_jobs: 0,
                ..config()
            },
            SessionConfig {
                max_retained_jobs: 0,
                ..config()
            },
            SessionConfig {
                max_retained_events: 0,
                ..config()
            },
            SessionConfig {
                result_ttl: Duration::ZERO,
                ..config()
            },
        ];
        for config in invalid {
            assert!(matches!(
                AgentSession::with_config(config),
                Err(SessionError::InvalidConfig(_))
            ));
        }

        let session = AgentSession::with_config(config()).unwrap();
        for id in [JobId(0), JobId(1)] {
            assert!(matches!(
                session.job_status(id),
                Err(SessionError::JobNotFound(_))
            ));
        }
        assert!(matches!(
            session.next_event(EventCursor(1), Some(Duration::ZERO)),
            Err(SessionError::WorkerFailed(_))
        ));
        assert!(session
            .next_event(EventCursor(0), Some(Duration::ZERO))
            .unwrap()
            .is_empty());
        session.close().unwrap();
    }

    #[test]
    fn fifo_events_have_one_terminal_and_preserve_the_original_result() {
        let session = AgentSession::with_executor(config(), |request| AgentResult {
            success: true,
            message: Some(request.into()),
            ..AgentResult::default()
        })
        .unwrap();
        let ids = (0..3)
            .map(|index| session.submit(format!("request-{index}")).unwrap())
            .collect::<Vec<_>>();
        for (index, id) in ids.iter().enumerate() {
            assert_eq!(terminal(&session, *id).status, JobStatus::Succeeded);
            assert_eq!(
                session.result(*id).unwrap().message.as_deref(),
                Some(format!("request-{index}").as_str())
            );
        }
        let events = wait_for_events(&session, 0, 9);
        for id in ids {
            let job_events = events
                .iter()
                .filter(|event| event.job.id == id)
                .collect::<Vec<_>>();
            assert_eq!(
                job_events
                    .iter()
                    .map(|event| event.kind)
                    .collect::<Vec<_>>(),
                vec![
                    SessionEventKind::Accepted,
                    SessionEventKind::Started,
                    SessionEventKind::Terminal
                ]
            );
            assert_eq!(
                job_events[2].result.as_ref().unwrap().message.as_deref(),
                Some(format!("request-{}", id.0 - 1).as_str())
            );
        }
        let start_sequences = (1..=3)
            .map(|id| {
                events
                    .iter()
                    .find(|event| event.job.id.0 == id && event.kind == SessionEventKind::Started)
                    .unwrap()
                    .sequence
            })
            .collect::<Vec<_>>();
        assert!(start_sequences.windows(2).all(|pair| pair[0] < pair[1]));
        session.close().unwrap();
        assert!(matches!(
            session.submit("closed"),
            Err(SessionError::Closed)
        ));
    }

    #[test]
    fn backpressure_and_queued_cancel_do_not_emit_or_fabricate_a_result() {
        let bounded_config = SessionConfig {
            max_queued_jobs: 1,
            ..config()
        };
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let session = AgentSession::with_executor(bounded_config, move |_| {
            started_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            AgentResult {
                success: true,
                ..AgentResult::default()
            }
        })
        .unwrap();
        let running = session.submit("running").unwrap();
        started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let queued = session.submit("queued").unwrap();
        assert!(matches!(
            session.submit("full"),
            Err(SessionError::QueueFull)
        ));
        assert_eq!(
            session.cancel_job(queued).unwrap().status,
            CancelJobStatus::Signalled
        );
        // The worker may already have completed the queued cancellation.
        let repeated_cancel = session.cancel_job(queued).unwrap().status;
        assert!(matches!(
            repeated_cancel,
            CancelJobStatus::AlreadySignalled | CancelJobStatus::NotCancellable
        ));
        release_tx.send(()).unwrap();
        assert_eq!(terminal(&session, running).status, JobStatus::Succeeded);
        assert_eq!(terminal(&session, queued).status, JobStatus::Cancelled);
        assert!(matches!(
            session.result(queued),
            Err(SessionError::NoResult(_))
        ));
        let events = wait_for_events(&session, 0, 5);
        let cancelled = events
            .iter()
            .filter(|event| event.job.id == queued)
            .collect::<Vec<_>>();
        assert_eq!(cancelled.len(), 2);
        assert_eq!(cancelled[1].kind, SessionEventKind::Terminal);
        assert!(cancelled[1].result.is_none());
        assert!(matches!(
            session.cancel_job(queued).unwrap().status,
            CancelJobStatus::NotCancellable
        ));
        session.close().unwrap();
    }

    #[test]
    fn close_waits_for_execution_and_worker_side_drop() {
        struct DropSignal(Option<mpsc::Sender<std::thread::ThreadId>>);
        impl Drop for DropSignal {
            fn drop(&mut self) {
                self.0
                    .take()
                    .unwrap()
                    .send(std::thread::current().id())
                    .unwrap();
            }
        }
        let (started_tx, started_rx) = mpsc::channel();
        let (dropped_tx, dropped_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let session = AgentSession::with_executor(config(), move |_| {
            let _signal = DropSignal(Some(dropped_tx.clone()));
            started_tx.send(std::thread::current().id()).unwrap();
            release_rx.recv().unwrap();
            AgentResult {
                success: true,
                ..AgentResult::default()
            }
        })
        .unwrap();
        let job = session.submit("owned").unwrap();
        let queued = session.submit("queued").unwrap();
        let worker_thread = started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        std::thread::scope(|scope| {
            let session_ref = &session;
            let (closed_tx, closed_rx) = mpsc::channel();
            let closers = (0..2)
                .map(|_| {
                    let closed_tx = closed_tx.clone();
                    scope.spawn(move || {
                        session_ref.close().unwrap();
                        closed_tx.send(()).unwrap();
                    })
                })
                .collect::<Vec<_>>();
            assert!(matches!(
                closed_rx.recv_timeout(Duration::from_millis(50)),
                Err(mpsc::RecvTimeoutError::Timeout)
            ));
            release_tx.send(()).unwrap();
            for closer in closers {
                closer.join().unwrap();
            }
            for _ in 0..2 {
                closed_rx.recv_timeout(Duration::from_secs(2)).unwrap();
            }
        });
        assert_eq!(terminal(&session, job).status, JobStatus::Succeeded);
        assert_eq!(terminal(&session, queued).status, JobStatus::Cancelled);
        assert!(matches!(
            session.result(queued),
            Err(SessionError::NoResult(_))
        ));
        let events = wait_for_events(&session, 0, 5);
        let queued = events
            .iter()
            .filter(|event| event.job.id == queued)
            .collect::<Vec<_>>();
        assert_eq!(
            queued.iter().map(|event| event.kind).collect::<Vec<_>>(),
            vec![SessionEventKind::Accepted, SessionEventKind::Terminal]
        );
        assert!(queued[1].result.is_none());
        assert_eq!(
            dropped_rx.recv_timeout(Duration::from_secs(2)).unwrap(),
            worker_thread
        );
        assert_ne!(worker_thread, std::thread::current().id());
        session.close().unwrap();
    }

    #[test]
    fn running_cancel_uses_core_action_and_preserves_its_failed_receipt() {
        let session = AgentSession::new();
        let id = session
            .submit(
                serde_json::json!({
                    "action": "act", "action_id": "session-running-cancel",
                    "request": {"action": "wait_for", "condition": {"cursor": {"x": -1}}, "timeout_ms": 60000}
                })
                .to_string(),
            )
            .unwrap();
        let events = wait_for_events(&session, 0, 2);
        assert_eq!(events[1].kind, SessionEventKind::Started);
        assert_eq!(
            session.wait_for(id, Some(Duration::ZERO)).unwrap().status,
            JobStatus::Running
        );
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if session.cancel_job(id).unwrap().status == CancelJobStatus::Signalled {
                break;
            }
            assert!(
                Instant::now() < deadline,
                "active action was never registered"
            );
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(terminal(&session, id).status, JobStatus::Failed);
        let result = session.result(id).unwrap();
        assert_eq!(result.error, Some(AgentErrorCode::Cancelled));
        assert_eq!(result.receipt.unwrap().action_id, "session-running-cancel");
        session.close().unwrap();
    }

    #[test]
    fn worker_panic_finishes_running_and_queued_jobs_and_close_joins() {
        let (started_tx, started_rx) = mpsc::channel();
        let (panic_tx, panic_rx) = mpsc::channel();
        let session = AgentSession::with_executor(config(), move |_| {
            started_tx.send(()).unwrap();
            panic_rx.recv().unwrap();
            panic!("controlled executor panic")
        })
        .unwrap();
        let running = session.submit("panic").unwrap();
        started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        let queued = session.submit("queued").unwrap();
        panic_tx.send(()).unwrap();

        let events = wait_for_events(&session, 0, 5);
        assert_eq!(
            session.job_status(running).unwrap().status,
            JobStatus::Failed
        );
        assert_eq!(
            session.job_status(queued).unwrap().status,
            JobStatus::Failed
        );
        assert!(events
            .iter()
            .any(|event| { event.job.id == running && event.kind == SessionEventKind::Started }));
        assert!(!events
            .iter()
            .any(|event| { event.job.id == queued && event.kind == SessionEventKind::Started }));
        for id in [running, queued] {
            assert_eq!(
                events
                    .iter()
                    .filter(|event| event.job.id == id && event.kind == SessionEventKind::Terminal)
                    .count(),
                1
            );
            assert_eq!(
                session.result(id).unwrap().error,
                Some(AgentErrorCode::BackendError)
            );
        }
        assert!(matches!(
            session.submit("worker-stopped"),
            Err(SessionError::WorkerFailed(_))
        ));
        assert!(matches!(
            session.close(),
            Err(SessionError::WorkerFailed(_))
        ));
        session.close().unwrap_err();
    }

    #[test]
    fn running_non_act_is_not_cancellable_and_caller_timeout_does_not_cancel() {
        let (started_tx, started_rx) = mpsc::channel();
        let (release_tx, release_rx) = mpsc::channel();
        let session = AgentSession::with_executor(config(), move |_| {
            started_tx.send(()).unwrap();
            release_rx.recv().unwrap();
            AgentResult {
                success: true,
                ..AgentResult::default()
            }
        })
        .unwrap();
        let id = session.submit(r#"{"action":"capabilities"}"#).unwrap();
        started_rx.recv_timeout(Duration::from_secs(2)).unwrap();
        assert_eq!(
            session.wait_for(id, Some(Duration::ZERO)).unwrap().status,
            JobStatus::Running
        );
        assert!(matches!(
            session.result(id),
            Err(SessionError::JobPending(_))
        ));
        assert!(matches!(
            session.cancel_job(id),
            Err(SessionError::NotCancellable)
        ));
        release_tx.send(()).unwrap();
        assert_eq!(terminal(&session, id).status, JobStatus::Succeeded);
        session.close().unwrap();
    }

    #[test]
    fn concurrent_submit_and_close_accept_or_reject_atomically() {
        let session = Arc::new(
            AgentSession::with_executor(config(), |_| AgentResult {
                success: true,
                ..AgentResult::default()
            })
            .unwrap(),
        );
        let barrier = Arc::new(std::sync::Barrier::new(5));
        let handles = (0..4)
            .map(|_| {
                let session = Arc::clone(&session);
                let barrier = Arc::clone(&barrier);
                std::thread::spawn(move || {
                    barrier.wait();
                    session.submit("concurrent")
                })
            })
            .collect::<Vec<_>>();
        barrier.wait();
        session.close().unwrap();
        for handle in handles {
            match handle.join().unwrap() {
                Ok(id) => assert!(terminal(&session, id).status.is_terminal()),
                Err(SessionError::Closed) => {}
                Err(error) => panic!("unexpected submit error: {error}"),
            }
        }
        session.close().unwrap();
    }

    #[test]
    fn concurrent_sessions_preserve_the_process_mutation_gate() {
        let _lock = crate::engine::TEST_MUTATION_LOCK.lock().unwrap();
        let request = |action_id: &str| {
            serde_json::json!({
                "action": "act", "action_id": action_id,
                "request": {"action": "move_to", "x": 100, "y": 100},
                "verify": {"condition": {"cursor": {"x": -1}}, "timeout_ms": 1000}
            })
            .to_string()
        };
        let first_session = AgentSession::new();
        let first = first_session.submit(request("session-busy-first")).unwrap();
        let deadline = Instant::now() + Duration::from_secs(2);
        while crate::engine::MutationGuard::try_acquire().is_ok() {
            assert!(
                Instant::now() < deadline,
                "first session never acquired mutation gate"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let second_session = AgentSession::new();
        let second = second_session
            .submit(request("session-busy-second"))
            .unwrap();
        assert_eq!(terminal(&second_session, second).status, JobStatus::Failed);
        assert_eq!(terminal(&first_session, first).status, JobStatus::Failed);
        let results = [
            first_session.result(first).unwrap(),
            second_session.result(second).unwrap(),
        ];
        assert_eq!(
            results
                .iter()
                .filter(|result| result.error == Some(AgentErrorCode::Busy))
                .count(),
            1
        );
        assert_eq!(
            results
                .iter()
                .filter(|result| result.error == Some(AgentErrorCode::VerificationFailed))
                .count(),
            1
        );
        first_session.close().unwrap();
        second_session.close().unwrap();
    }

    #[test]
    fn result_and_event_expiry_are_explicit() {
        let bounded_config = SessionConfig {
            max_retained_events: 3,
            max_retained_jobs: 1,
            ..config()
        };
        let session = AgentSession::with_executor(bounded_config, |_| AgentResult {
            success: true,
            ..AgentResult::default()
        })
        .unwrap();
        let first = session.submit("first").unwrap();
        let second = session.submit("second").unwrap();
        terminal(&session, second);
        assert!(matches!(
            session.job_status(first),
            Err(SessionError::JobExpired(_))
        ));
        assert!(session.result(second).unwrap().success);
        assert!(matches!(
            session.next_event(EventCursor(0), Some(Duration::ZERO)),
            Err(SessionError::EventCursorExpired(_))
        ));
        session.close().unwrap();

        let session = AgentSession::with_executor(
            SessionConfig {
                result_ttl: Duration::from_millis(20),
                ..config()
            },
            |_| AgentResult {
                success: true,
                ..AgentResult::default()
            },
        )
        .unwrap();
        let id = session.submit("short-lived").unwrap();
        terminal(&session, id);
        let events = wait_for_events(&session, 0, 3);
        let latest_cursor = EventCursor(events.last().unwrap().sequence);
        assert!(session.result(id).is_ok());
        std::thread::sleep(Duration::from_millis(40));
        assert!(matches!(
            session.result(id),
            Err(SessionError::JobExpired(_))
        ));
        assert!(matches!(
            session.job_status(id),
            Err(SessionError::JobExpired(_))
        ));
        assert!(matches!(
            session.next_event(EventCursor(0), Some(Duration::ZERO)),
            Err(SessionError::EventCursorExpired(_))
        ));
        assert!(session
            .next_event(latest_cursor, Some(Duration::ZERO))
            .unwrap()
            .is_empty());
        session.close().unwrap();
    }

    #[test]
    fn submission_defers_validation_and_rejects_non_act_cancellation() {
        let session = AgentSession::new();
        let invalid = session.submit("{").unwrap();
        assert_eq!(terminal(&session, invalid).status, JobStatus::Failed);
        assert_eq!(
            session.result(invalid).unwrap().error,
            Some(AgentErrorCode::InvalidJson)
        );
        let non_act = session.submit(r#"{"action":"capabilities"}"#).unwrap();
        terminal(&session, non_act);
        assert_eq!(
            session.cancel_job(non_act).unwrap().status,
            CancelJobStatus::NotCancellable
        );
        session.close().unwrap();
        assert!(matches!(
            session.submit("after-close"),
            Err(SessionError::Closed)
        ));
    }
}
