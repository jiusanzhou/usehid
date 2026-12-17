//! Recover explicitly selected windows after a display is disconnected.
//!
//! Visibility is based on real rectangle intersection, including negative
//! origins and gaps between displays, never on a nearest-display ID.

mod support;

use std::collections::HashSet;
use support::{
    apply_bounds, bounds_operations, has_positive_intersection, observe_desktop, preflight,
    print_window, AnyResult, DesktopSnapshot,
};
use usehid::{AgentHID, DisplayInfo, LogicalRect, WindowInfo};

const MARGIN: i64 = 24;

#[derive(Debug)]
struct RescueTarget {
    current: WindowInfo,
    desired: LogicalRect,
}

fn is_offscreen(window: &WindowInfo, displays: &[DisplayInfo]) -> bool {
    window.bounds.width == 0
        || window.bounds.height == 0
        || !displays
            .iter()
            .any(|display| has_positive_intersection(window.bounds, display.bounds))
}

fn destination_display<'a>(
    displays: &'a [DisplayInfo],
    selected: Option<&str>,
) -> AnyResult<&'a DisplayInfo> {
    if let Some(id) = selected {
        let mut matches = displays.iter().filter(|display| display.id == id);
        let display = matches
            .next()
            .ok_or_else(|| format!("display id {id:?} was not found"))?;
        if matches.next().is_some() {
            return Err(format!("display id {id:?} is ambiguous").into());
        }
        return Ok(display);
    }
    let mut primary = displays.iter().filter(|display| display.primary);
    let display = primary
        .next()
        .ok_or("no primary display; select one explicitly with --display")?;
    if primary.next().is_some() {
        return Err("multiple primary displays; select one explicitly with --display".into());
    }
    Ok(display)
}

fn rescue_bounds(current: LogicalRect, display: LogicalRect) -> AnyResult<LogicalRect> {
    if current.width == 0 || current.height == 0 {
        return Err("cannot infer a useful size for a zero-sized window".into());
    }
    if display.width == 0 || display.height == 0 {
        return Err("destination display has zero dimensions".into());
    }
    let display_width = i64::from(display.width);
    let display_height = i64::from(display.height);
    let margin_x = if display_width > MARGIN * 2 {
        MARGIN
    } else {
        0
    };
    let margin_y = if display_height > MARGIN * 2 {
        MARGIN
    } else {
        0
    };
    let available_width = display_width - margin_x * 2;
    let available_height = display_height - margin_y * 2;
    let width = i64::from(current.width).min(available_width);
    let height = i64::from(current.height).min(available_height);
    Ok(LogicalRect {
        x: i32::try_from(i64::from(display.x) + margin_x)?,
        y: i32::try_from(i64::from(display.y) + margin_y)?,
        width: u32::try_from(width)?,
        height: u32::try_from(height)?,
    })
}

fn resolve_targets(
    snapshot: &DesktopSnapshot,
    ids: &[String],
    display_id: Option<&str>,
) -> AnyResult<Vec<RescueTarget>> {
    if ids.is_empty() {
        return Err("rescue requires at least one explicit --id".into());
    }
    let mut unique_ids = HashSet::new();
    if let Some(duplicate) = ids.iter().find(|id| !unique_ids.insert(*id)) {
        return Err(format!("duplicate selected window id {duplicate:?}").into());
    }
    let display = destination_display(&snapshot.displays, display_id)?;
    let mut targets = Vec::new();
    for id in ids {
        let window = support::window_by_id(&snapshot.windows, id)?;
        if !is_offscreen(window, &snapshot.displays) {
            return Err(format!(
                "window {id:?} is already at least partially visible; refusing to move it"
            )
            .into());
        }
        targets.push(RescueTarget {
            current: window.clone(),
            desired: rescue_bounds(window.bounds, display.bounds)?,
        });
    }
    Ok(targets)
}

fn rescue(
    agent: &mut AgentHID,
    ids: &[String],
    display_id: Option<&str>,
    execute_changes: bool,
) -> AnyResult<()> {
    let snapshot = observe_desktop(agent)?;
    let targets = resolve_targets(&snapshot, ids, display_id)?;
    for target in &targets {
        for operation in bounds_operations(&target.current, target.desired) {
            preflight(agent, operation)?;
        }
    }
    for target in &targets {
        println!(
            "rescue plan id={} title={:?}: {:?} -> {:?}",
            target.current.id, target.current.title, target.current.bounds, target.desired
        );
    }
    if !execute_changes {
        println!("Dry run only; add --execute to rescue these windows.");
        return Ok(());
    }

    let total = targets.len();
    for (index, target) in targets.iter().enumerate() {
        let action_prefix = format!("window-rescue-{}", index + 1);
        if let Err(error) = apply_bounds(agent, &target.current.id, target.desired, &action_prefix)
        {
            return Err(format!(
                "rescue stopped after {index}/{total} windows; earlier changes are not rolled back: {error}"
            )
            .into());
        }
        println!(
            "rescued {}/{}: {:?}",
            index + 1,
            total,
            target.current.title
        );
    }

    let final_snapshot = observe_desktop(agent)?;
    for target in &targets {
        let window = support::window_by_id(&final_snapshot.windows, &target.current.id)?;
        if window.bounds != target.desired
            || !final_snapshot
                .displays
                .iter()
                .any(|display| has_positive_intersection(window.bounds, display.bounds))
        {
            return Err(format!(
                "rescued window is no longer visible at its verified bounds: {window:?}"
            )
            .into());
        }
    }
    Ok(())
}

