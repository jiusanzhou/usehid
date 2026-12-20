//! Test-owned loopback browser acceptance, shared by the example and ignored test.
//!
//! This is deliberately a harness, not a production browser launcher. It starts
//! a separate native browser process with an empty temporary profile, selects
//! only that test window, and uses server-side POST receipts as the application
//! oracle. No existing browser, external website, or persistent profile is used.

#[cfg(target_os = "linux")]
use serde_json::json;
#[cfg(not(target_os = "linux"))]
use serde_json::{json, Value};
#[cfg(not(target_os = "linux"))]
use std::collections::HashMap;
#[cfg(not(target_os = "linux"))]
use std::io::{Read, Write};
#[cfg(not(target_os = "linux"))]
use std::net::{TcpListener, TcpStream};
#[cfg(not(target_os = "linux"))]
use std::path::PathBuf;
#[cfg(not(target_os = "linux"))]
use std::process::{Child, Command};
#[cfg(not(target_os = "linux"))]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(not(target_os = "linux"))]
use std::sync::{Arc, Mutex};
#[cfg(not(target_os = "linux"))]
use std::thread::JoinHandle;
#[cfg(not(target_os = "linux"))]
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use usehid::AgentHID;

#[cfg(not(target_os = "linux"))]
const AUTHORIZATION: &str = "I_AUTHORIZE_ISOLATED_BROWSER_CHANGES";
#[cfg(not(target_os = "linux"))]
const FIELD_NAME: &str = "fixture_token";
#[cfg(not(target_os = "linux"))]
const CASE_FIELD_NAME: &str = "fixture_case";
#[cfg(not(target_os = "linux"))]
const MAX_HEADER_BYTES: usize = 16 * 1024;
#[cfg(not(target_os = "linux"))]
const MAX_BODY_BYTES: usize = 4096;

#[cfg(not(target_os = "linux"))]
pub fn run_authorized() -> Result<(), String> {
    if std::env::var("USEHID_BROWSER_ACCEPTANCE").ok().as_deref() != Some(AUTHORIZATION) {
        return Err(
            "set USEHID_BROWSER_ACCEPTANCE=I_AUTHORIZE_ISOLATED_BROWSER_CHANGES to launch only a test-owned browser"
                .into(),
        );
    }
    let server = LoopbackServer::start()?;
    let case = unique_case();
    run_browser_case(&server, &case, &format!("fixture-{case}-one"), true)?;
    println!("PASS: semantic typing and clicking produced a verified local POST");

    // Start a second isolated browser instead of reusing an address bar, another
    // tab, or an old AX value. A wrong verifier cannot hide an actual POST.
    run_browser_case(&server, &case, &format!("fixture-{case}-two"), false)?;
    println!("PASS: a wrong verifier preserved the independently confirmed POST");
    Ok(())
}

