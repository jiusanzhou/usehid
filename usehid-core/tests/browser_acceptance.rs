//! Explicitly authorized browser acceptance with an isolated native browser.
//! Nothing here uses a user's browser, existing profile, or an external website.

#[path = "../examples/support/agent_browser.rs"]
mod agent_browser;

#[cfg(not(target_os = "linux"))]
#[test]
#[ignore = "requires explicit authorization and an isolated interactive browser"]
fn test_owned_browser_semantic_submission() {
    agent_browser::run_authorized().expect("isolated browser semantic submission");
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires explicit desktop authorization and a provisioned interactive runner"]
fn test_browser_element_target_is_explicitly_unsupported() {
    agent_browser::run_authorized().expect("Linux must reject semantic targets without a browser");
}
