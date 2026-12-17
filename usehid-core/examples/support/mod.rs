//! Shared observation and guarded window operations for practical examples.

// Each example binary uses a different subset of this shared module.
#![allow(dead_code)]

use std::error::Error;
use usehid::{AgentHID, DisplayInfo, LogicalRect, WindowInfo};

pub type AnyResult<T> = Result<T, Box<dyn Error>>;

#[derive(Debug)]
pub struct DesktopSnapshot {
    pub displays: Vec<DisplayInfo>,
    pub windows: Vec<WindowInfo>,
}

#[derive(Debug)]
pub struct WindowsSnapshot {
    pub state_version: u64,
    pub windows: Vec<WindowInfo>,
}

pub fn execute(agent: &mut AgentHID, request: serde_json::Value) -> AnyResult<serde_json::Value> {
    let result = agent.execute_json(&request.to_string());
    let value = serde_json::to_value(result)?;
    if value["success"] == true {
        Ok(value)
    } else {
        Err(format!("Agent request failed: {value}").into())
    }
}

fn check_component_errors(snapshot: &serde_json::Value) -> AnyResult<()> {
    let errors = snapshot["errors"]
        .as_array()
        .ok_or("observation has no component error list")?;
    if errors.is_empty() {
        Ok(())
    } else {
        Err(format!("observation components failed: {errors:?}").into())
    }
}

pub fn observe_desktop(agent: &mut AgentHID) -> AnyResult<DesktopSnapshot> {
    let result = execute(
        agent,
        serde_json::json!({
            "action": "observe",
            "scope": {"displays": true, "windows": true, "cursor": false}
        }),
    )?;
    let snapshot = &result["snapshot"];
    check_component_errors(snapshot)?;
    Ok(DesktopSnapshot {
        displays: serde_json::from_value(snapshot["displays"].clone())?,
        windows: serde_json::from_value(snapshot["windows"].clone())?,
    })
}

pub fn observe_windows(agent: &mut AgentHID) -> AnyResult<WindowsSnapshot> {
    let result = execute(
        agent,
        serde_json::json!({
            "action": "observe",
            "scope": {"displays": false, "windows": true, "cursor": false}
        }),
    )?;
    let snapshot = &result["snapshot"];
    check_component_errors(snapshot)?;
    Ok(WindowsSnapshot {
        state_version: snapshot["state_version"]
            .as_u64()
            .ok_or("observation has no state version")?,
        windows: serde_json::from_value(snapshot["windows"].clone())?,
    })
}

pub fn has_positive_intersection(a: LogicalRect, b: LogicalRect) -> bool {
    let left = i64::from(a.x).max(i64::from(b.x));
    let top = i64::from(a.y).max(i64::from(b.y));
    let right = (i64::from(a.x) + i64::from(a.width)).min(i64::from(b.x) + i64::from(b.width));
    let bottom = (i64::from(a.y) + i64::from(a.height)).min(i64::from(b.y) + i64::from(b.height));
    right > left && bottom > top
}

pub fn window_by_id<'a>(windows: &'a [WindowInfo], id: &str) -> AnyResult<&'a WindowInfo> {
    let mut matches = windows.iter().filter(|window| window.id == id);
    let window = matches
        .next()
        .ok_or_else(|| format!("window id {id:?} was not found"))?;
    if matches.next().is_some() {
        return Err(format!("window id {id:?} is ambiguous").into());
    }
    Ok(window)
}

pub fn bounds_operations(window: &WindowInfo, target: LogicalRect) -> Vec<serde_json::Value> {
    let mut operations = Vec::new();
    if window.bounds.x != target.x || window.bounds.y != target.y {
        operations.push(serde_json::json!({
            "action": "window_move", "id": window.id, "x": target.x, "y": target.y
        }));
    }
    if window.bounds.width != target.width || window.bounds.height != target.height {
        operations.push(serde_json::json!({
            "action": "window_resize", "id": window.id,
            "width": target.width, "height": target.height
        }));
    }
    operations
}

pub fn preflight(agent: &mut AgentHID, request: serde_json::Value) -> AnyResult<()> {
    let result = execute(
        agent,
        serde_json::json!({"action": "preflight", "request": request}),
    )?;
    if result["preflight"]["ready"] == true {
        Ok(())
    } else {
        Err(format!("runtime preflight is not ready: {result}").into())
    }
}

