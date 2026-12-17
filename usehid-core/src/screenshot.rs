//! Screenshot capture with explicit logical bounds and pixel metadata.

use crate::error::{Error, Result};
use crate::geometry::{Capture, CaptureMetadata, LogicalRect};

#[cfg(target_os = "linux")]
#[path = "screenshot/linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "screenshot/macos.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "screenshot/windows.rs"]
mod platform;

pub(crate) fn from_png(
    png: Vec<u8>,
    bounds: LogicalRect,
    display_id: Option<String>,
) -> Result<Capture> {
    let decoder = png::Decoder::new(std::io::Cursor::new(&png));
    let reader = decoder
        .read_info()
        .map_err(|error| Error::ScreenshotFailed(format!("Invalid captured PNG: {error}")))?;
    let (pixel_width, pixel_height) = {
        let info = reader.info();
        (info.width, info.height)
    };
    if pixel_width == 0 || pixel_height == 0 {
        return Err(Error::ScreenshotFailed(
            "Captured PNG has zero dimensions".into(),
        ));
    }
    Ok(Capture {
        png,
        metadata: CaptureMetadata {
            display_id,
            bounds,
            pixel_width,
            pixel_height,
        },
    })
}

#[cfg(target_os = "macos")]
pub(crate) fn check_permission() -> Result<()> {
    platform::check_permission()
}

/// Capture the legacy default screen or an explicitly selected display.
pub fn capture(display: Option<&str>) -> Result<Capture> {
    platform::capture_screen(display)
}

/// Capture an explicit rectangle in global Agent coordinates.
pub fn capture_region(x: i32, y: i32, width: u32, height: u32) -> Result<Capture> {
    if width == 0 || height == 0 {
        return Err(Error::InvalidAction(
            "Screenshot width and height must be greater than zero".into(),
        ));
    }
    platform::capture_region(x, y, width, height)
}

/// Compatibility wrapper returning only PNG bytes.
pub fn screenshot() -> Result<Vec<u8>> {
    Ok(capture(None)?.png)
}

/// Compatibility wrapper returning only PNG bytes.
pub fn screenshot_region(x: i32, y: i32, width: u32, height: u32) -> Result<Vec<u8>> {
    Ok(capture_region(x, y, width, height)?.png)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
mod platform {
    use super::*;

    pub fn capture_screen(_display: Option<&str>) -> Result<Capture> {
        Err(Error::PlatformNotSupported("screenshot".into()))
    }

    pub fn capture_region(_x: i32, _y: i32, _width: u32, _height: u32) -> Result<Capture> {
        Err(Error::PlatformNotSupported("screenshot_region".into()))
    }
}