#[cfg(target_os = "linux")]
pub fn run_authorized() -> Result<(), String> {
    if std::env::var("USEHID_DESKTOP_ACCEPTANCE").ok().as_deref()
        != Some("I_AUTHORIZE_TEST_OWNED_DESKTOP_CHANGES")
    {
        return Err(
            "set USEHID_DESKTOP_ACCEPTANCE=I_AUTHORIZE_TEST_OWNED_DESKTOP_CHANGES for the unsupported-target assertion"
                .into(),
        );
    }
    let result = AgentHID::new().execute_json(
        &json!({
            "action": "act", "action_id": "linux-browser-target-unsupported",
            "request": {"action": "click", "target": {
                "window_id": "no-browser-is-created", "role": "button", "name": "Submit fixture"
            }}
        })
        .to_string(),
    );
    let result = serde_json::to_value(result).map_err(|error| error.to_string())?;
    if result["error"] != "unsupported_platform"
        || result["receipt"]["submission"]["status"] != "not_attempted"
    {
        return Err(format!(
            "expected unsupported Linux target without input: {result}"
        ));
    }
    println!("PASS: Linux rejects semantic targets without starting a browser");
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn run_browser_case(
    server: &LoopbackServer,
    case: &str,
    token: &str,
    verify_output: bool,
) -> Result<(), String> {
    let mut browser = TestBrowser::start(case, &server.url(case, token))?;
    let mut agent = AgentHID::new();
    let window_id = select_test_window(&mut agent, case).map_err(|error| {
        format!(
            "{error}; test browser exit status: {:?}; loopback requests: {}",
            browser.child.try_wait(),
            server.request_count()
        )
    })?;
    reset_failsafe_inside_test_window(&mut agent, &window_id)?;
    execute(
        &mut agent,
        json!({"action": "window_focus", "id": window_id}),
    )?;
    let ready = execute_raw(
        &mut agent,
        json!({
            "action": "wait_for",
            "condition": {"element": {"target": {
                "window_id": window_id, "role": "text_field", "name": "Fixture token",
                "depth": 8, "max_elements": 1000
            }}},
            "timeout_ms": 10000
        }),
    )?;
    if ready["success"] != true {
        return Err(format!(
            "browser input did not become ready: {ready}; requests: {}; browser: {:?}",
            server.request_count(),
            browser.child.try_wait()
        ));
    }
    let clicked = submit_token(&mut agent, &window_id, token, verify_output)?;
    server.wait_for_submission(token)?;
    if verify_output {
        if clicked["success"] != true {
            return Err(format!("verified browser submission failed: {clicked}"));
        }
    } else {
        if clicked["success"] != false
            || clicked["error"] != "verification_failed"
            || clicked["receipt"]["submission"]["status"] != "emitted"
            || clicked["receipt"]["verification"]["status"] != "failed"
        {
            return Err(format!(
                "wrong verifier must preserve the emitted submission receipt: {clicked}"
            ));
        }
    }
    drop(browser);
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn submit_token(
    agent: &mut AgentHID,
    window_id: &str,
    token: &str,
    verify_output: bool,
) -> Result<Value, String> {
    let input = json!({
        "window_id": window_id, "role": "text_field", "name": "Fixture token", "depth": 8, "max_elements": 1000
    });
    execute(
        agent,
        json!({
            "action": "act", "action_id": format!("browser-type-{token}"),
            "request": {"action": "type", "text": token, "target": input},
            "verify": {
                "condition": {"element": {"target": {
                    "window_id": window_id, "role": "text_field", "name": "Fixture token",
                    "value": token, "depth": 8, "max_elements": 1000
                }}},
                "timeout_ms": 3000
            }
        }),
    )?;
    let output = if cfg!(target_os = "windows") {
        json!({
            "window_id": window_id, "native_role": "Text", "name": format!("submitted:{token}"), "depth": 8, "max_elements": 1000
        })
    } else {
        json!({
            "window_id": window_id, "native_role": "AXStaticText", "value": format!("submitted:{token}"), "depth": 8, "max_elements": 1000
        })
    };
    execute_raw(
        agent,
        json!({
            "action": "act", "action_id": format!("browser-submit-{token}"),
            "request": {"action": "click", "target": {
                "window_id": window_id, "role": "button", "name": "Submit fixture", "depth": 8, "max_elements": 1000
            }},
            "verify": {
                "condition": {"element": {"target": if verify_output {
                    output
                } else {
                    json!({"window_id": window_id, "name": "submitted:not-the-actual-token", "depth": 8, "max_elements": 1000})
                }}},
                "timeout_ms": if verify_output { 3000 } else { 0 }
            }
        }),
    )
}

#[cfg(not(target_os = "linux"))]
fn execute_raw(agent: &mut AgentHID, request: Value) -> Result<Value, String> {
    let result = agent.execute_json(&request.to_string());
    serde_json::to_value(&result).map_err(|error| error.to_string())
}

#[cfg(not(target_os = "linux"))]
fn execute(agent: &mut AgentHID, request: Value) -> Result<Value, String> {
    let action = request["action"].as_str().unwrap_or("unknown").to_owned();
    let value = execute_raw(agent, request)?;
    if value["success"] == true {
        Ok(value)
    } else {
        Err(format!("{action} failed: {value}"))
    }
}

#[cfg(not(target_os = "linux"))]
fn select_test_window(agent: &mut AgentHID, case: &str) -> Result<String, String> {
    let title = test_title(case);
    let waited = execute_raw(
        agent,
        json!({
            "action": "wait_for_window", "title": title, "timeout_ms": 15000,
            "poll_interval_ms": 100, "diagnostics": true
        }),
    )?;
    if waited["success"] != true {
        return Err(format!(
            "could not identify a new native window for the isolated browser: {waited}"
        ));
    }
    let windows = waited["windows"]
        .as_array()
        .ok_or_else(|| format!("test browser wait returned no window list: {waited}"))?;
    if windows.len() != 1
        || !windows[0]["title"]
            .as_str()
            .is_some_and(|t| t.contains(case))
    {
        return Err(format!(
            "expected one explicitly owned browser window: {waited}"
        ));
    }
    windows[0]["id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| format!("test browser has no native window ID: {waited}"))
}

#[cfg(not(target_os = "linux"))]
fn reset_failsafe_inside_test_window(agent: &mut AgentHID, id: &str) -> Result<(), String> {
    let windows = execute(agent, json!({"action": "window_list"}))?;
    let bounds = windows["windows"]
        .as_array()
        .and_then(|windows| windows.iter().find(|window| window["id"] == id))
        .map(|window| window["bounds"].clone())
        .ok_or_else(|| format!("could not locate the test browser bounds: {windows}"))?;
    let x = bounds["x"].as_i64().unwrap_or(0) + bounds["width"].as_i64().unwrap_or(1) / 2;
    let y = bounds["y"].as_i64().unwrap_or(0) + bounds["height"].as_i64().unwrap_or(1) / 2;
    execute(agent, json!({"action": "failsafe_disable"}))?;
    execute(agent, json!({"action": "move_to", "x": x, "y": y}))?;
    execute(agent, json!({"action": "failsafe_enable"}))?;
    execute(agent, json!({"action": "failsafe_reset"}))?;
    Ok(())
}

#[cfg(not(target_os = "linux"))]
fn test_title(case: &str) -> String {
    // Keep this unique caption short: native browser window titles may truncate
    // long document titles with an ellipsis.
    format!("useHID-{case}")
}

#[cfg(not(target_os = "linux"))]
fn unique_case() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    format!("{nanos:x}")
}

#[cfg(not(target_os = "linux"))]
struct TestBrowser {
    child: Child,
    directory: PathBuf,
}

#[cfg(not(target_os = "linux"))]
impl TestBrowser {
    fn start(case: &str, url: &str) -> Result<Self, String> {
        let directory = std::env::temp_dir().join(format!("usehid-browser-profile-{case}"));
        std::fs::create_dir(&directory)
            .map_err(|error| format!("create temporary browser profile: {error}"))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&directory, std::fs::Permissions::from_mode(0o700))
                .map_err(|error| format!("restrict temporary browser profile: {error}"))?;
        }
        let binary = browser_binary()?;
        let child = Command::new(binary)
            .arg(format!("--user-data-dir={}", directory.display()))
            .args([
                "--no-first-run",
                "--no-default-browser-check",
                "--disable-background-networking",
                "--disable-component-update",
                "--disable-default-apps",
                "--disable-sync",
                "--disable-session-crashed-bubble",
                "--hide-crash-restore-bubble",
                "--disable-search-engine-choice-screen",
                "--force-renderer-accessibility",
            ])
            .arg(format!("--app={url}"))
            .spawn()
            .map_err(|error| format!("start test-owned browser: {error}"))?;
        Ok(Self { child, directory })
    }
}

