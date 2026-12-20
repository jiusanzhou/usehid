use std::time::Duration;
use usehid::{AgentSession, EventCursor, JobStatus, SessionEventKind};

#[test]
fn public_session_executes_and_replays_a_real_core_request() {
    let session = AgentSession::new();
    let id = session
        .submit(r#"{"action":"validate","request":{"action":"click","x":1,"y":1}}"#)
        .unwrap();

    assert_eq!(
        session
            .wait_for(id, Some(Duration::from_secs(5)))
            .unwrap()
            .status,
        JobStatus::Succeeded
    );
    assert_eq!(session.result(id).unwrap().valid, Some(true));

    let events = session
        .next_event(EventCursor(0), Some(Duration::ZERO))
        .unwrap();
    assert_eq!(events.len(), 3);
    assert_eq!(events[0].kind, SessionEventKind::Accepted);
    assert_eq!(events[1].kind, SessionEventKind::Started);
    assert_eq!(events[2].kind, SessionEventKind::Terminal);
    assert_eq!(events[2].result.as_ref().unwrap().valid, Some(true));

    session.close().unwrap();
    assert!(session.submit(r#"{"action":"capabilities"}"#).is_err());
}
