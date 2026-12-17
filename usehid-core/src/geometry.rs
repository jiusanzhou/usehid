//! Shared logical desktop geometry and screenshot metadata.

use serde::{Deserialize, Serialize};

/// A rectangle in global Agent desktop coordinates.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogicalRect {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

impl LogicalRect {
    pub(crate) fn right(self) -> i64 {
        i64::from(self.x) + i64::from(self.width)
    }

    pub(crate) fn bottom(self) -> i64 {
        i64::from(self.y) + i64::from(self.height)
    }

    pub(crate) fn intersection(self, other: Self) -> Option<Self> {
        let left = i64::from(self.x).max(i64::from(other.x));
        let top = i64::from(self.y).max(i64::from(other.y));
        let right = self.right().min(other.right());
        let bottom = self.bottom().min(other.bottom());
        if right <= left || bottom <= top {
            return None;
        }
        Some(Self {
            x: i32::try_from(left).ok()?,
            y: i32::try_from(top).ok()?,
            width: u32::try_from(right - left).ok()?,
            height: u32::try_from(bottom - top).ok()?,
        })
    }

    pub(crate) fn intersection_area(self, other: Self) -> u64 {
        self.intersection(other)
            .map_or(0, |rect| u64::from(rect.width) * u64::from(rect.height))
    }

    pub fn containing(displays: &[DisplayInfo]) -> Option<Self> {
        let mut bounds = displays.first()?.bounds;
        for display in &displays[1..] {
            let left = i64::from(bounds.x).min(i64::from(display.bounds.x));
            let top = i64::from(bounds.y).min(i64::from(display.bounds.y));
            let right = bounds.right().max(display.bounds.right());
            let bottom = bounds.bottom().max(display.bounds.bottom());
            bounds = Self {
                x: i32::try_from(left).ok()?,
                y: i32::try_from(top).ok()?,
                width: u32::try_from(right - left).ok()?,
                height: u32::try_from(bottom - top).ok()?,
            };
        }
        Some(bounds)
    }
}

/// An active display in the current native display topology.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DisplayInfo {
    pub id: String,
    pub bounds: LogicalRect,
    pub primary: bool,
}

/// Metadata required to map captured pixels back to Agent coordinates.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CaptureMetadata {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_id: Option<String>,
    pub bounds: LogicalRect,
    pub pixel_width: u32,
    pub pixel_height: u32,
}

/// PNG bytes and their actual capture geometry.
#[derive(Debug, Clone)]
pub struct Capture {
    pub png: Vec<u8>,
    pub metadata: CaptureMetadata,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intersections_support_negative_origins_and_checked_ranges() {
        let left = LogicalRect {
            x: -2560,
            y: -100,
            width: 2560,
            height: 1440,
        };
        let primary = LogicalRect {
            x: 0,
            y: 0,
            width: 1920,
            height: 1080,
        };
        assert_eq!(left.intersection(primary), None);
        let overlap = LogicalRect {
            x: -10,
            y: -20,
            width: 30,
            height: 50,
        };
        assert_eq!(
            overlap.intersection(primary),
            Some(LogicalRect {
                x: 0,
                y: 0,
                width: 20,
                height: 30,
            })
        );
        assert_eq!(left.intersection_area(primary), 0);
        assert_eq!(overlap.intersection_area(primary), 600);
        let extreme = LogicalRect {
            x: i32::MIN,
            y: i32::MIN,
            width: u32::MAX,
            height: u32::MAX,
        };
        assert_eq!(extreme.right(), i64::from(i32::MAX));
        assert!(extreme.intersection(primary).is_some());
    }

    #[test]
    fn virtual_bounds_include_displays_above_and_left() {
        let displays = vec![
            DisplayInfo {
                id: "primary".into(),
                bounds: LogicalRect {
                    x: 0,
                    y: 0,
                    width: 1920,
                    height: 1080,
                },
                primary: true,
            },
            DisplayInfo {
                id: "left".into(),
                bounds: LogicalRect {
                    x: -2560,
                    y: -200,
                    width: 2560,
                    height: 1440,
                },
                primary: false,
            },
        ];
        assert_eq!(
            LogicalRect::containing(&displays),
            Some(LogicalRect {
                x: -2560,
                y: -200,
                width: 4480,
                height: 1440,
            })
        );
    }
}
