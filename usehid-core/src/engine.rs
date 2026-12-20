//! Internal execution controls for the State + Action engine.

use crate::error::{Error, Result};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::Duration;

#[derive(Clone, Debug, Default)]
pub(crate) struct CancellationToken {
    cancelled: Arc<AtomicBool>,
}

impl CancellationToken {
    pub(crate) fn cancel(&self) -> bool {
        !self.cancelled.swap(true, Ordering::AcqRel)
    }

    pub(crate) fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }
}

#[derive(Clone, Debug)]
pub(crate) struct ControlContext {
    cancellation: CancellationToken,
    submission: Arc<std::sync::Mutex<SubmissionProgress>>,
    #[cfg(test)]
    check_failsafe: bool,
}

impl Default for ControlContext {
    fn default() -> Self {
        Self::for_action(CancellationToken::default())
    }
}

impl ControlContext {
    pub(crate) fn for_action(cancellation: CancellationToken) -> Self {
        Self {
            cancellation,
            submission: Arc::new(std::sync::Mutex::new(SubmissionProgress::default())),
            #[cfg(test)]
            check_failsafe: true,
        }
    }

    #[cfg(test)]
    pub(crate) fn without_failsafe(mut self) -> Self {
        self.check_failsafe = false;
        self
    }

    pub(crate) fn submission_status(&self) -> SubmissionStatus {
        self.submission
            .lock()
            .map_or(SubmissionStatus::Unknown, |progress| {
                if progress.mutation_seen {
                    progress.status
                } else {
                    SubmissionStatus::NotApplicable
                }
            })
    }

    pub(crate) fn mark_mutation(&self) {
        if let Ok(mut progress) = self.submission.lock() {
            progress.mutation_seen = true;
        }
    }

    pub(crate) fn check_cancelled(&self) -> Result<()> {
        if self.cancellation.is_cancelled() {
            return Err(Error::Cancelled("Cancellation was requested".into()));
        }
        Ok(())
    }

    pub(crate) fn checkpoint(&self) -> Result<()> {
        self.check_cancelled()?;
        #[cfg(test)]
        if !self.check_failsafe {
            return Ok(());
        }
        crate::failsafe::check_failsafe_default().map_err(Error::from)
    }

    pub(crate) fn sleep(&self, duration: Duration) -> Result<()> {
        const MAX_SLEEP_SLICE: Duration = Duration::from_millis(20);

        let mut remaining = duration;
        loop {
            self.checkpoint()?;
            if remaining.is_zero() {
                return Ok(());
            }
            let slice = remaining.min(MAX_SLEEP_SLICE);
            std::thread::sleep(slice);
            remaining = remaining.saturating_sub(slice);
        }
    }
}

#[derive(Debug, Default)]
struct SubmissionProgress {
    status: SubmissionStatus,
    mutation_seen: bool,
}

impl SubmissionProgress {
    fn accepted(&mut self, status: SubmissionStatus) {
        self.status = status;
    }

    fn failed(&mut self) {
        self.status = match self.status {
            SubmissionStatus::Emitted | SubmissionStatus::Submitted | SubmissionStatus::Partial => {
                SubmissionStatus::Partial
            }
            _ => SubmissionStatus::Unknown,
        };
    }
}

thread_local! {
    static ACTIVE_SUBMISSION: std::cell::RefCell<Option<Arc<std::sync::Mutex<SubmissionProgress>>>> = const { std::cell::RefCell::new(None) };
}

pub(crate) struct SubmissionGuard {
    previous: Option<Arc<std::sync::Mutex<SubmissionProgress>>>,
}

impl SubmissionGuard {
    pub(crate) fn install(context: &ControlContext) -> Self {
        let previous =
            ACTIVE_SUBMISSION.with(|active| active.replace(Some(Arc::clone(&context.submission))));
        Self { previous }
    }
}

impl Drop for SubmissionGuard {
    fn drop(&mut self) {
        let previous = self.previous.take();
        ACTIVE_SUBMISSION.with(|active| {
            active.replace(previous);
        });
    }
}

pub(crate) struct SubmissionPause {
    previous: Option<Arc<std::sync::Mutex<SubmissionProgress>>>,
}

impl SubmissionPause {
    pub(crate) fn install() -> Self {
        Self {
            previous: ACTIVE_SUBMISSION.with(|active| active.take()),
        }
    }
}

impl Drop for SubmissionPause {
    fn drop(&mut self) {
        let previous = self.previous.take();
        ACTIVE_SUBMISSION.with(|active| {
            active.replace(previous);
        });
    }
}

fn update_submission(result: &Result<()>, accepted: SubmissionStatus) {
    ACTIVE_SUBMISSION.with(|active| {
        if let Some(progress) = active.borrow().as_ref() {
            if let Ok(mut progress) = progress.lock() {
                progress.mutation_seen = true;
                match result {
                    Ok(()) => progress.accepted(accepted),
                    Err(_) => progress.failed(),
                }
            }
        }
    });
}

