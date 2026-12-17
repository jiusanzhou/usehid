//! Save and restore useful multi-window work layouts.
//!
//! Native IDs select windows only while saving. Durable entries are resolved by
//! exact app + title, and every restore mutation has fresh preconditions.

mod support;

use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};
use support::{
    apply_bounds, bounds_operations, has_positive_intersection, observe_desktop, observe_windows,
    preflight, print_window, AnyResult,
};
use usehid::{AgentHID, DisplayInfo, LogicalRect, WindowInfo};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Layout {
    schema_version: u32,
    windows: Vec<LayoutEntry>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct LayoutEntry {
    app: String,
    title: String,
    bounds: LogicalRect,
}

#[derive(Debug)]
struct RestoreTarget {
    current: WindowInfo,
    desired: LogicalRect,
}

fn validate_layout(layout: &Layout) -> AnyResult<()> {
    if layout.schema_version != 1 {
        return Err(format!("unsupported layout schema {}", layout.schema_version).into());
    }
    if layout.windows.is_empty() {
        return Err("a layout must contain at least one window".into());
    }
    let mut identities = HashSet::new();
    for entry in &layout.windows {
        if entry.bounds.width == 0 || entry.bounds.height == 0 {
            return Err("layout window dimensions must be greater than zero".into());
        }
        if !identities.insert((&entry.app, &entry.title)) {
            return Err(format!(
                "duplicate layout identity: app={:?} title={:?}",
                entry.app, entry.title
            )
            .into());
        }
    }
    Ok(())
}

fn read_layout(path: &Path) -> AnyResult<Layout> {
    let layout: Layout = serde_json::from_slice(&std::fs::read(path)?)?;
    validate_layout(&layout)?;
    Ok(layout)
}

fn save_layout(agent: &mut AgentHID, ids: &[String], output: &Path) -> AnyResult<Layout> {
    if ids.is_empty() {
        return Err("save requires at least one --id".into());
    }
    let mut unique_ids = HashSet::new();
    if let Some(duplicate) = ids.iter().find(|id| !unique_ids.insert(*id)) {
        return Err(format!("duplicate selected window id {duplicate:?}").into());
    }

    let snapshot = observe_windows(agent)?;
    let mut entries = Vec::new();
    for id in ids {
        let window = support::window_by_id(&snapshot.windows, id)?;
        let identity_matches = snapshot
            .windows
            .iter()
            .filter(|candidate| candidate.app == window.app && candidate.title == window.title)
            .count();
        if identity_matches != 1 {
            return Err(format!(
                "cannot save ambiguous identity app={:?} title={:?}; matches={identity_matches}",
                window.app, window.title
            )
            .into());
        }
        entries.push(LayoutEntry {
            app: window.app.clone(),
            title: window.title.clone(),
            bounds: window.bounds,
        });
    }
    let layout = Layout {
        schema_version: 1,
        windows: entries,
    };
    validate_layout(&layout)?;

    // Serialize before creating the destination, and never overwrite an
    // existing layout that may represent hours of window arrangement.
    let mut encoded = serde_json::to_vec_pretty(&layout)?;
    encoded.push(b'\n');
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)?;
    file.write_all(&encoded)?;
    Ok(layout)
}

fn resolve_targets(
    layout: &Layout,
    windows: &[WindowInfo],
    displays: &[DisplayInfo],
) -> AnyResult<Vec<RestoreTarget>> {
    let mut targets = Vec::new();
    for entry in &layout.windows {
        let mut matches = windows
            .iter()
            .filter(|window| window.app == entry.app && window.title == entry.title);
        let window = matches.next().ok_or_else(|| {
            format!(
                "layout window is missing: app={:?} title={:?}",
                entry.app, entry.title
            )
        })?;
        if matches.next().is_some() {
            return Err(format!(
                "layout identity is ambiguous: app={:?} title={:?}",
                entry.app, entry.title
            )
            .into());
        }
        if !displays
            .iter()
            .any(|display| has_positive_intersection(entry.bounds, display.bounds))
        {
            return Err(format!(
                "saved bounds for {:?} are outside every current display; use rescue_windows first",
                entry.title
            )
            .into());
        }
        targets.push(RestoreTarget {
            current: window.clone(),
            desired: entry.bounds,
        });
    }
    Ok(targets)
}

fn restore_layout(agent: &mut AgentHID, layout: &Layout, execute_changes: bool) -> AnyResult<()> {
    let snapshot = observe_desktop(agent)?;
    let targets = resolve_targets(layout, &snapshot.windows, &snapshot.displays)?;

    // Resolve and preflight every operation before the first mutation.
    for target in &targets {
        for operation in bounds_operations(&target.current, target.desired) {
            preflight(agent, operation)?;
        }
    }
    for target in &targets {
        println!(
            "plan app={:?} title={:?}: {:?} -> {:?}",
            target.current.app, target.current.title, target.current.bounds, target.desired
        );
    }
    if !execute_changes {
        println!("Dry run only; add --execute to apply this layout.");
        return Ok(());
    }

    let total = targets.len();
    for (index, target) in targets.iter().enumerate() {
        let action_prefix = format!("workspace-layout-{}", index + 1);
        if let Err(error) = apply_bounds(agent, &target.current.id, target.desired, &action_prefix)
        {
            return Err(format!(
                "restore stopped after {index}/{total} windows; earlier changes are not rolled back: {error}"
            )
            .into());
        }
        println!(
            "restored {}/{}: {:?}",
            index + 1,
            total,
            target.current.title
        );
    }
    Ok(())
}

