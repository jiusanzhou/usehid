//! Explicitly authorized, test-owned desktop acceptance scenarios.
//! Normal workspace tests compile but never start the fixture process.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use usehid::AgentHID;

const AUTHORIZATION: &str = "I_AUTHORIZE_TEST_OWNED_DESKTOP_CHANGES";

fn authorized_value(value: Option<&str>) -> bool {
    value == Some(AUTHORIZATION)
}

fn is_authorized() -> bool {
    authorized_value(std::env::var("USEHID_DESKTOP_ACCEPTANCE").ok().as_deref())
}

#[test]
fn authorization_requires_the_exact_explicit_token() {
    assert!(!authorized_value(None));
    assert!(!authorized_value(Some("true")));
    assert!(!authorized_value(Some("1")));
    assert!(authorized_value(Some(AUTHORIZATION)));
}

struct Fixture {
    child: Child,
    directory: PathBuf,
    title: String,
    events: PathBuf,
    commands: PathBuf,
}

impl Fixture {
    fn spawn_semantic() -> Self {
        #[cfg(target_os = "macos")]
        {
            Self::spawn_native()
        }
        #[cfg(not(target_os = "macos"))]
        Self::spawn()
    }

    #[cfg(target_os = "macos")]
    fn spawn_native() -> Self {
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let title = format!("useHID-acceptance-{}-{unique}", std::process::id());
        let directory = std::env::temp_dir().join(format!("usehid-acceptance-{unique}"));
        std::fs::create_dir(&directory).unwrap();
        let ready = directory.join("ready.json");
        let events = directory.join("events.jsonl");
        let commands = directory.join("commands.jsonl");
        let executable = directory.join("fixture");
        let source = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../fixtures/desktop/acceptance_fixture_macos.swift");
        let compiled = Command::new("xcrun")
            .arg("swiftc")
            .arg(source)
            .args(["-o"])
            .arg(&executable)
            .status()
            .expect("compile the test-owned native fixture");
        assert!(compiled.success(), "native fixture compilation failed");
        Self::spawn_process(
            &mut Command::new(executable),
            title,
            directory,
            events,
            commands,
            ready,
        )
    }

    fn spawn_process(
        command: &mut Command,
        title: String,
        directory: PathBuf,
        events: PathBuf,
        commands: PathBuf,
        ready: PathBuf,
    ) -> Self {
        assert!(
            is_authorized(),
            "desktop acceptance requires the exact token"
        );
        let child = command
            .arg("--title")
            .arg(&title)
            .arg("--ready")
            .arg(&ready)
            .arg("--events")
            .arg(&events)
            .arg("--commands")
            .arg(&commands)
            .spawn()
            .expect("start the test-owned fixture");
        let mut guard = Self {
            child,
            directory,
            title,
            events,
            commands,
        };
        guard.wait_until_ready(&ready);
        guard
    }

    fn spawn() -> Self {
        assert!(
            is_authorized(),
            "desktop acceptance requires the exact USEHID_DESKTOP_ACCEPTANCE token"
        );
        let unique = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let title = format!("useHID-acceptance-{}-{unique}", std::process::id());
        let directory = std::env::temp_dir().join(format!("usehid-acceptance-{unique}"));
        std::fs::create_dir(&directory).unwrap();
        let ready = directory.join("ready.json");
        let events = directory.join("events.jsonl");
        let commands = directory.join("commands.jsonl");
        let fixture =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../fixtures/desktop/acceptance_fixture.py");
        let python =
            std::env::var("USEHID_DESKTOP_FIXTURE_PYTHON").unwrap_or_else(|_| "python3".into());
        let child = Command::new(python)
            .arg(fixture)
            .arg("--title")
            .arg(&title)
            .arg("--ready")
            .arg(&ready)
            .arg("--events")
            .arg(&events)
            .arg("--commands")
            .arg(&commands)
            .spawn()
            .expect("start the test-owned fixture with a provisioned Python/Tk");
        let mut guard = Self {
            child,
            directory,
            title,
            events,
            commands,
        };
        guard.wait_until_ready(&ready);
        guard
    }