pub(crate) fn record_hid_submission(result: &Result<()>) {
    update_submission(result, SubmissionStatus::Emitted);
}

pub(crate) fn record_window_submission(result: &Result<()>) {
    update_submission(result, SubmissionStatus::Submitted);
}

static MUTATION_ACTIVE: AtomicBool = AtomicBool::new(false);

#[cfg(test)]
pub(crate) static TEST_MUTATION_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) struct MutationGuard;

impl MutationGuard {
    pub(crate) fn try_acquire() -> Result<Self> {
        MUTATION_ACTIVE
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| Error::Busy("Another mutation is active in this process".into()))?;
        Ok(Self)
    }
}

impl Drop for MutationGuard {
    fn drop(&mut self) {
        MUTATION_ACTIVE.store(false, Ordering::Release);
    }
}

static ACTIVE_ACTIONS: std::sync::LazyLock<std::sync::Mutex<BTreeMap<String, CancellationToken>>> =
    std::sync::LazyLock::new(|| std::sync::Mutex::new(BTreeMap::new()));

pub(crate) struct ActiveAction {
    action_id: String,
}

impl ActiveAction {
    pub(crate) fn register(action_id: &str, token: CancellationToken) -> Result<Self> {
        let mut actions = ACTIVE_ACTIONS
            .lock()
            .map_err(|_| Error::Busy("Active action registry is unavailable".into()))?;
        if actions.contains_key(action_id) {
            return Err(Error::Busy(format!(
                "Action ID '{action_id}' is already active"
            )));
        }
        actions.insert(action_id.into(), token);
        Ok(Self {
            action_id: action_id.into(),
        })
    }
}

impl Drop for ActiveAction {
    fn drop(&mut self) {
        if let Ok(mut actions) = ACTIVE_ACTIONS.lock() {
            actions.remove(&self.action_id);
        }
    }
}

pub(crate) fn cancel_action(action_id: &str) -> CancelStatus {
    let mut actions = match ACTIVE_ACTIONS.lock() {
        Ok(actions) => actions,
        Err(_) => return CancelStatus::NotActive,
    };
    let Some(token) = actions.get_mut(action_id) else {
        return CancelStatus::NotActive;
    };
    if token.cancel() {
        CancelStatus::Signalled
    } else {
        CancelStatus::AlreadySignalled
    }
}