fn main() -> AnyResult<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let Some(command) = args.first().map(String::as_str) else {
        return Err(usage().into());
    };
    let mut agent = AgentHID::new();
    match command {
        "list" if args.len() == 1 => {
            for window in observe_windows(&mut agent)?.windows {
                print_window(&window);
            }
        }
        "save" => {
            let (output, ids) = parse_save(&args[1..])?;
            let layout = save_layout(&mut agent, &ids, &output)?;
            println!(
                "saved {} windows to {}",
                layout.windows.len(),
                output.display()
            );
        }
        "restore" => {
            let (input, execute_changes) = parse_restore(&args[1..])?;
            let layout = read_layout(&input)?;
            restore_layout(&mut agent, &layout, execute_changes)?;
        }
        _ => return Err(usage().into()),
    }
    Ok(())
}

fn parse_save(args: &[String]) -> AnyResult<(PathBuf, Vec<String>)> {
    let mut output = None;
    let mut ids = Vec::new();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--output" => {
                index += 1;
                output = Some(PathBuf::from(
                    args.get(index).ok_or("missing --output path")?,
                ));
            }
            "--id" => {
                index += 1;
                ids.push(args.get(index).ok_or("missing --id value")?.clone());
            }
            _ => return Err(format!("unknown save argument: {}", args[index]).into()),
        }
        index += 1;
    }
    Ok((output.ok_or("save requires --output")?, ids))
}

fn parse_restore(args: &[String]) -> AnyResult<(PathBuf, bool)> {
    let mut input = None;
    let mut execute_changes = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--input" => {
                index += 1;
                input = Some(PathBuf::from(
                    args.get(index).ok_or("missing --input path")?,
                ));
            }
            "--execute" => execute_changes = true,
            _ => return Err(format!("unknown restore argument: {}", args[index]).into()),
        }
        index += 1;
    }
    Ok((input.ok_or("restore requires --input")?, execute_changes))
}

fn usage() -> &'static str {
    "usage: workspace_layout list | save --output FILE --id ID [--id ID ...] | restore --input FILE [--execute]"
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(app: &str, title: &str) -> LayoutEntry {
        LayoutEntry {
            app: app.into(),
            title: title.into(),
            bounds: LogicalRect {
                x: -100,
                y: 40,
                width: 800,
                height: 600,
            },
        }
    }

    #[test]
    fn layout_round_trip_contains_no_native_or_display_ids() {
        let layout = Layout {
            schema_version: 1,
            windows: vec![entry("Editor", "project")],
        };
        let encoded = serde_json::to_string(&layout).unwrap();
        assert!(!encoded.contains("display_id"));
        assert!(!encoded.contains("\"id\""));
        assert_eq!(serde_json::from_str::<Layout>(&encoded).unwrap(), layout);
    }

    #[test]
    fn layout_rejects_unknown_fields_duplicates_and_zero_sizes() {
        assert!(serde_json::from_str::<Layout>(
            r#"{"schema_version":1,"windows":[],"native_id":42}"#
        )
        .is_err());
        let duplicate = Layout {
            schema_version: 1,
            windows: vec![entry("Editor", "same"), entry("Editor", "same")],
        };
        assert!(validate_layout(&duplicate).is_err());
        let mut zero = Layout {
            schema_version: 1,
            windows: vec![entry("Editor", "project")],
        };
        zero.windows[0].bounds.width = 0;
        assert!(validate_layout(&zero).is_err());
    }

    #[cfg(feature = "desktop-acceptance")]
    #[test]
    #[ignore = "requires explicit authorization and an interactive test-owned fixture"]
    fn test_owned_workspace_layout_round_trip() -> AnyResult<()> {
        let fixture = support::fixture::Fixture::spawn("workspace-layout")?;
        let mut agent = AgentHID::new();
        let snapshot = observe_windows(&mut agent)?;
        let window = snapshot
            .windows
            .iter()
            .find(|window| window.title == fixture.title)
            .ok_or("owned fixture was not found")?;
        let id = window.id.clone();
        let original = window.bounds;
        let output = fixture.directory().join("layout.json");
        save_layout(&mut agent, &[id.clone()], &output)?;

        let changed = LogicalRect {
            x: original.x + 40,
            y: original.y + 30,
            width: original.width + 20,
            height: original.height + 20,
        };
        apply_bounds(&mut agent, &id, changed, "workspace-test-change")?;
        restore_layout(&mut agent, &read_layout(&output)?, true)?;
        let final_snapshot = observe_windows(&mut agent)?;
        let restored = support::window_by_id(&final_snapshot.windows, &id)?;
        assert_eq!(restored.bounds, original);
        Ok(())
    }
}
