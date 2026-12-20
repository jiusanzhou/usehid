//! Explicitly authorized, isolated browser task: type, submit, and verify locally.
//!
//! This harness never opens Spotlight, an external website, or an existing
//! browser profile. Set USEHID_BROWSER_BINARY to your Chrome/Chromium executable
//! if automatic discovery does not find it, then set the authorization token
//! documented in examples/README.md before running it.

#[path = "support/agent_browser.rs"]
mod agent_browser;

fn main() {
    if let Err(error) = agent_browser::run_authorized() {
        eprintln!("{error}");
        std::process::exit(2);
    }
}
