//! X11 screen, display, and pointer operations.

use super::{Position, ScreenSize};
use crate::error::{Error, Result};
use crate::geometry::{DisplayInfo, LogicalRect};
use std::collections::HashSet;
use std::process::Command;

fn parse_root_size(output: &str) -> Option<ScreenSize> {
    for line in output.lines() {
        let Some((_, dimensions)) = line.split_once("dimensions:") else {
            continue;
        };
        let Some(dimensions) = dimensions.split_whitespace().next() else {
            continue;
        };
        let Some((width, height)) = dimensions.split_once('x') else {
            continue;
        };
        let (Ok(width), Ok(height)) = (width.parse::<u32>(), height.parse::<u32>()) else {
            continue;
        };
        if width > 0 && height > 0 {
            return Some(ScreenSize { width, height });
        }
    }
    None
}

fn parse_randr_geometry(value: &str) -> Option<LogicalRect> {
    let (width, rest) = value.split_once('x')?;
    let offset = rest.find(['+', '-'])?;
    let (height, offsets) = rest.split_at(offset);
    // Find the delimiter between the coordinates, retaining both signs.
    let y_delimiter = offsets
        .char_indices()
        .skip(1)
        .find(|(_, character)| *character == '+' || *character == '-')?
        .0;
    let (x, y) = offsets.split_at(y_delimiter);

    let width = width.parse::<u32>().ok()?;
    let height = height.parse::<u32>().ok()?;
    if width == 0 || height == 0 {
        return None;
    }
    Some(LogicalRect {
        x: x.parse::<i32>().ok()?,
        y: y.parse::<i32>().ok()?,
        width,
        height,
    })
}

fn parse_xrandr(output: &str) -> Option<Vec<DisplayInfo>> {
    let mut displays = Vec::new();
    let mut ids = HashSet::new();

    for line in output.lines() {
        let mut fields = line.split_whitespace();
        let Some(id) = fields.next() else {
            continue;
        };
        if fields.next() != Some("connected") {
            continue;
        }

        let mut primary = false;
        let mut geometry = None;
        for field in fields {
            if field == "primary" {
                primary = true;
                continue;
            }
            if field.as_bytes().first().is_some_and(u8::is_ascii_digit) && field.contains('x') {
                if geometry.is_some() {
                    return None;
                }
                geometry = Some(parse_randr_geometry(field)?);
            }
        }

        // A connected output without an active CRTC has no geometry token.
        let Some(bounds) = geometry else {
            continue;
        };
        if !ids.insert(id.to_owned()) {
            return None;
        }
        displays.push(DisplayInfo {
            id: id.to_owned(),
            bounds,
            primary,
        });
    }

    (!displays.is_empty()).then_some(displays)
}

fn root_display(size: ScreenSize) -> DisplayInfo {
    DisplayInfo {
        id: "root".into(),
        bounds: LogicalRect {
            x: 0,
            y: 0,
            width: size.width,
            height: size.height,
        },
        primary: true,
    }
}

