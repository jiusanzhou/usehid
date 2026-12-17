//! X11 screenshots through ImageMagick's `import` command.

use super::*;
use crate::geometry::DisplayInfo;
use crate::screen::{display_by_id, display_for_rect, ScreenSize};
use std::process::Command;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct CropGeometry {
    width: u32,
    height: u32,
    x: i64,
    y: i64,
}

fn format_geometry(geometry: CropGeometry) -> String {
    format!(
        "{}x{}{:+}{:+}",
        geometry.width, geometry.height, geometry.x, geometry.y
    )
}

fn contains(outer: LogicalRect, inner: LogicalRect) -> bool {
    inner.width > 0
        && inner.height > 0
        && i64::from(inner.x) >= i64::from(outer.x)
        && i64::from(inner.y) >= i64::from(outer.y)
        && inner.right() <= outer.right()
        && inner.bottom() <= outer.bottom()
}

fn virtual_bounds(displays: &[DisplayInfo], root: ScreenSize) -> Result<LogicalRect> {
    let bounds = LogicalRect::containing(displays)
        .ok_or_else(|| Error::ScreenshotFailed("No X11 display bounds were found".into()))?;
    if root.width == 0
        || root.height == 0
        || bounds.width != root.width
        || bounds.height != root.height
    {
        return Err(Error::ScreenshotFailed(format!(
            "X11 root size {}x{} does not match RANDR virtual bounds {}x{}",
            root.width, root.height, bounds.width, bounds.height
        )));
    }
    Ok(bounds)
}

fn crop_geometry(
    bounds: LogicalRect,
    displays: &[DisplayInfo],
    root: ScreenSize,
) -> Result<CropGeometry> {
    let virtual_bounds = virtual_bounds(displays, root)?;
    if !contains(virtual_bounds, bounds) {
        return Err(Error::InvalidAction(format!(
            "Screenshot region {bounds:?} lies outside X11 virtual bounds {virtual_bounds:?}"
        )));
    }

    // RANDR reports global logical coordinates, whose minimum X/Y can be
    // negative. ImageMagick crops the root image from its nonnegative origin.
    let x = i64::from(bounds.x) - i64::from(virtual_bounds.x);
    let y = i64::from(bounds.y) - i64::from(virtual_bounds.y);
    let right = x
        .checked_add(i64::from(bounds.width))
        .ok_or_else(|| Error::ScreenshotFailed("Screenshot X coordinate overflow".into()))?;
    let bottom = y
        .checked_add(i64::from(bounds.height))
        .ok_or_else(|| Error::ScreenshotFailed("Screenshot Y coordinate overflow".into()))?;
    if x < 0 || y < 0 || right > i64::from(root.width) || bottom > i64::from(root.height) {
        return Err(Error::ScreenshotFailed(format!(
            "Screenshot region {bounds:?} cannot be mapped into X11 root pixels"
        )));
    }

    Ok(CropGeometry {
        width: bounds.width,
        height: bounds.height,
        x,
        y,
    })
}

fn import_arguments(crop: Option<CropGeometry>) -> Vec<String> {
    let mut arguments = vec!["-window".into(), "root".into()];
    if let Some(crop) = crop {
        arguments.push("-crop".into());
        arguments.push(format_geometry(crop));
    }
    // Cropping otherwise retains the source canvas offset in PNG metadata.
    arguments.push("+repage".into());
    arguments.push("png:-".into());
    arguments
}

