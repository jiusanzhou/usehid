//! Screen information utilities and global logical display geometry.

use crate::error::{Error, Result};
use crate::geometry::{DisplayInfo, LogicalRect};

#[cfg(target_os = "linux")]
#[path = "screen/linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "screen/macos.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "screen/windows.rs"]
mod platform;

/// Screen dimensions retained for the existing platform-specific `size()` contract.
#[derive(Debug, Clone, Copy, Default)]
pub struct ScreenSize {
    pub width: u32,
    pub height: u32,
}

/// Mouse position in global Agent desktop coordinates.
#[derive(Debug, Clone, Copy, Default)]
pub struct Position {
    pub x: i32,
    pub y: i32,
}

/// Get the legacy screen size. Linux reports the X11 root; macOS/Windows report primary.
pub fn size() -> Result<ScreenSize> {
    platform::get_screen_size()
}

/// Enumerate active displays using opaque native IDs and global logical bounds.
pub fn displays() -> Result<Vec<DisplayInfo>> {
    platform::list_displays()
}

pub(crate) fn display_by_id(id: &str) -> Result<DisplayInfo> {
    if id.is_empty() {
        return Err(Error::InvalidAction("Display ID cannot be empty".into()));
    }
    displays()?
        .into_iter()
        .find(|display| display.id == id)
        .ok_or_else(|| Error::InvalidAction(format!("Unknown display ID: {id}")))
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
pub(crate) fn primary_display() -> Result<DisplayInfo> {
    let displays = displays()?;
    displays
        .iter()
        .find(|display| display.primary)
        .or_else(|| displays.first())
        .cloned()
        .ok_or_else(|| Error::QueryFailed("No active displays were found".into()))
}

/// Associate a rectangle with the display having the largest intersection.
/// Equal-area ties retain native enumeration order; no intersection returns None.
pub(crate) fn associate_display(
    displays: &[DisplayInfo],
    bounds: LogicalRect,
) -> Option<DisplayInfo> {
    let mut best: Option<(u64, DisplayInfo)> = None;
    for display in displays {
        let area = bounds.intersection_area(display.bounds);
        if area > 0 && best.as_ref().is_none_or(|(best_area, _)| area > *best_area) {
            best = Some((area, display.clone()));
        }
    }
    best.map(|(_, display)| display)
}

pub(crate) fn display_for_rect(bounds: LogicalRect) -> Result<Option<DisplayInfo>> {
    Ok(associate_display(&displays()?, bounds))
}

/// Get the current mouse cursor position.
pub fn position() -> Result<Position> {
    platform::get_mouse_position()
}

/// Move mouse to absolute global logical coordinates.
pub fn move_to(x: i32, y: i32) -> Result<()> {
    let result = platform::move_mouse_to(x, y);
    crate::engine::record_hid_submission(&result);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn display(id: &str, x: i32, y: i32, width: u32, height: u32) -> DisplayInfo {
        DisplayInfo {
            id: id.into(),
            bounds: LogicalRect {
                x,
                y,
                width,
                height,
            },
            primary: false,
        }
    }

    #[test]
    fn display_association_uses_largest_intersection() {
        let displays = vec![
            display("left", -1000, 0, 1000, 100),
            display("primary", 0, 0, 1000, 1000),
        ];
        let bounds = LogicalRect {
            x: -100,
            y: 0,
            width: 200,
            height: 200,
        };
        assert_eq!(
            associate_display(&displays, bounds).map(|display| display.id),
            Some("primary".into())
        );
        assert_eq!(associate_display(&displays, LogicalRect::default()), None);
    }

    #[test]
    fn display_association_preserves_native_order_for_ties() {
        let displays = vec![
            display("first", -100, 0, 100, 100),
            display("second", 0, 0, 100, 100),
        ];
        let bounds = LogicalRect {
            x: -50,
            y: 0,
            width: 100,
            height: 100,
        };
        assert_eq!(
            associate_display(&displays, bounds).map(|display| display.id),
            Some("first".into())
        );
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
mod platform {
    use super::*;

    pub fn get_screen_size() -> Result<ScreenSize> {
        Err(Error::PlatformNotSupported("screen size query".into()))
    }

    pub fn list_displays() -> Result<Vec<DisplayInfo>> {
        Err(Error::PlatformNotSupported("display enumeration".into()))
    }

    pub fn get_mouse_position() -> Result<Position> {
        Err(Error::PlatformNotSupported("mouse position query".into()))
    }

    pub fn move_mouse_to(_x: i32, _y: i32) -> Result<()> {
        Err(Error::PlatformNotSupported("mouse move_to".into()))
    }
}