pub fn get_screen_size() -> Result<ScreenSize> {
    let output = Command::new("xdpyinfo")
        .output()
        .map_err(|error| Error::QueryFailed(format!("xdpyinfo failed: {error}")))?;
    if !output.status.success() {
        return Err(Error::QueryFailed(format!(
            "xdpyinfo failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    parse_root_size(&String::from_utf8_lossy(&output.stdout))
        .ok_or_else(|| Error::QueryFailed("Could not parse X11 root screen size".into()))
}

pub fn list_displays() -> Result<Vec<DisplayInfo>> {
    let displays = Command::new("xrandr")
        .arg("--current")
        .output()
        .ok()
        .filter(|output| output.status.success())
        .and_then(|output| parse_xrandr(&String::from_utf8_lossy(&output.stdout)));

    match displays {
        Some(displays) => Ok(displays),
        // Xvfb and other minimal X11 servers may not expose RANDR 1.2 outputs.
        None => get_screen_size().map(|size| vec![root_display(size)]),
    }
}

pub fn get_mouse_position() -> Result<Position> {
    let output = Command::new("xdotool")
        .args(["getmouselocation", "--shell"])
        .output()
        .map_err(|error| Error::QueryFailed(format!("xdotool failed: {error}")))?;
    if !output.status.success() {
        return Err(Error::QueryFailed(format!(
            "xdotool getmouselocation failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut x = None;
    let mut y = None;
    for line in stdout.lines() {
        if let Some(value) = line.strip_prefix("X=") {
            x = Some(value.parse::<i32>().map_err(|_| {
                Error::QueryFailed(format!("Invalid xdotool X coordinate: {value}"))
            })?);
        } else if let Some(value) = line.strip_prefix("Y=") {
            y = Some(value.parse::<i32>().map_err(|_| {
                Error::QueryFailed(format!("Invalid xdotool Y coordinate: {value}"))
            })?);
        }
    }
    match (x, y) {
        (Some(x), Some(y)) => Ok(Position { x, y }),
        _ => Err(Error::QueryFailed(
            "xdotool did not return both mouse coordinates".into(),
        )),
    }
}

pub fn move_mouse_to(x: i32, y: i32) -> Result<()> {
    let status = Command::new("xdotool")
        .args(["mousemove", &x.to_string(), &y.to_string()])
        .status()
        .map_err(|error| Error::MoveFailed(format!("xdotool failed: {error}")))?;
    if status.success() {
        Ok(())
    } else {
        Err(Error::MoveFailed("xdotool mousemove failed".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_root_dimensions_without_defaulting_invalid_values() {
        let output = "name of display: :99\nscreen #0:\n  dimensions:    4480x1440 pixels (1183x381 millimeters)\n";
        assert_eq!(
            parse_root_size(output).map(|size| (size.width, size.height)),
            Some((4480, 1440))
        );
        assert!(parse_root_size("screen #0:\n dimensions: 0x1080 pixels").is_none());
        assert!(parse_root_size("not xdpyinfo output").is_none());
    }

    #[test]
    fn parses_signed_randr_geometry() {
        assert_eq!(
            parse_randr_geometry("2560x1440-2560-200"),
            Some(LogicalRect {
                x: -2560,
                y: -200,
                width: 2560,
                height: 1440,
            })
        );
        assert_eq!(
            parse_randr_geometry("1920x1080+2560+0"),
            Some(LogicalRect {
                x: 2560,
                y: 0,
                width: 1920,
                height: 1080,
            })
        );
        assert_eq!(parse_randr_geometry("1920x1080+2147483648+0"), None);
        assert_eq!(parse_randr_geometry("1920x1080+0"), None);
        assert_eq!(parse_randr_geometry("0x1080+0+0"), None);
    }

    #[test]
    fn parses_only_active_randr_outputs_and_primary() {
        let output = "\
Screen 0: minimum 8 x 8, current 4480 x 1440, maximum 32767 x 32767\n\
HDMI-1 connected 2560x1440-2560-200 (normal left inverted right x axis y axis) 600mm x 340mm\n\
   2560x1440     60.00*+\n\
DP-1 connected primary 1920x1080+0+0 (normal left inverted right x axis y axis) 510mm x 290mm\n\
   1920x1080     60.00*+\n\
DP-2 connected (normal left inverted right x axis y axis)\n\
DP-3 disconnected (normal left inverted right x axis y axis)\n";
        assert_eq!(
            parse_xrandr(output),
            Some(vec![
                DisplayInfo {
                    id: "HDMI-1".into(),
                    bounds: LogicalRect {
                        x: -2560,
                        y: -200,
                        width: 2560,
                        height: 1440,
                    },
                    primary: false,
                },
                DisplayInfo {
                    id: "DP-1".into(),
                    bounds: LogicalRect {
                        x: 0,
                        y: 0,
                        width: 1920,
                        height: 1080,
                    },
                    primary: true,
                },
            ])
        );
    }

    #[test]
    fn unparseable_or_empty_randr_output_requests_root_fallback() {
        assert_eq!(parse_xrandr(""), None);
        assert_eq!(
            parse_xrandr("DP-1 connected (normal left inverted right x axis y axis)"),
            None
        );
        assert_eq!(parse_xrandr("DP-1 connected 1920x1080+bad+0"), None);
        assert_eq!(parse_xrandr("DP-1 connected 1920x1080+0+0+0"), None);
    }
}