    fn wait_until_ready(&mut self, ready: &Path) {
        let deadline = Instant::now() + Duration::from_secs(15);
        loop {
            if let Ok(contents) = std::fs::read_to_string(ready) {
                let value: serde_json::Value = serde_json::from_str(&contents).unwrap();
                assert_eq!(value["title"].as_str(), Some(self.title.as_str()));
                assert!(value["native_id"].as_str().is_some());
                return;
            }
            if let Some(status) = self.child.try_wait().unwrap() {
                panic!("desktop fixture exited before becoming ready: {status}");
            }
            assert!(
                Instant::now() < deadline,
                "desktop fixture startup timed out"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn recorded_events(&self) -> Vec<serde_json::Value> {
        let Ok(contents) = std::fs::read_to_string(&self.events) else {
            return Vec::new();
        };
        contents
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    fn wait_for_recorded_event(&self, kind: &str) {
        self.wait_for_recorded_event_after(kind, 0);
    }

    fn wait_for_recorded_event_after(&self, kind: &str, start: usize) {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let events = self.recorded_events();
            if events.iter().skip(start).any(|event| {
                event["kind"].as_str() == Some(kind)
                    && event["title"].as_str() == Some(self.title.as_str())
            }) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "fixture did not independently record the expected {kind} event after index {start}: {events:?}"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn app_action_count(&self, control: &str) -> usize {
        self.recorded_events()
            .iter()
            .filter(|event| {
                event["kind"] == "app_action"
                    && event["control"] == control
                    && event["title"] == self.title
            })
            .count()
    }

    fn wait_for_app_actions(&self, control: &str, count: usize) {
        let deadline = Instant::now() + Duration::from_secs(3);
        while self.app_action_count(control) < count {
            assert!(
                Instant::now() < deadline,
                "fixture did not independently record {count} {control} actions: {:?}",
                self.recorded_events()
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn wait_for_app_text(&self, value: &str) {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let events = self.recorded_events();
            if events.iter().any(|event| {
                event["kind"] == "app_text"
                    && event["title"] == self.title
                    && event["value"] == value
            }) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "fixture did not independently receive text {value:?}: {events:?}"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }

    fn control(&self, kind: &str, fields: serde_json::Value) -> usize {
        use std::io::Write;
        let start = self.recorded_events().len();
        let mut command = serde_json::json!({"kind": kind});
        command
            .as_object_mut()
            .unwrap()
            .extend(fields.as_object().unwrap().clone());
        let mut file = std::fs::OpenOptions::new()
            .append(true)
            .open(&self.commands)
            .unwrap();
        writeln!(file, "{command}").unwrap();
        start
    }

    fn wait_for_control(&self, kind: &str, start: usize) {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            let events = self.recorded_events();
            if events.iter().skip(start).any(|event| {
                event["kind"] == "fixture_control"
                    && event["title"] == self.title
                    && event["operation"]["kind"] == kind
            }) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "fixture command did not complete"
            );
            std::thread::sleep(Duration::from_millis(25));
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

fn execute(agent: &mut AgentHID, request: serde_json::Value) -> serde_json::Value {
    let result = agent.execute_json(&request.to_string());
    assert!(result.success, "Agent request failed: {result:?}");
    serde_json::to_value(result).unwrap()
}

fn execute_failure(agent: &mut AgentHID, request: serde_json::Value) -> serde_json::Value {
    let result = agent.execute_json(&request.to_string());
    assert!(
        !result.success,
        "Agent request unexpectedly succeeded: {result:?}"
    );
    serde_json::to_value(result).unwrap()
}

fn reset_failsafe_inside_fixture(fixture: &Fixture, agent: &mut AgentHID) {
    let waited = execute(
        agent,
        serde_json::json!({"action": "wait_for_window", "title": fixture.title}),
    );
    let bounds = only_fixture_window(&waited, &fixture.title)["bounds"].clone();
    let x = bounds["x"].as_i64().unwrap() + bounds["width"].as_i64().unwrap() / 2;
    let y = bounds["y"].as_i64().unwrap() + bounds["height"].as_i64().unwrap() / 2;
    execute(agent, serde_json::json!({"action": "failsafe_disable"}));
    execute(
        agent,
        serde_json::json!({"action": "move_to", "x": x, "y": y}),
    );
    execute(agent, serde_json::json!({"action": "failsafe_enable"}));
    execute(agent, serde_json::json!({"action": "failsafe_reset"}));
}

fn focus_fixture(fixture: &Fixture, agent: &mut AgentHID, id: &str) {
    execute(
        agent,
        serde_json::json!({"action": "window_focus", "id": id}),
    );
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        let events = fixture.recorded_events();
        let focused = events
            .iter()
            .rev()
            .find(|event| matches!(event["kind"].as_str(), Some("focus_in" | "focus_out")))
            .is_some_and(|event| event["kind"] == "focus_in");
        if focused {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "fixture did not become focused: {events:?}"
        );
        std::thread::sleep(Duration::from_millis(25));
    }
}

fn grayscale_png_base64(width: u32, height: u32, pixels: &[u8]) -> String {
    use base64::Engine;

    let mut png = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut png, width, height);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(pixels).unwrap();
    }
    base64::engine::general_purpose::STANDARD.encode(png)
}

fn only_fixture_window(result: &serde_json::Value, title: &str) -> serde_json::Value {
    let windows = result["windows"].as_array().unwrap();
    assert_eq!(windows.len(), 1);
    assert_eq!(windows[0]["title"].as_str(), Some(title));
    windows[0].clone()
}

#[test]
#[ignore = "requires explicit desktop authorization and a provisioned interactive runner"]
fn test_owned_fixture_smoke() {
    let _fixture = Fixture::spawn();
}

#[test]
#[ignore = "requires explicit desktop authorization and a provisioned interactive runner"]
fn test_owned_fixture_agent_workflow() {
    let fixture = Fixture::spawn();
    let mut agent = AgentHID::new();
    reset_failsafe_inside_fixture(&fixture, &mut agent);

    let validated = agent.execute_json(
        &serde_json::json!({
            "action": "validate",
            "request": {"action": "click", "x": 200, "y": 200}
        })
        .to_string(),
    );
    assert_eq!(validated.valid, Some(true));
    assert!(!fixture
        .recorded_events()
        .iter()
        .any(|event| event["kind"] == "button"));

    let waited = execute(
        &mut agent,
        serde_json::json!({
            "action": "wait_for_window",
            "title": fixture.title,
            "timeout_ms": 5000,
            "diagnostics": true
        }),
    );
    let window = only_fixture_window(&waited, &fixture.title);
    let id = window["id"].as_str().unwrap().to_string();
    assert!(waited["diagnostics"]["attempts"].as_u64().unwrap() >= 1);

    focus_fixture(&fixture, &mut agent, &id);
    execute(
        &mut agent,
        serde_json::json!({"action": "window_move", "id": id, "x": 160, "y": 140}),
    );
    execute(
        &mut agent,
        serde_json::json!({"action": "window_resize", "id": id, "width": 500, "height": 340}),
    );

    let waited = execute(
        &mut agent,
        serde_json::json!({
            "action": "wait_for_window",
            "id": id,
            "timeout_ms": 5000
        }),
    );
    let window = only_fixture_window(&waited, &fixture.title);
    let bounds = window["bounds"].clone();
    let x = bounds["x"].as_i64().unwrap();
    let y = bounds["y"].as_i64().unwrap();
    let width = bounds["width"].as_u64().unwrap();
    let height = bounds["height"].as_u64().unwrap();
    assert!(width >= 100 && height >= 100);

    let displays = execute(&mut agent, serde_json::json!({"action": "display_list"}));
    assert!(!displays["displays"].as_array().unwrap().is_empty());

    let template = execute(
        &mut agent,
        serde_json::json!({
            "action": "screenshot_region",
            "x": x + 24,
            "y": y + 24,
            "width": 48,
            "height": 48
        }),
    );
    assert!(template["capture"]["pixel_width"].as_u64().unwrap() > 0);
    let region = serde_json::json!({
        "x": x + 12,
        "y": y + 12,
        "width": 72,
        "height": 72
    });
    let found = execute(
        &mut agent,
        serde_json::json!({
            "action": "wait_for_image",
            "template": template["data"],
            "region": region,
            "threshold": 0.99,
            "timeout_ms": 3000,
            "diagnostics": true
        }),
    );
    assert_eq!(found["found"], true);

    let found = execute(
        &mut agent,
        serde_json::json!({
            "action": "find_image",
            "template": template["data"],
            "region": region,
            "threshold": 0.99,
            "diagnostics": true
        }),
    );
    assert_eq!(found["found"], true);
    assert!(
        (found["x"].as_i64().unwrap() - (x + 24)).abs() <= 1
            && (found["y"].as_i64().unwrap() - (y + 24)).abs() <= 1,
        "image match location differs from the template origin: {found}"
    );

    execute(
        &mut agent,
        serde_json::json!({
            "action": "click",
            "x": x + 50,
            "y": y + 50,
            "button": "left"
        }),
    );
    fixture.wait_for_recorded_event("button");
    execute(
        &mut agent,
        serde_json::json!({"action": "key_press", "key": "a"}),
    );
    fixture.wait_for_recorded_event("key");
}

#[cfg(not(target_os = "linux"))]
#[test]
#[ignore = "requires explicit desktop authorization and a provisioned interactive runner"]
fn test_owned_fixture_semantic_targets() {
    let fixture = Fixture::spawn_semantic();
    let mut agent = AgentHID::new();
    reset_failsafe_inside_fixture(&fixture, &mut agent);
    let waited = execute(
        &mut agent,
        serde_json::json!({"action": "wait_for_window", "title": fixture.title}),
    );
    let id = only_fixture_window(&waited, &fixture.title)["id"]
        .as_str()
        .unwrap()
        .to_string();
    focus_fixture(&fixture, &mut agent, &id);
    execute(
        &mut agent,
        serde_json::json!({"action": "window_resize", "id": id, "width": 500, "height": 340}),
    );
    let primary = serde_json::json!({"window_id": id, "role": "button", "name": "Run", "depth": 8});
    let revision = execute(
        &mut agent,
        serde_json::json!({"action": "observe", "scope": {"windows": false, "cursor": false}}),
    )["snapshot"]["state_version"]
        .as_u64()
        .unwrap();
    let clicked = execute(
        &mut agent,
        serde_json::json!({
            "action": "act", "action_id": "semantic-click",
            "request": {"action": "click", "target": primary}
        }),
    );
    assert_eq!(
        clicked["receipt"]["state_version"].as_u64(),
        Some(revision + 1)
    );
    fixture.wait_for_recorded_event("app_action");
    assert_eq!(fixture.app_action_count("primary"), 1);

    let typed = agent.execute_json(
        &serde_json::json!({
            "action": "act", "action_id": "semantic-type",
            "request": {
                "action": "type", "text": "fixture-typed",
                "target": {"window_id": id, "role": "text_field", "depth": 8}
            },
            "verify": {
                "condition": {"element": {"target": {
                    "window_id": id, "role": "text_field", "value": "fixture-typed", "depth": 8
                }}},
                "timeout_ms": 3000
            }
        })
        .to_string(),
    );
    assert!(
        typed.success,
        "targeted typing failed: {typed:?}; independent fixture log: {:?}",
        fixture.recorded_events()
    );
    let typed = serde_json::to_value(typed).unwrap();
    assert_eq!(typed["receipt"]["verification"]["status"], "passed");
    fixture.wait_for_app_text("fixture-typed");

    let ambiguous = execute_failure(
        &mut agent,
        serde_json::json!({
            "action": "act", "action_id": "semantic-ambiguous",
            "request": {"action": "click", "target": {
                "window_id": id, "role": "button", "name": "Duplicate", "depth": 8
            }}
        }),
    );
    assert_eq!(ambiguous["error"], "invalid_params");
    assert!(ambiguous["message"]
        .as_str()
        .unwrap()
        .contains("target_ambiguous"));
    assert_eq!(fixture.app_action_count("duplicate"), 0);

    let rename = fixture.control("rename", serde_json::json!({"name": "Renamed"}));
    fixture.wait_for_control("rename", rename);
    let renamed = execute_failure(
        &mut agent,
        serde_json::json!({
            "action": "act", "action_id": "semantic-renamed",
            "request": {"action": "click", "target": primary}
        }),
    );
    assert_eq!(renamed["error"], "target_not_found");
    assert_eq!(fixture.app_action_count("primary"), 1);

    let rename = fixture.control("rename", serde_json::json!({"name": "Run"}));
    fixture.wait_for_control("rename", rename);
    let moved = fixture.control("move", serde_json::json!({"x": 80, "y": 155}));
    fixture.wait_for_control("move", moved);
    execute(
        &mut agent,
        serde_json::json!({
            "action": "act", "action_id": "semantic-moved",
            "request": {"action": "click", "target": primary}
        }),
    );
    fixture.wait_for_app_actions("primary", 2);

    let destroy = fixture.control("destroy", serde_json::json!({}));
    fixture.wait_for_control("destroy", destroy);
    let destroyed = execute_failure(
        &mut agent,
        serde_json::json!({
            "action": "act", "action_id": "semantic-destroyed",
            "request": {"action": "click", "target": primary}
        }),
    );
    assert!(matches!(
        destroyed["error"].as_str(),
        Some("target_not_found" | "target_stale")
    ));
    assert_eq!(fixture.app_action_count("primary"), 2);

    // Recreate is deliberately not implicit: this separate fixture starts with one primary button.
    let fixture = Fixture::spawn_semantic();
    let mut agent = AgentHID::new();
    reset_failsafe_inside_fixture(&fixture, &mut agent);
    let waited = execute(
        &mut agent,
        serde_json::json!({"action": "wait_for_window", "title": fixture.title}),
    );
    let id = only_fixture_window(&waited, &fixture.title)["id"]
        .as_str()
        .unwrap()
        .to_string();
    focus_fixture(&fixture, &mut agent, &id);
    let target = serde_json::json!({"window_id": id, "role": "button", "name": "Run", "depth": 8});
    let wrong = execute_failure(
        &mut agent,
        serde_json::json!({
            "action": "act", "action_id": "semantic-wrong-verifier",
            "request": {"action": "click", "target": target},
            "verify": {
                "condition": {"element": {"target": target, "exists": false}},
                "timeout_ms": 0
            }
        }),
    );
    assert_eq!(wrong["error"], "verification_failed");
    assert_eq!(wrong["receipt"]["submission"]["status"], "emitted");
    assert_eq!(wrong["receipt"]["verification"]["status"], "failed");
    fixture.wait_for_recorded_event("app_action");
    assert_eq!(fixture.app_action_count("primary"), 1);
}

#[cfg(target_os = "linux")]
#[test]
#[ignore = "requires explicit desktop authorization and a provisioned interactive runner"]
fn test_owned_fixture_semantic_target_is_explicitly_unsupported() {
    let fixture = Fixture::spawn();
    let mut agent = AgentHID::new();
    let waited = execute(
        &mut agent,
        serde_json::json!({"action": "wait_for_window", "title": fixture.title}),
    );
    let id = only_fixture_window(&waited, &fixture.title)["id"]
        .as_str()
        .unwrap()
        .to_string();
    let result = execute_failure(
        &mut agent,
        serde_json::json!({
            "action": "act", "action_id": "semantic-linux-unsupported",
            "request": {"action": "click", "target": {
                "window_id": id, "role": "button", "name": "Run"
            }}
        }),
    );
    assert_eq!(result["error"], "unsupported_platform");
    assert_eq!(result["receipt"]["submission"]["status"], "not_attempted");
    assert_eq!(fixture.app_action_count("primary"), 0);
}

#[test]
#[ignore = "requires explicit desktop authorization and a provisioned interactive runner"]
fn test_owned_fixture_mouse_and_keyboard_actions() {
    let fixture = Fixture::spawn();
    let mut agent = AgentHID::new();
    reset_failsafe_inside_fixture(&fixture, &mut agent);
    let waited = execute(
        &mut agent,
        serde_json::json!({"action": "wait_for_window", "title": fixture.title}),
    );
    let id = only_fixture_window(&waited, &fixture.title)["id"]
        .as_str()
        .unwrap()
        .to_string();
    focus_fixture(&fixture, &mut agent, &id);
    execute(
        &mut agent,
        serde_json::json!({"action": "window_maximize", "id": id}),
    );
    std::thread::sleep(Duration::from_millis(300));
    let waited = execute(
        &mut agent,
        serde_json::json!({"action": "wait_for_window", "id": id}),
    );
    let window = only_fixture_window(&waited, &fixture.title);
    let bounds = window["bounds"].clone();
    let x = bounds["x"].as_i64().unwrap();
    let y = bounds["y"].as_i64().unwrap();
    let width = bounds["width"].as_i64().unwrap();
    let height = bounds["height"].as_i64().unwrap();

    let size = execute(&mut agent, serde_json::json!({"action": "size"}));
    let screen_width = size["width"].as_i64().unwrap();
    let screen_height = size["height"].as_i64().unwrap();
    assert!(screen_width > 0 && screen_height > 0);
    for (px, py) in [
        (screen_width / 2, screen_height / 4),
        (screen_width / 2, screen_height * 3 / 4),
        (screen_width / 4, screen_height / 2),
        (screen_width * 3 / 4, screen_height / 2),
    ] {
        assert!(
            px >= x && py >= y && px < x + width && py < y + height,
            "directional swipe point ({px},{py}) is outside the fixture bounds {bounds}"
        );
    }

    execute(
        &mut agent,
        serde_json::json!({
            "action": "move_to", "x": x + 60, "y": y + 80,
            "duration": 30, "tween": "ease_out"
        }),
    );
    let position = execute(&mut agent, serde_json::json!({"action": "position"}));
    assert!((position["x"].as_i64().unwrap() - (x + 60)).abs() <= 1);
    assert!((position["y"].as_i64().unwrap() - (y + 80)).abs() <= 1);
    execute(
        &mut agent,
        serde_json::json!({
            "action": "move", "x": 10, "y": 5,
            "duration": 20, "tween": "ease_out"
        }),
    );
    let position = execute(&mut agent, serde_json::json!({"action": "position"}));
    assert!((position["x"].as_i64().unwrap() - (x + 70)).abs() <= 1);
    assert!((position["y"].as_i64().unwrap() - (y + 85)).abs() <= 1);

    execute(&mut agent, serde_json::json!({"action": "click"}));
    for button in ["right", "middle"] {
        execute(
            &mut agent,
            serde_json::json!({
                "action": "click", "x": x + 80, "y": y + 90, "button": button
            }),
        );
    }
    execute(
        &mut agent,
        serde_json::json!({"action": "double_click", "x": x + 80, "y": y + 90}),
    );
    execute(
        &mut agent,
        serde_json::json!({
            "action": "long_click", "x": x + 80, "y": y + 90, "duration": 30
        }),
    );
    execute(&mut agent, serde_json::json!({"action": "mouse_down"}));
    execute(&mut agent, serde_json::json!({"action": "mouse_up"}));
    execute(
        &mut agent,
        serde_json::json!({
            "action": "drag", "x": 20, "y": 10,
            "duration": 20, "tween": "ease_out"
        }),
    );
    execute(
        &mut agent,
        serde_json::json!({
            "action": "drag_to", "x": x + 100, "y": y + 110,
            "duration": 20, "tween": "ease_out"
        }),
    );
    execute(
        &mut agent,
        serde_json::json!({
            "action": "swipe", "x1": x + 50, "y1": y + 60,
            "x2": x + 130, "y2": y + 130, "duration": 30
        }),
    );
    for action in ["swipe_up", "swipe_down", "swipe_left", "swipe_right"] {
        execute(&mut agent, serde_json::json!({"action": action}));
    }
    execute(
        &mut agent,
        serde_json::json!({"action": "scroll", "delta": -3}),
    );
    fixture.wait_for_recorded_event("scroll");

    execute(
        &mut agent,
        serde_json::json!({"action": "type", "text": "aB1!", "interval": 1}),
    );
    for key in [
        "enter",
        "backspace",
        "delete",
        "tab",
        "escape",
        "space",
        "up",
        "down",
        "left",
        "right",
        "home",
        "end",
    ] {
        execute(
            &mut agent,
            serde_json::json!({"action": "key_press", "key": key}),
        );
    }
    let key_transition_start = fixture.recorded_events().len();
    execute(
        &mut agent,
        serde_json::json!({"action": "key_down", "key": "a"}),
    );
    execute(
        &mut agent,
        serde_json::json!({"action": "key_up", "key": "a"}),
    );
    execute(
        &mut agent,
        serde_json::json!({
            "action": "key_combo", "modifiers": ["ctrl", "shift"], "key": "a"
        }),
    );
    fixture.wait_for_recorded_event_after("key_release", key_transition_start);
    let events = fixture.recorded_events();
    let key_transitions = events[key_transition_start..]
        .iter()
        .filter(|event| event["key"] == "a")
        .map(|event| event["kind"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert!(
        key_transitions.starts_with(&["key", "key_release"]),
        "key_down/key_up did not produce independent press/release events: {key_transitions:?}"
    );
    fixture.wait_for_recorded_event("key");
    let events = fixture.recorded_events();
    for button in [1, 2, 3] {
        assert!(
            events
                .iter()
                .any(|event| event["kind"] == "button" && event["button"] == button),
            "fixture did not record mouse button {button}: {events:?}"
        );
    }
    for character in ["a", "B", "1", "!"] {
        assert!(
            events
                .iter()
                .any(|event| event["kind"] == "key" && event["char"] == character),
            "fixture did not record typed character {character:?}"
        );
    }
}

#[test]
#[ignore = "requires explicit desktop authorization and a provisioned interactive runner"]
fn test_owned_fixture_act_cancellation_releases_the_mouse() {
    let fixture = Fixture::spawn();
    let mut agent = AgentHID::new();
    reset_failsafe_inside_fixture(&fixture, &mut agent);
    let waited = execute(
        &mut agent,
        serde_json::json!({"action": "wait_for_window", "title": fixture.title}),
    );
    let window = only_fixture_window(&waited, &fixture.title);
    let id = window["id"].as_str().unwrap();
    focus_fixture(&fixture, &mut agent, id);
    let bounds = window["bounds"].clone();
    let x = bounds["x"].as_i64().unwrap() + 80;
    let y = bounds["y"].as_i64().unwrap() + 90;
    let press_start = fixture.recorded_events().len();
    drop(agent);
    let (result_tx, result_rx) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        let mut agent = AgentHID::new();
        let result = agent.execute_json(
            &serde_json::json!({
                "action": "act",
                "action_id": "fixture-cancel-long-click",
                "request": {
                    "action": "long_click", "x": x, "y": y, "duration": 10000
                }
            })
            .to_string(),
        );
        result_tx.send(result).unwrap();
    });

    let deadline = Instant::now() + Duration::from_secs(7);
    let mut completed = None;
    let pressed = loop {
        if fixture
            .recorded_events()
            .iter()
            .skip(press_start)
            .any(|event| event["kind"] == "button")
        {
            break true;
        }
        if let Ok(result) = result_rx.try_recv() {
            completed = Some(result);
            break false;
        }
        if Instant::now() >= deadline {
            break false;
        }
        std::thread::sleep(Duration::from_millis(25));
    };
    let mut canceller = AgentHID::new();
    let cancelled = execute(
        &mut canceller,
        serde_json::json!({
            "action": "cancel", "action_id": "fixture-cancel-long-click"
        }),
    );
    let result = match completed {
        Some(result) => result,
        None => result_rx
            .recv_timeout(Duration::from_secs(3))
            .expect("act did not finish after cancellation"),
    };
    worker.join().expect("act worker panicked");
    assert!(
        pressed,
        "act did not reach the fixture: {result:?}; events={:?}",
        fixture.recorded_events()
    );
    assert_eq!(cancelled["cancel"]["status"], "signalled");
    assert_eq!(result.error, Some(usehid::agent::AgentErrorCode::Cancelled));
    let result = serde_json::to_value(result).unwrap();
    assert_eq!(result["receipt"]["cleanup"]["status"], "passed");
    assert_ne!(result["receipt"]["submission"]["status"], "not_attempted");
    fixture.wait_for_recorded_event_after("button_release", press_start);
}

#[test]
#[ignore = "requires explicit desktop authorization and a provisioned interactive runner"]
fn test_owned_fixture_accessibility_and_image_actions() {
    let fixture = Fixture::spawn();
    let mut agent = AgentHID::new();
    reset_failsafe_inside_fixture(&fixture, &mut agent);
    let waited = execute(
        &mut agent,
        serde_json::json!({"action": "wait_for_window", "title": fixture.title}),
    );
    let window = only_fixture_window(&waited, &fixture.title);
    let id = window["id"].as_str().unwrap().to_string();
    focus_fixture(&fixture, &mut agent, &id);

    let tree = execute(
        &mut agent,
        serde_json::json!({"action": "get_ui_tree", "depth": 4}),
    );
    assert!(tree["tree"].is_object());
    let app_tree = execute(
        &mut agent,
        serde_json::json!({"action": "get_ui_tree", "depth": 2, "app": "Python"}),
    );
    assert!(app_tree["tree"].is_object());
    let elements = execute(
        &mut agent,
        serde_json::json!({
            "action": "wait_for_element", "title": fixture.title, "timeout_ms": 3000
        }),
    );
    assert!(!elements["elements"].as_array().unwrap().is_empty());
    let elements = execute(
        &mut agent,
        serde_json::json!({"action": "find_ui_element", "title": fixture.title}),
    );
    assert!(!elements["elements"].as_array().unwrap().is_empty());
    let elements = execute(
        &mut agent,
        serde_json::json!({
            "action": "wait_for_element", "title": fixture.title,
            "timeout_ms": 0, "diagnostics": true
        }),
    );
    assert!(!elements["elements"].as_array().unwrap().is_empty());
    assert_eq!(elements["diagnostics"]["attempts"], 1);
    let missing = execute_failure(
        &mut agent,
        serde_json::json!({
            "action": "wait_for_element", "role": "AXButton",
            "title": format!("{}-missing", fixture.title), "timeout_ms": 0
        }),
    );
    assert_eq!(missing["error"], "timeout");

    let displays = execute(&mut agent, serde_json::json!({"action": "display_list"}));
    let display_id = displays["displays"][0]["id"].as_str().unwrap().to_string();
    for request in [
        serde_json::json!({"action": "screenshot"}),
        serde_json::json!({"action": "screenshot", "display": display_id}),
    ] {
        let capture = execute(&mut agent, request);
        assert!(!capture["data"].as_str().unwrap().is_empty());
        assert!(capture["capture"]["pixel_width"].as_u64().unwrap() > 0);
        assert!(capture["capture"]["pixel_height"].as_u64().unwrap() > 0);
    }

    let bounds = window["bounds"].clone();
    let x = bounds["x"].as_i64().unwrap();
    let y = bounds["y"].as_i64().unwrap();
    let template = execute(
        &mut agent,
        serde_json::json!({
            "action": "screenshot_region", "x": x + 24, "y": y + 24,
            "width": 48, "height": 48
        }),
    );
    let mask_width = template["capture"]["pixel_width"].as_u64().unwrap() as usize;
    let mask_height = template["capture"]["pixel_height"].as_u64().unwrap() as usize;
    let mut mask_pixels = vec![255_u8; mask_width * mask_height];
    for row in mask_pixels.chunks_exact_mut(mask_width) {
        row[..mask_width / 12].fill(0);
    }
    let mask = grayscale_png_base64(mask_width as u32, mask_height as u32, &mask_pixels);
    let region = serde_json::json!({
        "x": x + 12, "y": y + 12,
        "width": 72, "height": 72
    });
    let found = execute(
        &mut agent,
        serde_json::json!({
            "action": "find_image", "template": template["data"], "mask": mask,
            "region": region, "scales": [0.75, 1.0, 1.25], "threshold": 0.95,
            "max_matches": 3, "nms_threshold": 0.3, "diagnostics": true
        }),
    );
    assert_eq!(
        found["found"], true,
        "masked multi-scale match failed: {found}"
    );
    assert!(!found["matches"].as_array().unwrap().is_empty());
    assert_eq!(found["matches"][0]["x"], found["x"]);
    assert_eq!(found["matches"][0]["y"], found["y"]);
    assert!(found["diagnostics"]["scales_attempted"].as_u64().unwrap() >= 3);

    let display_id = window["display_id"].as_str().unwrap().to_string();
    // Keep functional display-scoped coverage separate from the unbounded
    // large-template Retina performance profile.
    let display_probe = execute(
        &mut agent,
        serde_json::json!({
            "action": "screenshot_region", "x": x + 24, "y": y + 24,
            "width": 2, "height": 2
        }),
    );
    let found = execute(
        &mut agent,
        serde_json::json!({
            "action": "find_image", "template": display_probe["data"],
            "display": display_id, "threshold": 0.99
        }),
    );
    assert_eq!(found["found"], true);

    let noise: Vec<u8> = (0..16)
        .flat_map(|py| (0..16).map(move |px| ((px * 37 + py * 61 + px * py) % 256) as u8))
        .collect();
    let noise = grayscale_png_base64(16, 16, &noise);
    let missing = execute(
        &mut agent,
        serde_json::json!({
            "action": "find_image", "template": noise, "region": region, "threshold": 1.0
        }),
    );
    assert_eq!(missing["found"], false);
    let missing = execute_failure(
        &mut agent,
        serde_json::json!({
            "action": "wait_for_image", "template": noise, "region": region,
            "threshold": 1.0, "timeout_ms": 0, "diagnostics": true
        }),
    );
    assert_eq!(missing["error"], "timeout");
    assert_eq!(missing["found"], false);
    assert!(missing["x"].is_null());
    assert_eq!(missing["diagnostics"]["attempts"], 1);
    let missing = execute_failure(
        &mut agent,
        serde_json::json!({
            "action": "wait_for_window", "title": format!("{}-missing", fixture.title),
            "timeout_ms": 0
        }),
    );
    assert_eq!(missing["error"], "timeout");
}

#[test]
#[ignore = "requires explicit desktop authorization and a provisioned interactive runner"]
fn test_owned_fixture_state_action_receipts_and_stale_rejection() {
    let fixture = Fixture::spawn();
    let mut agent = AgentHID::new();
    reset_failsafe_inside_fixture(&fixture, &mut agent);
    let waited = execute(
        &mut agent,
        serde_json::json!({"action": "wait_for_window", "title": fixture.title}),
    );
    let window = only_fixture_window(&waited, &fixture.title);
    let id = window["id"].as_str().unwrap().to_string();
    let bounds = window["bounds"].clone();
    let target_x = bounds["x"].as_i64().unwrap() + 30;
    let target_y = bounds["y"].as_i64().unwrap() + 20;

    let capabilities = execute(&mut agent, serde_json::json!({"action": "capabilities"}));
    assert_eq!(capabilities["capabilities"]["agent_contract_version"], 1);
    assert!(capabilities["capabilities"]["features"]["window_write"].is_object());
    let preflight = execute(
        &mut agent,
        serde_json::json!({
            "action": "preflight",
            "request": {"action": "window_move", "id": id, "x": target_x, "y": target_y}
        }),
    );
    assert_eq!(preflight["preflight"]["ready"], true);
    let observed = execute(
        &mut agent,
        serde_json::json!({
            "action": "observe",
            "scope": {"displays": true, "windows": false, "cursor": false}
        }),
    );
    let state_version = observed["snapshot"]["state_version"].as_u64().unwrap();

    // Tk can settle its initial geometry after the first window query. Sample
    // the actual precondition immediately before the conditional mutation.
    let waited = execute(
        &mut agent,
        serde_json::json!({"action": "wait_for_window", "id": id}),
    );
    let window = only_fixture_window(&waited, &fixture.title);
    let bounds = window["bounds"].clone();
    let expected_bounds = serde_json::json!({
        "x": target_x,
        "y": target_y,
        "width": bounds["width"],
        "height": bounds["height"]
    });

    let configure_before = fixture.recorded_events().len();
    let acted = execute(
        &mut agent,
        serde_json::json!({
            "action": "act",
            "action_id": "fixture-state-action-move",
            "request": {"action": "window_move", "id": id, "x": target_x, "y": target_y},
            "preconditions": {
                "state_version": state_version,
                "window": {
                    "id": id,
                    "title": window["title"],
                    "app": window["app"],
                    "bounds": bounds
                }
            },
            "verify": {"window": {"id": id, "exists": true, "bounds": expected_bounds}}
        }),
    );
    assert_eq!(acted["receipt"]["validated"], true);
    assert_eq!(acted["receipt"]["submission"]["status"], "submitted");
    assert_eq!(acted["receipt"]["verification"]["status"], "passed");
    assert_eq!(acted["receipt"]["cleanup"]["status"], "not_needed");
    assert!(acted["receipt"]["state_version"].as_u64().unwrap() > state_version);

    let waited = execute(
        &mut agent,
        serde_json::json!({"action": "wait_for_window", "id": id, "timeout_ms": 5000}),
    );
    let moved = only_fixture_window(&waited, &fixture.title);
    assert_eq!(moved["bounds"]["x"].as_i64().unwrap(), target_x);
    assert_eq!(moved["bounds"]["y"].as_i64().unwrap(), target_y);
    let deadline = Instant::now() + Duration::from_secs(3);
    while fixture.recorded_events().len() == configure_before {
        assert!(
            Instant::now() < deadline,
            "fixture did not record the act window move"
        );
        std::thread::sleep(Duration::from_millis(25));
    }

    let events_before_stale = fixture.recorded_events().len();
    let stale = execute_failure(
        &mut agent,
        serde_json::json!({
            "action": "act",
            "action_id": "fixture-state-action-stale-revision",
            "request": {"action": "window_move", "id": id, "x": target_x + 30, "y": target_y},
            "preconditions": {"state_version": state_version}
        }),
    );
    assert_eq!(stale["error"], "target_stale");
    assert_eq!(stale["receipt"]["submission"]["status"], "not_attempted");
    assert_eq!(stale["receipt"]["cleanup"]["status"], "not_needed");

    let current_version = acted["receipt"]["state_version"].as_u64().unwrap();
    let stale = execute_failure(
        &mut agent,
        serde_json::json!({
            "action": "act",
            "action_id": "fixture-state-action-stale-title",
            "request": {"action": "window_move", "id": id, "x": target_x + 30, "y": target_y},
            "preconditions": {
                "state_version": current_version,
                "window": {"id": id, "title": "stale fixture title"}
            }
        }),
    );
    assert_eq!(stale["error"], "target_stale");
    std::thread::sleep(Duration::from_millis(100));
    assert_eq!(fixture.recorded_events().len(), events_before_stale);
}

#[test]
#[ignore = "requires explicit desktop authorization and a provisioned interactive runner"]
fn test_owned_fixture_window_failsafe_and_close_actions() {
    let fixture = Fixture::spawn();
    let mut agent = AgentHID::new();
    reset_failsafe_inside_fixture(&fixture, &mut agent);
    execute(
        &mut agent,
        serde_json::json!({"action": "failsafe_disable"}),
    );
    let status = execute(&mut agent, serde_json::json!({"action": "failsafe_status"}));
    assert_eq!(status["enabled"], false);
    execute(&mut agent, serde_json::json!({"action": "failsafe_enable"}));
    execute(&mut agent, serde_json::json!({"action": "failsafe_reset"}));
    let status = execute(&mut agent, serde_json::json!({"action": "failsafe_status"}));
    assert_eq!(status["enabled"], true);
    assert_eq!(status["triggered"], false);

    let listed = execute(&mut agent, serde_json::json!({"action": "window_list"}));
    let window = listed["windows"]
        .as_array()
        .unwrap()
        .iter()
        .find(|window| window["title"].as_str() == Some(fixture.title.as_str()))
        .expect("window_list did not include the test-owned fixture")
        .clone();
    let id = window["id"].as_str().unwrap().to_string();
    focus_fixture(&fixture, &mut agent, &id);
    let virtual_bounds = usehid::LogicalRect::containing(&usehid::displays().unwrap())
        .expect("failsafe acceptance requires at least one active display");
    let blocked = execute_failure(
        &mut agent,
        serde_json::json!({"action": "move_to", "x": virtual_bounds.x, "y": virtual_bounds.y}),
    );
    assert_eq!(blocked["error"], "failsafe_triggered");
    let corner = execute(&mut agent, serde_json::json!({"action": "position"}));
    assert!(
        (corner["x"].as_i64().unwrap() - i64::from(virtual_bounds.x)).abs() <= 5
            && (corner["y"].as_i64().unwrap() - i64::from(virtual_bounds.y)).abs() <= 5,
        "cursor did not reach the virtual desktop failsafe corner {virtual_bounds:?}: {corner}"
    );
    let detected = usehid::check_failsafe_default();
    assert!(
        detected.is_err(),
        "direct failsafe check did not detect the corner; displays={:?}",
        usehid::displays()
    );
    execute(&mut agent, serde_json::json!({"action": "failsafe_reset"}));
    let blocked = execute_failure(
        &mut agent,
        serde_json::json!({"action": "move_to", "x": 200, "y": 200}),
    );
    assert_eq!(blocked["error"], "failsafe_triggered");
    let status = execute(&mut agent, serde_json::json!({"action": "failsafe_status"}));
    assert_eq!(status["triggered"], true);
    reset_failsafe_inside_fixture(&fixture, &mut agent);
    execute(
        &mut agent,
        serde_json::json!({"action": "move_to", "x": 200, "y": 200}),
    );

    execute(
        &mut agent,
        serde_json::json!({"action": "window_close", "id": id}),
    );
    fixture.wait_for_recorded_event("close");
}

#[test]
#[ignore = "requires explicit desktop authorization and a provisioned interactive runner"]
fn test_owned_fixture_window_minimize_action() {
    let fixture = Fixture::spawn();
    let mut agent = AgentHID::new();
    reset_failsafe_inside_fixture(&fixture, &mut agent);
    let waited = execute(
        &mut agent,
        serde_json::json!({"action": "wait_for_window", "title": fixture.title}),
    );
    let id = only_fixture_window(&waited, &fixture.title)["id"]
        .as_str()
        .unwrap()
        .to_string();
    execute(
        &mut agent,
        serde_json::json!({"action": "window_minimize", "id": id}),
    );
}

#[test]
#[ignore = "requires explicit desktop authorization and a provisioned interactive runner"]
fn test_owned_fixture_gamepad_actions() {
    let fixture = Fixture::spawn();
    let mut agent = AgentHID::new();
    reset_failsafe_inside_fixture(&fixture, &mut agent);
    let capabilities = execute(&mut agent, serde_json::json!({"action": "capabilities"}));
    let gamepad = &capabilities["capabilities"]["features"]["gamepad"];
    if gamepad["status"] != "available" {
        eprintln!("gamepad input remains unverified; capability={gamepad}");
        return;
    }
    execute(
        &mut agent,
        serde_json::json!({"action": "gamepad_press", "button": "a"}),
    );
    execute(
        &mut agent,
        serde_json::json!({"action": "gamepad_release", "button": "a"}),
    );
    for (action, x, y) in [
        ("gamepad_left_stick", 200, 100),
        ("gamepad_left_stick", 128, 128),
        ("gamepad_right_stick", 200, 100),
        ("gamepad_right_stick", 128, 128),
    ] {
        execute(
            &mut agent,
            serde_json::json!({"action": action, "x": x, "y": y}),
        );
    }
    for (left, right) in [(200, 100), (0, 0)] {
        execute(
            &mut agent,
            serde_json::json!({"action": "gamepad_triggers", "left": left, "right": right}),
        );
    }
}

#[test]
#[ignore = "requires explicit authorization and a display above or left of the primary display"]
fn negative_origin_display_profile() {
    let fixture = Fixture::spawn();
    let mut agent = AgentHID::new();
    reset_failsafe_inside_fixture(&fixture, &mut agent);
    let displays = execute(&mut agent, serde_json::json!({"action": "display_list"}));
    let display = displays["displays"]
        .as_array()
        .unwrap()
        .iter()
        .find(|display| {
            display["bounds"]["x"].as_i64().unwrap() < 0
                || display["bounds"]["y"].as_i64().unwrap() < 0
        })
        .expect("required negative-origin display topology is unavailable; profile is unverified")
        .clone();
    let id = display["id"].as_str().unwrap();
    let bounds = display["bounds"].clone();
    let x = bounds["x"].as_i64().unwrap();
    let y = bounds["y"].as_i64().unwrap();

    let capture = execute(
        &mut agent,
        serde_json::json!({"action": "screenshot", "display": id}),
    );
    assert_eq!(capture["capture"]["display_id"], display["id"]);
    assert_eq!(capture["capture"]["bounds"], bounds);

    execute(
        &mut agent,
        serde_json::json!({"action": "move_to", "x": x + 20, "y": y + 20}),
    );
    let position = execute(&mut agent, serde_json::json!({"action": "position"}));
    assert!((position["x"].as_i64().unwrap() - (x + 20)).abs() <= 1);
    assert!((position["y"].as_i64().unwrap() - (y + 20)).abs() <= 1);

    let title = fixture.title.clone();
    let waited = execute(
        &mut agent,
        serde_json::json!({"action": "wait_for_window", "title": title, "timeout_ms": 5000}),
    );
    let window = only_fixture_window(&waited, &fixture.title);
    let window_id = window["id"].as_str().unwrap();
    execute(
        &mut agent,
        serde_json::json!({
            "action": "window_move",
            "id": window_id,
            "x": x + 100,
            "y": y + 100
        }),
    );
    let deadline = Instant::now() + Duration::from_secs(5);
    let window = loop {
        let waited = execute(
            &mut agent,
            serde_json::json!({"action": "wait_for_window", "id": window_id, "timeout_ms": 5000}),
        );
        let window = only_fixture_window(&waited, &fixture.title);
        if window["display_id"] == display["id"] {
            break window;
        }
        assert!(
            Instant::now() < deadline,
            "window did not move to the negative-origin display: {window}"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(window["display_id"], display["id"]);
}
