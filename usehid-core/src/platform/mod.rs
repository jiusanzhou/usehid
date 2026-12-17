//! Platform-specific HID backends

use crate::error::Result;

/// HID backend trait
pub trait HidBackend: Send + Sync {
    /// Send HID report
    fn send_report(&self, report: &[u8]) -> Result<()>;

    /// Identify the selected backend without exposing platform implementation details.
    fn backend_name(&self) -> &'static str {
        "platform_hid"
    }

    /// Destroy the device
    fn destroy(self: Box<Self>) -> Result<()>;
}

#[cfg(test)]
pub(crate) mod test {
    use super::HidBackend;
    use crate::error::{Error, Result};
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex};

    /// Records reports without creating or controlling a real input device.
    #[derive(Clone, Default)]
    pub(crate) struct RecordingBackend {
        pub(crate) reports: Arc<Mutex<Vec<Vec<u8>>>>,
        pub(crate) fail_on_report: Arc<Mutex<Option<usize>>>,
        pub(crate) fail_all_reports: Arc<AtomicBool>,
        pub(crate) destroyed: Arc<AtomicBool>,
    }

    impl RecordingBackend {
        pub(crate) fn failing(report_index: usize) -> Self {
            Self {
                fail_on_report: Arc::new(Mutex::new(Some(report_index))),
                ..Self::default()
            }
        }

        pub(crate) fn failing_always() -> Self {
            Self {
                fail_all_reports: Arc::new(AtomicBool::new(true)),
                ..Self::default()
            }
        }
    }

    impl HidBackend for RecordingBackend {
        fn send_report(&self, report: &[u8]) -> Result<()> {
            if self.fail_all_reports.load(Ordering::SeqCst) {
                return Err(Error::SendFailed("persistent injected test failure".into()));
            }
            let mut reports = self.reports.lock().expect("recording backend lock");
            let mut fail_on = self.fail_on_report.lock().expect("failure injection lock");
            if *fail_on == Some(reports.len()) {
                *fail_on = None;
                return Err(Error::SendFailed("injected test failure".into()));
            }
            reports.push(report.to_vec());
            Ok(())
        }

        fn destroy(self: Box<Self>) -> Result<()> {
            self.destroyed.store(true, Ordering::SeqCst);
            Ok(())
        }
    }
}

#[cfg(target_os = "macos")]
mod macos;

#[cfg(target_os = "linux")]
mod linux;

#[cfg(target_os = "windows")]
mod windows;

#[cfg(target_os = "macos")]
pub use macos::*;

#[cfg(target_os = "linux")]
pub use linux::*;

#[cfg(target_os = "windows")]
pub use windows::*;

// Fallback implementations for unsupported platforms
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
mod fallback {
    use super::*;
    use crate::error::Error;

    pub fn create_mouse_backend(_name: &str) -> Result<Box<dyn HidBackend>> {
        Err(Error::PlatformNotSupported("unsupported platform".into()))
    }

    pub fn create_keyboard_backend(_name: &str) -> Result<Box<dyn HidBackend>> {
        Err(Error::PlatformNotSupported("unsupported platform".into()))
    }

    pub fn create_gamepad_backend(_name: &str) -> Result<Box<dyn HidBackend>> {
        Err(Error::PlatformNotSupported("unsupported platform".into()))
    }
}

#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
pub use fallback::*;