#[cfg(not(target_os = "linux"))]
impl Drop for TestBrowser {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

#[cfg(not(target_os = "linux"))]
fn browser_binary() -> Result<PathBuf, String> {
    if let Some(binary) =
        std::env::var_os("USEHID_BROWSER_BINARY").filter(|value| !value.is_empty())
    {
        let binary = PathBuf::from(binary);
        if binary.is_file() {
            return Ok(binary);
        }
        return Err(format!(
            "USEHID_BROWSER_BINARY does not name an executable file: {}",
            binary.display()
        ));
    }
    let candidates: Vec<PathBuf> = if cfg!(target_os = "macos") {
        vec![
            "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome".into(),
            "/Applications/Chromium.app/Contents/MacOS/Chromium".into(),
        ]
    } else if cfg!(target_os = "windows") {
        vec![
            "C:/Program Files/Google/Chrome/Application/chrome.exe".into(),
            "C:/Program Files (x86)/Google/Chrome/Application/chrome.exe".into(),
            "C:/Program Files/Chromium/Application/chrome.exe".into(),
        ]
    } else {
        Vec::new()
    };
    candidates
        .into_iter()
        .find(|path| path.is_file())
        .ok_or_else(|| "set USEHID_BROWSER_BINARY to a Chrome/Chromium executable".into())
}

#[cfg(not(target_os = "linux"))]
struct LoopbackServer {
    url: String,
    submissions: Arc<Mutex<Vec<String>>>,
    request_count: Arc<AtomicU64>,
    stop: Arc<std::sync::atomic::AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

#[cfg(not(target_os = "linux"))]
impl LoopbackServer {
    fn start() -> Result<Self, String> {
        let listener = TcpListener::bind("127.0.0.1:0")
            .map_err(|error| format!("bind loopback fixture: {error}"))?;
        let url = format!(
            "http://{}",
            listener.local_addr().map_err(|error| error.to_string())?
        );
        let submissions = Arc::new(Mutex::new(Vec::new()));
        let request_count = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let worker_submissions = Arc::clone(&submissions);
        let worker_request_count = Arc::clone(&request_count);
        let worker_stop = Arc::clone(&stop);
        let worker = std::thread::spawn(move || {
            for stream in listener.incoming() {
                if worker_stop.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(mut stream) = stream else { continue };
                worker_request_count.fetch_add(1, Ordering::SeqCst);
                let _ = handle_connection(&mut stream, &worker_submissions);
            }
        });
        Ok(Self {
            url,
            submissions,
            request_count,
            stop,
            worker: Some(worker),
        })
    }

