//! Virtual Mouse implementation

use crate::error::Result;
use crate::hid::MouseReport;
use crate::platform::HidBackend;
use crate::Device;
use bitflags::bitflags;
use serde::{Deserialize, Serialize};

bitflags! {
    /// Mouse button flags
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
    pub struct MouseButton: u8 {
        const LEFT = 0x01;
        const RIGHT = 0x02;
        const MIDDLE = 0x04;
        const BUTTON4 = 0x08;
        const BUTTON5 = 0x10;
    }
}

fn take_axis_step(remaining: &mut i64) -> i8 {
    let step = (*remaining).clamp(-127, 127) as i8;
    *remaining -= i64::from(step);
    step
}

/// Virtual mouse device
pub struct Mouse {
    backend: Option<Box<dyn HidBackend>>,
    report: MouseReport,
    name: String,
}

impl Mouse {
    /// Create a new virtual mouse
    pub fn new() -> Self {
        Self::with_name("useHID Virtual Mouse")
    }

    /// Create a new virtual mouse with custom name
    pub fn with_name(name: &str) -> Self {
        Self {
            backend: None,
            report: MouseReport::default(),
            name: name.to_string(),
        }
    }

    #[cfg(test)]
    pub(crate) fn with_test_backend(backend: crate::platform::test::RecordingBackend) -> Self {
        let mut mouse = Self::new();
        mouse.backend = Some(Box::new(backend));
        mouse
    }

    /// Move mouse by relative offset
    pub fn move_by(&mut self, dx: i32, dy: i32) -> Result<()> {
        let mut remaining_x = i64::from(dx);
        let mut remaining_y = i64::from(dy);

        let result = (|| {
            while remaining_x != 0 || remaining_y != 0 {
                self.report.x = take_axis_step(&mut remaining_x);
                self.report.y = take_axis_step(&mut remaining_y);
                self.send_report()?;
            }
            Ok(())
        })();

        self.report.x = 0;
        self.report.y = 0;
        result
    }

    /// Press mouse button(s)
    pub fn press(&mut self, button: MouseButton) -> Result<()> {
        self.report.buttons |= button.bits();
        self.send_report()
    }

    /// Release mouse button(s)
    pub fn release(&mut self, button: MouseButton) -> Result<()> {
        self.report.buttons &= !button.bits();
        self.send_report()
    }

    /// Click (press and release) mouse button
    pub fn click(&mut self, button: MouseButton) -> Result<()> {
        self.click_with(button, |duration| {
            std::thread::sleep(duration);
            Ok(())
        })
    }

    pub(crate) fn click_with<F>(&mut self, button: MouseButton, mut sleep: F) -> Result<()>
    where
        F: FnMut(std::time::Duration) -> Result<()>,
    {
        self.press(button)?;
        if let Err(error) = sleep(std::time::Duration::from_millis(10)) {
            let _ = self.release(button);
            return Err(error);
        }
        self.release(button).inspect_err(|_| {
            let _ = self.release(button);
        })
    }

    /// Double click
    pub fn double_click(&mut self, button: MouseButton) -> Result<()> {
        self.double_click_with(button, |duration| {
            std::thread::sleep(duration);
            Ok(())
        })
    }

    pub(crate) fn double_click_with<F>(&mut self, button: MouseButton, mut sleep: F) -> Result<()>
    where
        F: FnMut(std::time::Duration) -> Result<()>,
    {
        self.click_with(button, &mut sleep)?;
        sleep(std::time::Duration::from_millis(50))?;
        self.click_with(button, sleep)
    }

    /// Release every held mouse button without changing the cursor position.
    pub fn release_all(&mut self) -> Result<()> {
        let previous = self.report;
        self.report.buttons = 0;
        self.report.wheel = 0;
        self.send_report().inspect_err(|_| self.report = previous)
    }

    /// Scroll wheel
    pub fn scroll(&mut self, delta: i8) -> Result<()> {
        self.report.wheel = delta;
        self.send_report()?;
        self.report.wheel = 0;
        Ok(())
    }

    fn send_report(&self) -> Result<()> {
        if let Some(backend) = &self.backend {
            let result = backend.send_report(self.report.as_bytes());
            crate::engine::record_hid_submission(&result);
            result
        } else {
            Err(crate::error::Error::DeviceNotCreated)
        }
    }
}

impl Default for Mouse {
    fn default() -> Self {
        Self::new()
    }
}