fn main() -> AnyResult<()> {
    let args = std::env::args().skip(1).collect::<Vec<_>>();
    let mut agent = AgentHID::new();
    match args.first().map(String::as_str) {
        Some("list") if args.len() == 1 => {
            let snapshot = observe_desktop(&mut agent)?;
            for window in snapshot
                .windows
                .iter()
                .filter(|window| is_offscreen(window, &snapshot.displays))
            {
                print_window(window);
            }
        }
        Some("rescue") => {
            let (ids, display_id, execute_changes) = parse_rescue(&args[1..])?;
            rescue(&mut agent, &ids, display_id.as_deref(), execute_changes)?;
        }
        _ => {
            return Err(
                "usage: rescue_windows list | rescue --id ID [--id ID ...] [--display DISPLAY_ID] [--execute]"
                    .into(),
            )
        }
    }
    Ok(())
}

fn parse_rescue(args: &[String]) -> AnyResult<(Vec<String>, Option<String>, bool)> {
    let mut ids = Vec::new();
    let mut display_id = None;
    let mut execute_changes = false;
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--id" => {
                index += 1;
                ids.push(args.get(index).ok_or("missing --id value")?.clone());
            }
            "--display" => {
                index += 1;
                display_id = Some(args.get(index).ok_or("missing --display value")?.clone());
            }
            "--execute" => execute_changes = true,
            _ => return Err(format!("unknown rescue argument: {}", args[index]).into()),
        }
        index += 1;
    }
    Ok((ids, display_id, execute_changes))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(x: i32, y: i32, width: u32, height: u32) -> LogicalRect {
        LogicalRect {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn intersection_handles_negative_origins_edges_and_extremes() {
        let left = display(-2560, -200, 2560, 1440);
        assert!(has_positive_intersection(
            display(-100, -50, 200, 200),
            left
        ));
        assert!(!has_positive_intersection(
            display(-2560, -200, 100, 100),
            display(-2460, -200, 100, 100)
        ));
        assert!(!has_positive_intersection(
            display(-2000, -200, 100, 100),
            display(-1800, -200, 100, 100)
        ));
        assert!(has_positive_intersection(
            LogicalRect {
                x: i32::MIN,
                y: i32::MIN,
                width: u32::MAX,
                height: u32::MAX,
            },
            display(0, 0, 100, 100)
        ));
    }

    #[test]
    fn rescue_clamps_oversized_windows_inside_negative_display() {
        let rescued = rescue_bounds(
            display(-9000, 20, 5000, 3000),
            display(-2560, -1440, 2560, 1440),
        )
        .unwrap();
        assert_eq!(rescued.x, -2536);
        assert_eq!(rescued.y, -1416);
        assert_eq!(rescued.width, 2512);
        assert_eq!(rescued.height, 1392);
        assert!(has_positive_intersection(
            rescued,
            display(-2560, -1440, 2560, 1440)
        ));
    }

    #[cfg(feature = "desktop-acceptance")]
    #[test]
    #[ignore = "requires explicit authorization and an interactive test-owned fixture"]
    fn test_owned_offscreen_window_is_rescued() -> AnyResult<()> {
        let fixture = support::fixture::Fixture::spawn("window-rescue")?;
        let mut agent = AgentHID::new();
        let snapshot = observe_desktop(&mut agent)?;
        let window = snapshot
            .windows
            .iter()
            .find(|window| window.title == fixture.title)
            .ok_or("owned fixture was not found")?;
        let id = window.id.clone();
        let desktop = LogicalRect::containing(&snapshot.displays)
            .ok_or("no displays available for the rescue test")?;
        let offscreen_x = i32::try_from(i64::from(desktop.x) + i64::from(desktop.width) + 200)?;
        let offscreen = LogicalRect {
            x: offscreen_x,
            ..window.bounds
        };
        // This is fixture setup, not the operation under test. macOS may clamp
        // a normal window to a display edge instead of allowing it off-screen.
        support::execute(
            &mut agent,
            serde_json::json!({
                "action": "window_move", "id": id, "x": offscreen.x, "y": offscreen.y
            }),
        )?;
        std::thread::sleep(std::time::Duration::from_millis(200));
        let snapshot = observe_desktop(&mut agent)?;
        if !is_offscreen(
            support::window_by_id(&snapshot.windows, &id)?,
            &snapshot.displays,
        ) {
            eprintln!(
                "off-screen fixture setup is unavailable on this macOS topology; rescue execution remains unverified"
            );
            return Ok(());
        }

        rescue(&mut agent, &[id.clone()], None, true)?;
        let snapshot = observe_desktop(&mut agent)?;
        assert!(!is_offscreen(
            support::window_by_id(&snapshot.windows, &id)?,
            &snapshot.displays
        ));
        Ok(())
    }
}