    fn url(&self, case: &str, token: &str) -> String {
        format!("{}/case/{case}/{token}", self.url)
    }

    fn request_count(&self) -> u64 {
        self.request_count.load(Ordering::SeqCst)
    }

    fn wait_for_submission(&self, expected: &str) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(5);
        loop {
            let submissions = self.submissions.lock().map_err(|error| error.to_string())?;
            if submissions.contains(&expected.to_owned()) {
                return Ok(());
            }
            drop(submissions);
            if Instant::now() >= deadline {
                return Err("browser did not POST the expected test token to loopback".into());
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

#[cfg(not(target_os = "linux"))]
impl Drop for LoopbackServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(address) = self
            .url
            .trim_start_matches("http://")
            .parse::<std::net::SocketAddr>()
        {
            let _ = TcpStream::connect(address);
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(not(target_os = "linux"))]
fn handle_connection(
    stream: &mut TcpStream,
    submissions: &Mutex<Vec<String>>,
) -> Result<(), String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .map_err(|error| error.to_string())?;
    let request = read_request(stream)?;
    let mut parts = request.target.splitn(2, '?');
    let path = parts.next().unwrap_or_default();
    let (status, body) = if request.method == "GET" {
        match path
            .strip_prefix("/case/")
            .and_then(|path| path.split_once('/'))
        {
            Some((case, token)) if valid_token(case) && valid_token(token) => {
                ("200 OK", fixture_page(case, None))
            }
            _ => ("404 Not Found", "not found".into()),
        }
    } else if request.method == "POST" && path == "/submit" {
        let fields = form_fields(&request.body);
        match (fields.get(CASE_FIELD_NAME), fields.get(FIELD_NAME)) {
            (Some(case), Some(token)) if valid_token(case) && valid_token(token) => {
                submissions
                    .lock()
                    .map_err(|error| error.to_string())?
                    .push(token.clone());
                ("200 OK", fixture_page(case, Some(token)))
            }
            _ => ("400 Bad Request", "invalid test token".into()),
        }
    } else {
        ("404 Not Found", "not found".into())
    };
    let response = format!(
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    stream
        .write_all(response.as_bytes())
        .map_err(|error| format!("write loopback response: {error}"))
}

#[cfg(not(target_os = "linux"))]
fn fixture_page(case: &str, result: Option<&str>) -> String {
    let result = result
        .map(|token| format!(r#"<p id="result">submitted:{token}</p>"#))
        .unwrap_or_default();
    format!(
        r#"<!doctype html><html><head><meta charset="utf-8"><title>{}</title></head>
<body><main><h1>Isolated browser fixture</h1><form action="/submit" method="post">
<input type="hidden" name="{CASE_FIELD_NAME}" value="{case}">
<label for="fixture-token">Fixture token</label>
<input id="fixture-token" name="{FIELD_NAME}" aria-label="Fixture token" autocomplete="off" value="">
<button type="submit">Submit fixture</button></form>{result}</main></body></html>"#,
        test_title(case)
    )
}

#[cfg(not(target_os = "linux"))]
fn valid_token(token: &str) -> bool {
    !token.is_empty()
        && token.len() <= 128
        && token
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_'))
}

#[cfg(not(target_os = "linux"))]
struct Request {
    method: String,
    target: String,
    body: String,
}

#[cfg(not(target_os = "linux"))]
fn read_request(stream: &mut impl Read) -> Result<Request, String> {
    let mut bytes = Vec::new();
    let header_end = loop {
        if let Some(index) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break index + 4;
        }
        if bytes.len() >= MAX_HEADER_BYTES {
            return Err("request headers exceed the fixture limit".into());
        }
        let mut buffer = [0_u8; 1024];
        let count = stream
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if count == 0 {
            return Err("incomplete HTTP request".into());
        }
        bytes.extend_from_slice(&buffer[..count]);
    };
    let headers = std::str::from_utf8(&bytes[..header_end]).map_err(|error| error.to_string())?;
    let mut lines = headers.split("\r\n");
    let request_line = lines.next().ok_or("missing HTTP request line")?;
    let mut request_parts = request_line.split_whitespace();
    let method = request_parts
        .next()
        .ok_or("missing HTTP method")?
        .to_owned();
    let target = request_parts
        .next()
        .ok_or("missing HTTP target")?
        .to_owned();
    let content_length = lines
        .filter_map(|line| line.split_once(':'))
        .find(|(name, _)| name.eq_ignore_ascii_case("content-length"))
        .map(|(_, value)| value.trim().parse::<usize>())
        .transpose()
        .map_err(|_| "invalid content-length".to_owned())?
        .unwrap_or(0);
    if content_length > MAX_BODY_BYTES {
        return Err("request body exceeds the fixture limit".into());
    }
    while bytes.len() < header_end + content_length {
        let mut buffer = [0_u8; 1024];
        let count = stream
            .read(&mut buffer)
            .map_err(|error| error.to_string())?;
        if count == 0 {
            return Err("incomplete HTTP request body".into());
        }
        bytes.extend_from_slice(&buffer[..count]);
    }
    let body = String::from_utf8(bytes[header_end..header_end + content_length].to_vec())
        .map_err(|error| error.to_string())?;
    Ok(Request {
        method,
        target,
        body,
    })
}

#[cfg(not(target_os = "linux"))]
fn form_fields(body: &str) -> HashMap<String, String> {
    body.split('&')
        .filter_map(|field| field.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect()
}

#[cfg(all(test, not(target_os = "linux")))]
mod tests {
    use super::*;

    #[test]
    fn loopback_form_parsing_and_html_are_bounded_to_test_tokens() {
        let fields = form_fields("fixture_token=fixture-abc_123&fixture_case=abc&other=value");
        assert_eq!(
            fields.get(FIELD_NAME).map(String::as_str),
            Some("fixture-abc_123")
        );
        assert!(valid_token("fixture-abc_123"));
        for token in ["", "a b", "<script>", "a&b", "a=b"] {
            assert!(!valid_token(token));
        }
        let page = fixture_page("abc", Some("fixture-abc"));
        assert!(page.contains("submitted:fixture-abc"));
        assert!(page.contains("aria-label=\"Fixture token\""));
    }

    #[test]
    fn reads_content_length_instead_of_assuming_one_packet() {
        let input = b"POST /submit HTTP/1.1\r\nContent-Length: 25\r\n\r\nfixture_token=fixture-abc"
            .as_slice();
        let request = read_request(&mut &input[..]).unwrap();
        assert_eq!(request.method, "POST");
        assert_eq!(request.target, "/submit");
        assert_eq!(form_fields(&request.body)[FIELD_NAME], "fixture-abc");
    }

    #[test]
    fn browser_authorization_requires_a_separate_explicit_token() {
        assert_eq!(AUTHORIZATION, "I_AUTHORIZE_ISOLATED_BROWSER_CHANGES");
        assert_ne!(AUTHORIZATION, "I_AUTHORIZE_TEST_OWNED_DESKTOP_CHANGES");
    }
}
