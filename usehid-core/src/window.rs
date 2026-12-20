//! Native desktop window enumeration and management.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};

#[cfg(target_os = "linux")]
#[path = "window/linux.rs"]
mod platform;
#[cfg(target_os = "macos")]
#[path = "window/macos.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "window/windows.rs"]
mod platform;

/// Logical screen bounds of a desktop window.
pub type WindowBounds = crate::geometry::LogicalRect;

/// Cross-platform window metadata.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WindowInfo {
    /// Stable for the lifetime of the native window, represented as a string for JSON portability.
    pub id: String,
    pub title: String,
    pub app: String,
    pub bounds: WindowBounds,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_id: Option<String>,
}

/// A window selected by native ID or exact title.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowTarget {
    pub id: Option<String>,
    pub title: Option<String>,
}

impl WindowTarget {
    pub fn new(id: Option<String>, title: Option<String>) -> Result<Self> {
        if matches!(id, Some(ref id) if id.is_empty()) {
            return Err(Error::InvalidAction("Window ID cannot be empty".into()));
        }
        if matches!(title, Some(ref title) if title.is_empty()) {
            return Err(Error::InvalidAction("Window title cannot be empty".into()));
        }
        match (&id, &title) {
            (Some(_), None) | (None, Some(_)) => Ok(Self { id, title }),
            _ => Err(Error::InvalidAction(
                "Provide exactly one of 'id' or 'title' for a window action".into(),
            )),
        }
    }
}

#[cfg(target_os = "macos")]
#[allow(dead_code)]
pub(crate) fn with_ax_window<T>(
    target: &WindowTarget,
    f: impl FnOnce(*mut std::ffi::c_void) -> T,
) -> Result<T> {
    platform::with_ax_window(target, f)
}

#[cfg(target_os = "windows")]
pub(crate) fn resolve_native_window(
    target: &WindowTarget,
) -> Result<windows::Win32::Foundation::HWND> {
    platform::resolve_window(target)
}

pub fn list_windows() -> Result<Vec<WindowInfo>> {
    platform::list_windows()
}

pub fn focus_window(target: &WindowTarget) -> Result<()> {
    platform::focus_window(target)
}

pub fn minimize_window(target: &WindowTarget) -> Result<()> {
    platform::minimize_window(target)
}

pub fn maximize_window(target: &WindowTarget) -> Result<()> {
    platform::maximize_window(target)
}

pub fn move_window(target: &WindowTarget, x: i32, y: i32) -> Result<()> {
    platform::move_window(target, x, y)
}

pub fn resize_window(target: &WindowTarget, width: u32, height: u32) -> Result<()> {
    if width == 0 || height == 0 {
        return Err(Error::InvalidAction(
            "Window width and height must be greater than zero".into(),
        ));
    }
    platform::resize_window(target, width, height)
}

pub fn close_window(target: &WindowTarget) -> Result<()> {
    platform::close_window(target)
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
mod platform {
    use super::*;

    macro_rules! unsupported {
        ($name:ident($($arg:ident : $ty:ty),*) $(-> $ret:ty)?) => {
            pub fn $name($($arg: $ty),*) -> Result<$($ret)?> {
                $(let _ = $arg;)*
                Err(Error::PlatformNotSupported("window management".into()))
            }
        };
    }

    unsupported!(list_windows() -> Vec<WindowInfo>);
    unsupported!(focus_window(target: &WindowTarget));
    unsupported!(minimize_window(target: &WindowTarget));
    unsupported!(maximize_window(target: &WindowTarget));
    unsupported!(move_window(target: &WindowTarget, x: i32, y: i32));
    unsupported!(resize_window(target: &WindowTarget, width: u32, height: u32));
    unsupported!(close_window(target: &WindowTarget));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn target_requires_exactly_one_selector() {
        assert!(WindowTarget::new(Some("42".into()), None).is_ok());
        assert!(WindowTarget::new(None, Some("Editor".into())).is_ok());
        assert!(WindowTarget::new(None, None).is_err());
        assert!(WindowTarget::new(Some("42".into()), Some("Editor".into())).is_err());
        assert!(WindowTarget::new(Some(String::new()), None).is_err());
    }
}