fn import_png(crop: Option<CropGeometry>) -> Result<Vec<u8>> {
    let output = Command::new("import")
        .args(import_arguments(crop))
        .output()
        .map_err(|error| {
            Error::ScreenshotFailed(format!(
                "import command failed: {error}. Install ImageMagick."
            ))
        })?;
    if !output.status.success() {
        return Err(Error::ScreenshotFailed(format!(
            "import failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        )));
    }
    Ok(output.stdout)
}

fn checked_capture(
    png: Vec<u8>,
    bounds: LogicalRect,
    display_id: Option<String>,
) -> Result<Capture> {
    let capture = from_png(png, bounds, display_id)?;
    if capture.metadata.pixel_width != bounds.width
        || capture.metadata.pixel_height != bounds.height
    {
        return Err(Error::ScreenshotFailed(format!(
            "Captured PNG dimensions {}x{} do not match requested bounds {}x{}",
            capture.metadata.pixel_width,
            capture.metadata.pixel_height,
            bounds.width,
            bounds.height
        )));
    }
    Ok(capture)
}

pub fn capture_screen(display: Option<&str>) -> Result<Capture> {
    let Some(id) = display else {
        // Preserve the legacy uncropped full-root image rather than selecting
        // primary, but describe its pixels using global virtual-desktop bounds.
        let displays = crate::screen::displays()?;
        let bounds = virtual_bounds(&displays, crate::screen::size()?)?;
        return checked_capture(import_png(None)?, bounds, None);
    };

    let display = display_by_id(id)?;
    let displays = crate::screen::displays()?;
    if !displays.contains(&display) {
        return Err(Error::QueryFailed(
            "X11 display topology changed while selecting a screenshot display".into(),
        ));
    }
    let crop = crop_geometry(display.bounds, &displays, crate::screen::size()?)?;
    checked_capture(import_png(Some(crop))?, display.bounds, Some(display.id))
}

pub fn capture_region(x: i32, y: i32, width: u32, height: u32) -> Result<Capture> {
    let bounds = LogicalRect {
        x,
        y,
        width,
        height,
    };
    let displays = crate::screen::displays()?;
    let crop = crop_geometry(bounds, &displays, crate::screen::size()?)?;
    let display_id = display_for_rect(bounds)?.map(|display| display.id);
    checked_capture(import_png(Some(crop))?, bounds, display_id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn displays() -> Vec<DisplayInfo> {
        vec![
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
        ]
    }

    fn root() -> ScreenSize {
        ScreenSize {
            width: 4480,
            height: 1440,
        }
    }

    #[test]
    fn translates_negative_logical_origins_to_root_pixels() {
        let displays = displays();
        assert_eq!(
            crop_geometry(displays[0].bounds, &displays, root()).ok(),
            Some(CropGeometry {
                width: 2560,
                height: 1440,
                x: 0,
                y: 0,
            })
        );
        assert_eq!(
            crop_geometry(displays[1].bounds, &displays, root()).ok(),
            Some(CropGeometry {
                width: 1920,
                height: 1080,
                x: 2560,
                y: 200,
            })
        );
        assert_eq!(
            crop_geometry(
                LogicalRect {
                    x: -10,
                    y: -20,
                    width: 30,
                    height: 50,
                },
                &displays,
                root(),
            )
            .ok(),
            Some(CropGeometry {
                width: 30,
                height: 50,
                x: 2550,
                y: 180,
            })
        );
    }

    #[test]
    fn formats_signed_offsets_and_repages_after_cropping() {
        assert_eq!(
            import_arguments(Some(CropGeometry {
                width: 100,
                height: 200,
                x: 0,
                y: 30,
            })),
            [
                "-window",
                "root",
                "-crop",
                "100x200+0+30",
                "+repage",
                "png:-",
            ]
        );
        assert_eq!(
            import_arguments(Some(CropGeometry {
                width: 100,
                height: 200,
                x: -1920,
                y: -100,
            })),
            [
                "-window",
                "root",
                "-crop",
                "100x200-1920-100",
                "+repage",
                "png:-",
            ]
        );
        assert_eq!(
            import_arguments(None),
            ["-window", "root", "+repage", "png:-"]
        );
    }

    #[test]
    fn rejects_root_union_mismatches_and_out_of_bounds_regions() {
        let displays = displays();
        assert!(crop_geometry(
            displays[0].bounds,
            &displays,
            ScreenSize {
                width: 4480,
                height: 1080,
            },
        )
        .is_err());
        assert!(crop_geometry(
            LogicalRect {
                x: -2561,
                y: -200,
                width: 10,
                height: 10,
            },
            &displays,
            root(),
        )
        .is_err());
        assert!(crop_geometry(
            LogicalRect {
                x: 1910,
                y: 1070,
                width: 20,
                height: 20,
            },
            &displays,
            root(),
        )
        .is_err());
    }
}