/// Apply a target rectangle with fresh per-operation preconditions. The final
/// operation verifies the complete rectangle; no rollback is implied on error.
pub fn apply_bounds(
    agent: &mut AgentHID,
    id: &str,
    target: LogicalRect,
    action_prefix: &str,
) -> AnyResult<Vec<serde_json::Value>> {
    let mut receipts = Vec::new();
    for operation in ["move", "resize"] {
        let snapshot = observe_windows(agent)?;
        let current = window_by_id(&snapshot.windows, id)?;
        let needed = match operation {
            "move" => current.bounds.x != target.x || current.bounds.y != target.y,
            "resize" => {
                current.bounds.width != target.width || current.bounds.height != target.height
            }
            _ => unreachable!(),
        };
        if !needed {
            continue;
        }
        let expected = match operation {
            "move" => LogicalRect {
                x: target.x,
                y: target.y,
                ..current.bounds
            },
            "resize" => LogicalRect {
                width: target.width,
                height: target.height,
                ..current.bounds
            },
            _ => unreachable!(),
        };
        // Resize follows move, so its expected origin is the target origin.
        let expected = if operation == "resize" {
            LogicalRect {
                x: target.x,
                y: target.y,
                ..expected
            }
        } else {
            expected
        };
        let request = match operation {
            "move" => serde_json::json!({
                "action": "window_move", "id": id, "x": target.x, "y": target.y
            }),
            "resize" => serde_json::json!({
                "action": "window_resize", "id": id,
                "width": target.width, "height": target.height
            }),
            _ => unreachable!(),
        };
        preflight(agent, request.clone())?;
        let action_id = format!("{action_prefix}-{}-{operation}", std::process::id());
        let acted = execute(
            agent,
            serde_json::json!({
                "action": "act",
                "action_id": action_id,
                "request": request,
                "preconditions": {
                    "state_version": snapshot.state_version,
                    "window": {
                        "id": current.id,
                        "title": current.title,
                        "app": current.app,
                        "bounds": current.bounds
                    }
                },
                "verify": {
                    "window": {"id": id, "exists": true, "bounds": expected},
                    "timeout_ms": 2000
                }
            }),
        )?;
        if acted["receipt"]["submission"]["status"] != "submitted"
            || acted["receipt"]["verification"]["status"] != "passed"
        {
            return Err(format!("window operation did not complete reliably: {acted}").into());
        }
        receipts.push(acted["receipt"].clone());
    }

    let final_snapshot = observe_windows(agent)?;
    let actual = window_by_id(&final_snapshot.windows, id)?;
    if actual.bounds != target {
        return Err(format!(
            "window {id:?} did not reach target bounds: actual={:?} target={target:?}",
            actual.bounds
        )
        .into());
    }
    Ok(receipts)
}

pub fn print_window(window: &WindowInfo) {
    println!(
        "id={} app={:?} title={:?} bounds=({}, {}) {}x{}",
        window.id,
        window.app,
        window.title,
        window.bounds.x,
        window.bounds.y,
        window.bounds.width,
        window.bounds.height
    );
}

#[cfg(all(test, feature = "desktop-acceptance"))]
pub mod fixture {
    use super::AnyResult;
    use std::path::{Path, PathBuf};
    use std::process::{Child, Command};
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    pub struct Fixture {
        child: Child,
        directory: PathBuf,
        pub title: String,
    }

    impl Fixture {
        pub fn spawn(label: &str) -> AnyResult<Self> {
            assert_eq!(
                std::env::var("USEHID_DESKTOP_ACCEPTANCE").ok().as_deref(),
                Some("I_AUTHORIZE_TEST_OWNED_DESKTOP_CHANGES"),
                "example acceptance requires the exact desktop authorization token"
            );
            let unique = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
            let title = format!("useHID-example-{label}-{}-{unique}", std::process::id());
            let directory = std::env::temp_dir().join(format!("usehid-example-{unique}"));
            std::fs::create_dir(&directory)?;
            let ready = directory.join("ready.json");
            let events = directory.join("events.jsonl");
            let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../fixtures/desktop/acceptance_fixture.py");
            let python =
                std::env::var("USEHID_DESKTOP_FIXTURE_PYTHON").unwrap_or_else(|_| "python3".into());
            let child = match Command::new(python)
                .arg(fixture)
                .arg("--title")
                .arg(&title)
                .arg("--ready")
                .arg(&ready)
                .arg("--events")
                .arg(&events)
                .spawn()
            {
                Ok(child) => child,
                Err(error) => {
                    let _ = std::fs::remove_dir_all(&directory);
                    return Err(error.into());
                }
            };
            let mut guard = Self {
                child,
                directory,
                title,
            };
            guard.wait_until_ready(&ready)?;
            Ok(guard)
        }

        pub fn directory(&self) -> &Path {
            &self.directory
        }

        fn wait_until_ready(&mut self, ready: &Path) -> AnyResult<()> {
            let deadline = Instant::now() + Duration::from_secs(15);
            loop {
                if let Ok(contents) = std::fs::read_to_string(ready) {
                    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&contents) {
                        if value["title"].as_str() == Some(self.title.as_str())
                            && value["native_id"].as_str().is_some()
                        {
                            return Ok(());
                        }
                    }
                }
                if let Some(status) = self.child.try_wait()? {
                    return Err(format!("fixture exited before becoming ready: {status}").into());
                }
                if Instant::now() >= deadline {
                    return Err("fixture startup timed out".into());
                }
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
}