impl Device for Mouse {
    fn create(&mut self) -> Result<()> {
        if self.backend.is_some() {
            return Err(crate::error::Error::DeviceAlreadyExists);
        }

        let backend = crate::platform::create_mouse_backend(&self.name)?;
        self.backend = Some(backend);
        Ok(())
    }

    fn destroy(&mut self) -> Result<()> {
        if self.backend.is_none() {
            return Err(crate::error::Error::DeviceNotCreated);
        }
        let release = self.release_all();
        let destroy = self
            .backend
            .take()
            .expect("backend checked above")
            .destroy();
        release.and(destroy)
    }

    fn is_created(&self) -> bool {
        self.backend.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::platform::test::RecordingBackend;

    fn mouse_with_backend(backend: RecordingBackend) -> Mouse {
        let mut mouse = Mouse::new();
        mouse.backend = Some(Box::new(backend));
        mouse
    }

    fn reports(backend: &RecordingBackend) -> Vec<Vec<u8>> {
        backend.reports.lock().unwrap().clone()
    }

    #[test]
    fn relative_move_preserves_both_axis_totals() {
        let backend = RecordingBackend::default();
        let mut mouse = mouse_with_backend(backend.clone());
        mouse.report.buttons = MouseButton::LEFT.bits();

        mouse.move_by(200, 1000).unwrap();

        let reports = reports(&backend);
        assert_eq!(reports.len(), 8);
        assert_eq!(reports.iter().map(|r| r[1] as i8 as i32).sum::<i32>(), 200);
        assert_eq!(reports.iter().map(|r| r[2] as i8 as i32).sum::<i32>(), 1000);
        assert!(reports.iter().all(|r| r[0] == MouseButton::LEFT.bits()));
        assert!(reports.iter().skip(2).all(|r| r[1] == 0));
        assert_eq!((mouse.report.x, mouse.report.y), (0, 0));
    }

    #[test]
    fn relative_move_handles_signed_boundaries_and_remainders() {
        for delta in [
            -254, -129, -128, -127, -1, 0, 1, 126, 127, 128, 129, 254, 255,
        ] {
            let backend = RecordingBackend::default();
            let mut mouse = mouse_with_backend(backend.clone());
            mouse.move_by(delta, -delta).unwrap();
            let reports = reports(&backend);
            assert_eq!(
                reports.iter().map(|r| r[1] as i8 as i32).sum::<i32>(),
                delta
            );
            assert_eq!(
                reports.iter().map(|r| r[2] as i8 as i32).sum::<i32>(),
                -delta
            );
        }
    }

    #[test]
    fn zero_move_does_not_send_a_report() {
        let backend = RecordingBackend::default();
        let mut mouse = mouse_with_backend(backend.clone());
        mouse.move_by(0, 0).unwrap();
        assert!(reports(&backend).is_empty());
    }

    #[test]
    fn move_resets_axes_and_propagates_backend_errors() {
        let backend = RecordingBackend::failing(1);
        let mut mouse = mouse_with_backend(backend.clone());
        let error = mouse.move_by(300, 0).unwrap_err();
        assert!(matches!(error, crate::error::Error::SendFailed(_)));
        assert_eq!(reports(&backend).len(), 1);
        assert_eq!((mouse.report.x, mouse.report.y), (0, 0));
    }

    #[test]
    fn release_all_clears_every_button() {
        let backend = RecordingBackend::default();
        let mut mouse = mouse_with_backend(backend.clone());
        mouse.report.buttons = MouseButton::all().bits();
        mouse.release_all().unwrap();
        assert_eq!(mouse.report.buttons, 0);
        assert_eq!(reports(&backend).last().unwrap()[0], 0);
    }

    #[test]
    fn interrupted_click_releases_a_pressed_button() {
        let backend = RecordingBackend::default();
        let mut mouse = mouse_with_backend(backend.clone());
        let error = mouse
            .click_with(MouseButton::LEFT, |_| {
                Err(crate::error::Error::Cancelled("test cancellation".into()))
            })
            .unwrap_err();
        assert!(matches!(error, crate::error::Error::Cancelled(_)));
        assert_eq!(mouse.report.buttons, 0);
        assert_eq!(reports(&backend).last().unwrap()[0], 0);
    }

    #[test]
    fn axis_step_handles_integer_extremes_incrementally() {
        let mut remaining = i64::from(i32::MIN);
        assert_eq!(take_axis_step(&mut remaining), -127);
        assert_eq!(remaining, i64::from(i32::MIN) + 127);

        remaining = i64::from(i32::MAX);
        assert_eq!(take_axis_step(&mut remaining), 127);
        assert_eq!(remaining, i64::from(i32::MAX) - 127);
    }
}