pub(crate) fn validate_action_id(action_id: &str) -> Result<()> {
    if action_id.is_empty()
        || action_id.len() > 128
        || !action_id
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || b"._:-".contains(&byte))
    {
        return Err(Error::InvalidAction(
            "action_id must contain 1-128 ASCII letters, digits, '.', '_', ':', or '-'".into(),
        ));
    }
    Ok(())
}

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CapabilityStatus {
    Available,
    Unavailable,
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PermissionStatus {
    Granted,
    Denied,
    NotRequired,
    Unknown,
    NotApplicable,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FeatureCapability {
    pub supported: bool,
    pub status: CapabilityStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
    pub permission: PermissionStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

impl FeatureCapability {
    fn new(supported: bool, backend: Option<&str>, permission: PermissionStatus) -> Self {
        Self {
            supported,
            status: if supported {
                CapabilityStatus::Unknown
            } else {
                CapabilityStatus::Unavailable
            },
            backend: backend.map(str::to_owned),
            permission,
            detail: None,
        }
    }

    fn probe(mut self, result: Result<()>) -> Self {
        match result {
            Ok(()) => {
                self.status = CapabilityStatus::Available;
                if self.permission == PermissionStatus::Unknown && cfg!(not(target_os = "macos")) {
                    self.permission = PermissionStatus::NotRequired;
                }
            }
            Err(error) => {
                self.status = CapabilityStatus::Unavailable;
                self.detail = Some(error.to_string());
                if matches!(error, Error::PermissionDenied(_)) {
                    self.permission = PermissionStatus::Denied;
                }
            }
        }
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EngineCapabilities {
    pub agent_contract_version: u32,
    pub state_schema_version: u32,
    pub platform: String,
    pub features: BTreeMap<String, FeatureCapability>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PreflightCheckStatus {
    Passed,
    Failed,
    Unknown,
    NotRun,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightCheck {
    pub check: String,
    pub status: PreflightCheckStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub code: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
}

impl PreflightCheck {
    pub(crate) fn passed(check: impl Into<String>) -> Self {
        Self {
            check: check.into(),
            status: PreflightCheckStatus::Passed,
            code: None,
            message: None,
        }
    }

    pub(crate) fn failed(check: impl Into<String>, code: &str, message: impl Into<String>) -> Self {
        Self {
            check: check.into(),
            status: PreflightCheckStatus::Failed,
            code: Some(code.into()),
            message: Some(message.into()),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreflightResult {
    pub ready: bool,
    pub checks: Vec<PreflightCheck>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SubmissionStatus {
    #[default]
    NotAttempted,
    Emitted,
    Submitted,
    Partial,
    Unknown,
    NotApplicable,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum VerificationStatus {
    #[default]
    NotRequested,
    Passed,
    Failed,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CleanupStatus {
    #[default]
    NotNeeded,
    Passed,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SubmissionReceipt {
    pub status: SubmissionStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerificationReceipt {
    pub status: VerificationStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CleanupReceipt {
    pub status: CleanupStatus,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionReceipt {
    pub action_id: String,
    pub state_version: u64,
    pub validated: bool,
    pub submission: SubmissionReceipt,
    pub verification: VerificationReceipt,
    pub cleanup: CleanupReceipt,
}

impl ActionReceipt {
    pub(crate) fn new(action_id: &str, state_version: u64) -> Self {
        Self {
            action_id: action_id.into(),
            state_version,
            validated: true,
            submission: SubmissionReceipt {
                status: SubmissionStatus::NotAttempted,
            },
            verification: VerificationReceipt {
                status: VerificationStatus::NotRequested,
            },
            cleanup: CleanupReceipt {
                status: CleanupStatus::NotNeeded,
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CancelStatus {
    Signalled,
    AlreadySignalled,
    NotActive,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CancelOutcome {
    pub action_id: String,
    pub status: CancelStatus,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowBounds {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl From<WindowBounds> for crate::geometry::LogicalRect {
    fn from(bounds: WindowBounds) -> Self {
        Self {
            x: bounds.x,
            y: bounds.y,
            width: bounds.width,
            height: bounds.height,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowPrecondition {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub bounds: Option<WindowBounds>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActPreconditions {
    #[serde(default)]
    pub state_version: Option<u64>,
    #[serde(default)]
    pub window: Option<WindowPrecondition>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowVerification {
    pub id: String,
    #[serde(default)]
    pub exists: Option<bool>,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub app: Option<String>,
    #[serde(default)]
    pub bounds: Option<WindowBounds>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VerificationOptions {
    pub window: WindowVerification,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub poll_interval_ms: Option<u64>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub(crate) enum ActVerificationOptions {
    Window(VerificationOptions),
    Condition(ConditionVerificationOptions),
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ConditionVerificationOptions {
    pub condition: crate::condition::WireCondition,
    #[serde(default)]
    pub timeout_ms: Option<u64>,
    #[serde(default)]
    pub poll_interval_ms: Option<u64>,
}

impl ConditionVerificationOptions {
    pub(crate) fn validate(&self) -> Result<()> {
        self.condition.validate()?;
        if self.timeout_ms.is_some_and(|timeout| timeout > 300_000) {
            return Err(Error::InvalidAction(
                "Verification timeout_ms must be between 0 and 300000".into(),
            ));
        }
        if self
            .poll_interval_ms
            .is_some_and(|interval| !(1..=10_000).contains(&interval))
        {
            return Err(Error::InvalidAction(
                "Verification poll_interval_ms must be between 1 and 10000".into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn wait_options(&self) -> crate::agent_wire::WaitOptions {
        crate::agent_wire::WaitOptions {
            timeout: Duration::from_millis(self.timeout_ms.unwrap_or(1_000)),
            poll_interval: Duration::from_millis(self.poll_interval_ms.unwrap_or(50)),
            diagnostics: false,
        }
    }
}

impl VerificationOptions {
    pub(crate) fn validate(&self) -> Result<()> {
        if self.window.id.is_empty() {
            return Err(Error::InvalidAction(
                "Verification window ID cannot be empty".into(),
            ));
        }
        if self.window.exists == Some(false)
            && (self.window.title.is_some()
                || self.window.app.is_some()
                || self.window.bounds.is_some())
        {
            return Err(Error::InvalidAction(
                "Window attributes cannot be verified when exists is false".into(),
            ));
        }
        if self.timeout_ms.is_some_and(|timeout| timeout > 300_000) {
            return Err(Error::InvalidAction(
                "Verification timeout_ms must be between 0 and 300000".into(),
            ));
        }
        if self
            .poll_interval_ms
            .is_some_and(|interval| !(1..=10_000).contains(&interval))
        {
            return Err(Error::InvalidAction(
                "Verification poll_interval_ms must be between 1 and 10000".into(),
            ));
        }
        Ok(())
    }

    pub(crate) fn wait_options(&self) -> crate::agent_wire::WaitOptions {
        crate::agent_wire::WaitOptions {
            timeout: Duration::from_millis(self.timeout_ms.unwrap_or(1_000)),
            poll_interval: Duration::from_millis(self.poll_interval_ms.unwrap_or(50)),
            diagnostics: false,
        }
    }
}

fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccessibilityScope {
    #[serde(default)]
    pub depth: Option<u32>,
    #[serde(default)]
    pub max_elements: Option<usize>,
    #[serde(default)]
    pub app: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureRegion {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CaptureScope {
    #[serde(default)]
    pub display: Option<String>,
    #[serde(default)]
    pub region: Option<CaptureRegion>,
    #[serde(default)]
    pub max_bytes: Option<usize>,
}

impl CaptureScope {
    pub(crate) fn max_bytes(&self) -> usize {
        self.max_bytes.unwrap_or(8 * 1024 * 1024)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ObservationScope {
    #[serde(default = "default_true")]
    pub displays: bool,
    #[serde(default = "default_true")]
    pub windows: bool,
    #[serde(default = "default_true")]
    pub cursor: bool,
    #[serde(default)]
    pub accessibility: Option<AccessibilityScope>,
    #[serde(default)]
    pub capture: Option<CaptureScope>,
}

impl Default for ObservationScope {
    fn default() -> Self {
        Self {
            displays: true,
            windows: true,
            cursor: true,
            accessibility: None,
            capture: None,
        }
    }
}

impl ObservationScope {
    pub(crate) fn validate(&self) -> Result<()> {
        if !self.displays
            && !self.windows
            && !self.cursor
            && self.accessibility.is_none()
            && self.capture.is_none()
        {
            return Err(Error::InvalidAction(
                "Observe scope must request at least one component".into(),
            ));
        }
        if let Some(accessibility) = &self.accessibility {
            if accessibility
                .depth
                .is_some_and(|depth| !(1..=8).contains(&depth))
            {
                return Err(Error::InvalidAction(
                    "Accessibility depth must be between 1 and 8".into(),
                ));
            }
            if accessibility
                .max_elements
                .is_some_and(|max_elements| !(1..=1000).contains(&max_elements))
            {
                return Err(Error::InvalidAction(
                    "Accessibility max_elements must be between 1 and 1000".into(),
                ));
            }
            if accessibility.app.as_deref().is_some_and(str::is_empty) {
                return Err(Error::InvalidAction(
                    "Accessibility app cannot be empty".into(),
                ));
            }
        }
        if let Some(capture) = &self.capture {
            if capture.display.is_some() == capture.region.is_some() {
                return Err(Error::InvalidAction(
                    "Capture requires exactly one of 'display' or 'region'".into(),
                ));
            }
            if capture.display.as_deref().is_some_and(str::is_empty) {
                return Err(Error::InvalidAction("Display ID cannot be empty".into()));
            }
            if capture
                .region
                .is_some_and(|region| region.width == 0 || region.height == 0)
            {
                return Err(Error::InvalidAction(
                    "Capture region width and height must be greater than zero".into(),
                ));
            }
            if !(1..=16 * 1024 * 1024).contains(&capture.max_bytes()) {
                return Err(Error::InvalidAction(
                    "Capture max_bytes must be between 1 and 16777216".into(),
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectiveObservationScope {
    pub displays: bool,
    pub windows: bool,
    pub cursor: bool,
    pub accessibility: bool,
    pub capture: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct CursorState {
    pub x: i32,
    pub y: i32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AccessibilityObservation {
    pub tree: crate::accessibility::UIElement,
    pub truncated: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureObservation {
    pub metadata: crate::geometry::CaptureMetadata,
    pub data: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ObservationError {
    pub component: String,
    pub code: crate::agent::AgentErrorCode,
    pub message: String,
}

impl ObservationError {
    fn new(component: &str, error: Error) -> Self {
        let message = error.to_string();
        let result = crate::agent::AgentResult::from_error(error);
        Self {
            component: component.into(),
            code: result
                .error
                .unwrap_or(crate::agent::AgentErrorCode::BackendError),
            message,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StateSnapshot {
    pub schema_version: u32,
    pub state_version: u64,
    pub timestamp_ms: u64,
    pub requested_scope: ObservationScope,
    pub effective_scope: EffectiveObservationScope,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub displays: Option<Vec<crate::geometry::DisplayInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub windows: Option<Vec<crate::window::WindowInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cursor: Option<CursorState>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub accessibility: Option<AccessibilityObservation>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capture: Option<CaptureObservation>,
    pub errors: Vec<ObservationError>,
}

pub(crate) trait ObservationProvider {
    fn displays(&mut self) -> Result<Vec<crate::geometry::DisplayInfo>>;
    fn windows(&mut self) -> Result<Vec<crate::window::WindowInfo>>;
    fn cursor(&mut self) -> Result<crate::screen::Position>;
    fn accessibility(&mut self, scope: &AccessibilityScope) -> Result<AccessibilityObservation>;
    fn capture(&mut self, scope: &CaptureScope) -> Result<crate::geometry::Capture>;
}

pub(crate) fn observe_with<P: ObservationProvider>(
    scope: ObservationScope,
    state_version: u64,
    timestamp_ms: u64,
    provider: &mut P,
) -> StateSnapshot {
    let mut snapshot = StateSnapshot {
        schema_version: 1,
        state_version,
        timestamp_ms,
        requested_scope: scope.clone(),
        effective_scope: EffectiveObservationScope::default(),
        displays: None,
        windows: None,
        cursor: None,
        accessibility: None,
        capture: None,
        errors: Vec::new(),
    };

    if scope.displays {
        match provider.displays() {
            Ok(displays) => {
                snapshot.displays = Some(displays);
                snapshot.effective_scope.displays = true;
            }
            Err(error) => snapshot
                .errors
                .push(ObservationError::new("displays", error)),
        }
    }
    if scope.windows {
        match provider.windows() {
            Ok(windows) => {
                snapshot.windows = Some(windows);
                snapshot.effective_scope.windows = true;
            }
            Err(error) => snapshot
                .errors
                .push(ObservationError::new("windows", error)),
        }
    }
    if scope.cursor {
        match provider.cursor() {
            Ok(position) => {
                snapshot.cursor = Some(CursorState {
                    x: position.x,
                    y: position.y,
                });
                snapshot.effective_scope.cursor = true;
            }
            Err(error) => snapshot.errors.push(ObservationError::new("cursor", error)),
        }
    }
    if let Some(accessibility) = &scope.accessibility {
        match provider.accessibility(accessibility) {
            Ok(observation) => {
                snapshot.accessibility = Some(observation);
                snapshot.effective_scope.accessibility = true;
            }
            Err(error) => snapshot
                .errors
                .push(ObservationError::new("accessibility", error)),
        }
    }
    if let Some(capture_scope) = &scope.capture {
        match provider.capture(capture_scope).and_then(|capture| {
            if capture.png.len() > capture_scope.max_bytes() {
                return Err(Error::ScreenshotFailed(format!(
                    "Capture is {} bytes, exceeding the {} byte budget; no image was returned",
                    capture.png.len(),
                    capture_scope.max_bytes()
                )));
            }
            use base64::Engine;
            Ok(CaptureObservation {
                metadata: capture.metadata,
                data: base64::engine::general_purpose::STANDARD.encode(capture.png),
            })
        }) {
            Ok(observation) => {
                snapshot.capture = Some(observation);
                snapshot.effective_scope.capture = true;
            }
            Err(error) => snapshot
                .errors
                .push(ObservationError::new("capture", error)),
        }
    }

    snapshot
}

fn platform_name() -> &'static str {
    if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "windows") {
        "windows"
    } else {
        "unsupported"
    }
}

#[derive(Clone, Copy)]
enum HidKind {
    Mouse,
    Keyboard,
    Gamepad,
}

struct HidProbe {
    backend: &'static str,
}

fn probe_hid(kind: HidKind) -> Result<HidProbe> {
    let backend = match kind {
        HidKind::Mouse => crate::platform::create_mouse_backend("useHID capability probe")?,
        HidKind::Keyboard => crate::platform::create_keyboard_backend("useHID capability probe")?,
        HidKind::Gamepad => crate::platform::create_gamepad_backend("useHID capability probe")?,
    };
    let name = backend.backend_name();
    backend.destroy()?;
    Ok(HidProbe { backend: name })
}

#[cfg(target_os = "macos")]
fn permission_probe(result: Result<()>) -> (CapabilityStatus, PermissionStatus, Option<String>) {
    match result {
        Ok(()) => (CapabilityStatus::Available, PermissionStatus::Granted, None),
        Err(error @ Error::PermissionDenied(_)) => (
            CapabilityStatus::Unavailable,
            PermissionStatus::Denied,
            Some(error.to_string()),
        ),
        Err(error) => (
            CapabilityStatus::Unknown,
            PermissionStatus::Unknown,
            Some(error.to_string()),
        ),
    }
}

const FEATURE_NAMES: &[&str] = &[
    "mouse",
    "keyboard",
    "gamepad",
    "displays",
    "cursor",
    "window_read",
    "window_write",
    "accessibility",
    "element_target",
    "capture",
];

pub(crate) fn capabilities() -> EngineCapabilities {
    capabilities_for(FEATURE_NAMES)
}

pub(crate) fn capabilities_for(names: &[&str]) -> EngineCapabilities {
    let supported = cfg!(any(
        target_os = "macos",
        target_os = "linux",
        target_os = "windows"
    ));
    let mut features = BTreeMap::new();

    for &name in names {
        if features.contains_key(name) {
            continue;
        }
        let capability = match name {
            "mouse" | "keyboard" | "gamepad" => {
                let kind = match name {
                    "mouse" => HidKind::Mouse,
                    "keyboard" => HidKind::Keyboard,
                    _ => HidKind::Gamepad,
                };
                let permission = if cfg!(target_os = "macos") || cfg!(target_os = "linux") {
                    PermissionStatus::Unknown
                } else {
                    PermissionStatus::NotRequired
                };
                let mut capability = FeatureCapability::new(supported, None, permission);
                if !supported {
                    capability.detail = Some(Error::PlatformNotSupported(name.into()).to_string());
                    capability.status = CapabilityStatus::Unavailable;
                } else {
                    match probe_hid(kind) {
                        Ok(probe) => {
                            capability.backend = Some(probe.backend.into());
                            #[cfg(target_os = "macos")]
                            if probe.backend == "cgevent" || name == "mouse" {
                                let (status, permission, detail) =
                                    permission_probe(crate::accessibility::check_permission());
                                capability.status = status;
                                capability.permission = permission;
                                capability.detail = detail;
                            } else {
                                capability.status = CapabilityStatus::Available;
                                capability.permission = PermissionStatus::NotRequired;
                            }
                            #[cfg(not(target_os = "macos"))]
                            {
                                capability.status = CapabilityStatus::Available;
                                if capability.permission == PermissionStatus::Unknown {
                                    capability.permission = PermissionStatus::NotRequired;
                                }
                            }
                        }
                        Err(error) => {
                            capability.status = CapabilityStatus::Unavailable;
                            capability.detail = Some(error.to_string());
                            if matches!(error, Error::PermissionDenied(_)) {
                                capability.permission = PermissionStatus::Denied;
                            }
                        }
                    }
                }
                capability
            }
            "displays" | "cursor" | "window_read" => {
                let result = match name {
                    "displays" => crate::screen::displays().map(|_| ()),
                    "cursor" => crate::screen::position().map(|_| ()),
                    _ => crate::window::list_windows().map(|_| ()),
                };
                FeatureCapability::new(
                    supported,
                    supported.then_some(match name {
                        "displays" => "native_display",
                        "cursor" => "native_cursor",
                        _ => "native_window",
                    }),
                    PermissionStatus::NotRequired,
                )
                .probe(result)
            }
            "accessibility" | "window_write" => {
                #[cfg(target_os = "macos")]
                {
                    let (status, permission, detail) =
                        permission_probe(crate::accessibility::check_permission());
                    let mut capability =
                        FeatureCapability::new(true, Some("application_services"), permission);
                    capability.status = status;
                    capability.detail = detail;
                    capability
                }
                #[cfg(not(target_os = "macos"))]
                {
                    FeatureCapability::new(
                        supported,
                        supported.then_some(if name == "accessibility" {
                            "native_accessibility"
                        } else {
                            "native_window"
                        }),
                        PermissionStatus::Unknown,
                    )
                }
            }
            "element_target" => {
                #[cfg(target_os = "macos")]
                {
                    let (status, permission, detail) =
                        permission_probe(crate::accessibility::check_permission());
                    let mut capability = FeatureCapability::new(
                        true,
                        Some("scoped_application_services"),
                        permission,
                    );
                    capability.status = status;
                    capability.detail = detail;
                    capability
                }
                #[cfg(target_os = "windows")]
                {
                    FeatureCapability::new(
                        true,
                        Some("uia_raw_view"),
                        PermissionStatus::NotRequired,
                    )
                    .probe(Ok(()))
                }
                #[cfg(not(any(target_os = "macos", target_os = "windows")))]
                {
                    let mut capability =
                        FeatureCapability::new(false, None, PermissionStatus::NotApplicable);
                    capability.detail = Some(
                        "Scoped element targets require macOS AX or Windows UIA; AT-SPI is not implemented"
                            .into(),
                    );
                    capability
                }
            }
            "capture" => {
                #[cfg(target_os = "macos")]
                {
                    let (status, permission, detail) =
                        permission_probe(crate::screenshot::check_permission());
                    let mut capability =
                        FeatureCapability::new(true, Some("coregraphics"), permission);
                    capability.status = status;
                    capability.detail = detail;
                    capability
                }
                #[cfg(not(target_os = "macos"))]
                {
                    FeatureCapability::new(
                        supported,
                        supported.then_some("native_capture"),
                        PermissionStatus::Unknown,
                    )
                }
            }
            _ => continue,
        };
        features.insert(name.into(), capability);
    }

    EngineCapabilities {
        agent_contract_version: 1,
        state_schema_version: 1,
        platform: platform_name().into(),
        features,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeObservationProvider {
        calls: Vec<&'static str>,
        succeed: bool,
        capture_bytes: usize,
    }

    impl FakeObservationProvider {
        fn result<T>(&self, value: T) -> Result<T> {
            if self.succeed {
                Ok(value)
            } else {
                Err(Error::QueryFailed("injected observation failure".into()))
            }
        }
    }

    impl ObservationProvider for FakeObservationProvider {
        fn displays(&mut self) -> Result<Vec<crate::geometry::DisplayInfo>> {
            self.calls.push("displays");
            self.result(vec![crate::geometry::DisplayInfo {
                id: "left".into(),
                bounds: crate::geometry::LogicalRect {
                    x: -100,
                    y: 0,
                    width: 100,
                    height: 100,
                },
                primary: false,
            }])
        }

        fn windows(&mut self) -> Result<Vec<crate::window::WindowInfo>> {
            self.calls.push("windows");
            self.result(Vec::new())
        }

        fn cursor(&mut self) -> Result<crate::screen::Position> {
            self.calls.push("cursor");
            self.result(crate::screen::Position { x: -2, y: 3 })
        }

        fn accessibility(
            &mut self,
            _scope: &AccessibilityScope,
        ) -> Result<AccessibilityObservation> {
            self.calls.push("accessibility");
            self.result(AccessibilityObservation {
                tree: crate::accessibility::UIElement {
                    role: "window".into(),
                    native_role: Some("window".into()),
                    window_id: Some("42".into()),
                    title: Some("fixture".into()),
                    value: None,
                    description: None,
                    enabled: None,
                    focused: None,
                    bounds: None,
                    children: Vec::new(),
                    actions: None,
                },
                truncated: true,
            })
        }

        fn capture(&mut self, _scope: &CaptureScope) -> Result<crate::geometry::Capture> {
            self.calls.push("capture");
            self.result(crate::geometry::Capture {
                png: vec![0; self.capture_bytes],
                metadata: crate::geometry::CaptureMetadata {
                    display_id: Some("left".into()),
                    bounds: crate::geometry::LogicalRect {
                        x: -100,
                        y: 0,
                        width: 100,
                        height: 100,
                    },
                    pixel_width: 200,
                    pixel_height: 200,
                },
            })
        }
    }

    #[test]
    fn observation_is_ordered_versioned_and_preserves_partial_results() {
        let mut provider = FakeObservationProvider {
            calls: Vec::new(),
            succeed: true,
            capture_bytes: 4,
        };
        let snapshot = observe_with(
            ObservationScope {
                accessibility: Some(AccessibilityScope {
                    depth: Some(2),
                    max_elements: Some(1),
                    app: Some("fixture".into()),
                }),
                capture: Some(CaptureScope {
                    display: Some("left".into()),
                    region: None,
                    max_bytes: Some(4),
                }),
                ..ObservationScope::default()
            },
            7,
            42,
            &mut provider,
        );
        assert_eq!(
            provider.calls,
            vec!["displays", "windows", "cursor", "accessibility", "capture"]
        );
        assert_eq!(snapshot.state_version, 7);
        assert_eq!(snapshot.timestamp_ms, 42);
        assert!(snapshot.errors.is_empty());
        assert_eq!(snapshot.displays.unwrap()[0].bounds.x, -100);
        assert_eq!(snapshot.cursor.unwrap(), CursorState { x: -2, y: 3 });
        assert!(snapshot.accessibility.unwrap().truncated);
        assert!(snapshot.effective_scope.capture);

        let mut provider = FakeObservationProvider {
            calls: Vec::new(),
            succeed: false,
            capture_bytes: 0,
        };
        let snapshot = observe_with(ObservationScope::default(), 8, 43, &mut provider);
        assert_eq!(snapshot.errors.len(), 3);
        assert!(snapshot.displays.is_none());
        assert!(snapshot.windows.is_none());
        assert!(snapshot.cursor.is_none());
        assert_eq!(
            snapshot.effective_scope,
            EffectiveObservationScope::default()
        );
    }

    #[test]
    fn observation_capture_budget_never_silently_scales() {
        let mut provider = FakeObservationProvider {
            calls: Vec::new(),
            succeed: true,
            capture_bytes: 9,
        };
        let snapshot = observe_with(
            ObservationScope {
                displays: false,
                windows: false,
                cursor: false,
                accessibility: None,
                capture: Some(CaptureScope {
                    display: None,
                    region: Some(CaptureRegion {
                        x: 0,
                        y: 0,
                        width: 2,
                        height: 2,
                    }),
                    max_bytes: Some(8),
                }),
            },
            1,
            0,
            &mut provider,
        );
        assert!(snapshot.capture.is_none());
        assert!(!snapshot.effective_scope.capture);
        assert_eq!(snapshot.errors.len(), 1);
        assert!(snapshot.errors[0]
            .message
            .contains("exceeding the 8 byte budget"));
    }

    #[test]
    fn observation_scope_rejects_unbounded_or_empty_requests() {
        assert!(ObservationScope {
            displays: false,
            windows: false,
            cursor: false,
            accessibility: None,
            capture: None,
        }
        .validate()
        .is_err());
        assert!(ObservationScope {
            capture: Some(CaptureScope {
                display: None,
                region: None,
                max_bytes: None,
            }),
            ..ObservationScope::default()
        }
        .validate()
        .is_err());
        assert!(ObservationScope {
            capture: Some(CaptureScope {
                display: Some("primary".into()),
                region: None,
                max_bytes: Some(16 * 1024 * 1024 + 1),
            }),
            ..ObservationScope::default()
        }
        .validate()
        .is_err());
    }

    #[test]
    fn mutation_gate_is_nonblocking_and_reentrant_only_after_release() {
        let _serial = TEST_MUTATION_LOCK.lock().unwrap();
        let gate = MutationGuard::try_acquire().unwrap();
        assert!(matches!(MutationGuard::try_acquire(), Err(Error::Busy(_))));
        drop(gate);
        assert!(MutationGuard::try_acquire().is_ok());
    }

    #[test]
    fn active_action_cancellation_linearizes_with_completion() {
        let token = CancellationToken::default();
        let active = ActiveAction::register("engine-test-active", token.clone()).unwrap();
        assert!(
            ActiveAction::register("engine-test-active", CancellationToken::default()).is_err()
        );
        assert_eq!(cancel_action("engine-test-active"), CancelStatus::Signalled);
        assert_eq!(
            cancel_action("engine-test-active"),
            CancelStatus::AlreadySignalled
        );
        assert!(token.is_cancelled());
        drop(active);
        assert_eq!(cancel_action("engine-test-active"), CancelStatus::NotActive);
    }

    #[test]
    fn submission_tracking_distinguishes_unknown_partial_and_cleanup() {
        let context = ControlContext::for_action(CancellationToken::default());
        context.mark_mutation();
        let guard = SubmissionGuard::install(&context);
        record_hid_submission(&Err(Error::SendFailed("uncertain".into())));
        assert_eq!(context.submission_status(), SubmissionStatus::Unknown);
        record_hid_submission(&Ok(()));
        assert_eq!(context.submission_status(), SubmissionStatus::Emitted);
        record_hid_submission(&Err(Error::SendFailed("partial".into())));
        assert_eq!(context.submission_status(), SubmissionStatus::Partial);
        {
            let _pause = SubmissionPause::install();
            record_hid_submission(&Ok(()));
        }
        assert_eq!(context.submission_status(), SubmissionStatus::Partial);
        drop(guard);

        let context = ControlContext::for_action(CancellationToken::default());
        context.mark_mutation();
        let _guard = SubmissionGuard::install(&context);
        record_window_submission(&Ok(()));
        assert_eq!(context.submission_status(), SubmissionStatus::Submitted);
    }

    #[test]
    fn action_ids_are_bounded_ascii_correlation_ids() {
        let longest_valid = "a".repeat(128);
        let too_long = "a".repeat(129);
        for valid in ["a", "fixture-move:1_test.2-3", longest_valid.as_str()] {
            assert!(validate_action_id(valid).is_ok(), "{valid}");
        }
        for invalid in ["", "has space", "slash/id", "é", too_long.as_str()] {
            assert!(validate_action_id(invalid).is_err(), "{invalid}");
        }
    }

    #[test]
    fn receipt_json_keeps_submission_verification_and_cleanup_shapes() {
        let receipt = ActionReceipt::new("fixture-1", 7);
        assert_eq!(
            serde_json::to_value(receipt).unwrap(),
            serde_json::json!({
                "action_id": "fixture-1",
                "state_version": 7,
                "validated": true,
                "submission": {"status": "not_attempted"},
                "verification": {"status": "not_requested"},
                "cleanup": {"status": "not_needed"}
            })
        );
    }

    #[test]
    fn cancellation_is_shared_and_idempotent() {
        let token = CancellationToken::default();
        let clone = token.clone();
        assert!(!token.is_cancelled());
        assert!(token.cancel());
        assert!(!clone.cancel());
        assert!(clone.is_cancelled());
    }

    #[test]
    fn capability_probe_preserves_permission_and_runtime_distinction() {
        let denied = FeatureCapability::new(true, Some("test"), PermissionStatus::Unknown)
            .probe(Err(Error::PermissionDenied("denied".into())));
        assert!(denied.supported);
        assert_eq!(denied.status, CapabilityStatus::Unavailable);
        assert_eq!(denied.permission, PermissionStatus::Denied);

        let available =
            FeatureCapability::new(true, Some("test"), PermissionStatus::NotRequired).probe(Ok(()));
        assert_eq!(available.status, CapabilityStatus::Available);
        assert_eq!(available.permission, PermissionStatus::NotRequired);
    }

    #[test]
    fn capability_json_uses_stable_snake_case_statuses() {
        let capability =
            FeatureCapability::new(true, Some("test"), PermissionStatus::NotApplicable);
        assert_eq!(
            serde_json::to_value(capability).unwrap(),
            serde_json::json!({
                "supported": true,
                "status": "unknown",
                "backend": "test",
                "permission": "not_applicable"
            })
        );
    }

    #[test]
    fn cancelled_context_stops_before_failsafe_or_sleep() {
        let context = ControlContext::default();
        context.cancellation.cancel();
        assert!(matches!(context.checkpoint(), Err(Error::Cancelled(_))));
        assert!(matches!(
            context.sleep(Duration::from_secs(1)),
            Err(Error::Cancelled(_))
        ));
    }
}
