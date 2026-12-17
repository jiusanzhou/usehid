//! Thread-scoped DPI awareness for Win32 desktop coordinate operations.

use crate::error::{Error, Result};
use std::ffi::c_void;

type DpiAwarenessContext = *mut c_void;

const DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2: DpiAwarenessContext =
    -4_isize as DpiAwarenessContext;

#[link(name = "user32")]
extern "system" {
    fn SetThreadDpiAwarenessContext(context: DpiAwarenessContext) -> DpiAwarenessContext;
}

struct DpiAwarenessGuard {
    previous: DpiAwarenessContext,
}

impl DpiAwarenessGuard {
    fn enter() -> Result<Self> {
        let previous =
            unsafe { SetThreadDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
        if previous.is_null() {
            return Err(Error::QueryFailed(format!(
                "SetThreadDpiAwarenessContext failed: {}",
                windows::core::Error::from_win32()
            )));
        }
        Ok(Self { previous })
    }
}

impl Drop for DpiAwarenessGuard {
    fn drop(&mut self) {
        if !self.previous.is_null() {
            unsafe {
                SetThreadDpiAwarenessContext(self.previous);
            }
        }
    }
}

/// Run an operation with per-monitor-v2 awareness on the current thread only.
pub(crate) fn with_dpi_awareness<T>(operation: impl FnOnce() -> Result<T>) -> Result<T> {
    let _guard = DpiAwarenessGuard::enter()?;
    operation()
}
