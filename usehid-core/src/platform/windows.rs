//! Windows HID backend using SendInput API
//!
//! Uses Win32 SendInput for mouse and keyboard simulation.
//! For gamepad, uses ViGEmBus if available.

use super::HidBackend;
use crate::error::{Error, Result};

#[cfg(target_os = "windows")]
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYBD_EVENT_FLAGS,
    KEYEVENTF_KEYUP, MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP, MOUSEEVENTF_MIDDLEDOWN,
    MOUSEEVENTF_MIDDLEUP, MOUSEEVENTF_MOVE, MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP,
    MOUSEEVENTF_WHEEL, MOUSEINPUT, MOUSE_EVENT_FLAGS, VIRTUAL_KEY,
};

#[cfg(target_os = "windows")]
const WHEEL_DELTA: i32 = 120;

#[cfg(target_os = "windows")]
use std::mem::size_of;
#[cfg(target_os = "windows")]
use std::sync::Mutex;

/// Windows SendInput mouse backend
#[cfg(target_os = "windows")]
pub struct WindowsMouseBackend {
    buttons: Mutex<u8>,
}

#[cfg(target_os = "windows")]
impl WindowsMouseBackend {
    pub fn new() -> Result<Self> {
        Ok(Self {
            buttons: Mutex::new(0),
        })
    }

    fn send_mouse_input(
        &self,
        flags: MOUSE_EVENT_FLAGS,
        dx: i32,
        dy: i32,
        data: i32,
    ) -> Result<()> {
        let input = INPUT {
            r#type: INPUT_MOUSE,
            Anonymous: INPUT_0 {
                mi: MOUSEINPUT {
                    dx,
                    dy,
                    mouseData: data as u32,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };

        unsafe {
            let sent = SendInput(&[input], size_of::<INPUT>() as i32);
            if sent == 0 {
                return Err(Error::SendFailed("SendInput failed".into()));
            }
        }
        Ok(())
    }
}

#[cfg(target_os = "windows")]
impl HidBackend for WindowsMouseBackend {
    fn send_report(&self, report: &[u8]) -> Result<()> {
        if report.len() < 4 {
            return Err(Error::SendFailed("Invalid mouse report".into()));
        }

        let buttons = report[0];
        let dx = report[1] as i8 as i32;
        let dy = report[2] as i8 as i32;
        let wheel = report[3] as i8 as i32;

        // Move mouse
        if dx != 0 || dy != 0 {
            self.send_mouse_input(MOUSEEVENTF_MOVE, dx, dy, 0)?;
        }

        // Update button state after all input events succeed.
        let mut old_buttons = self
            .buttons
            .lock()
            .map_err(|_| Error::SendFailed("Mouse state lock poisoned".into()))?;
        let previous = *old_buttons;

        // Left button
        if (buttons & 0x01) != 0 && (previous & 0x01) == 0 {
            self.send_mouse_input(MOUSEEVENTF_LEFTDOWN, 0, 0, 0)?;
        } else if (buttons & 0x01) == 0 && (previous & 0x01) != 0 {
            self.send_mouse_input(MOUSEEVENTF_LEFTUP, 0, 0, 0)?;
        }

        // Right button
        if (buttons & 0x02) != 0 && (previous & 0x02) == 0 {
            self.send_mouse_input(MOUSEEVENTF_RIGHTDOWN, 0, 0, 0)?;
        } else if (buttons & 0x02) == 0 && (previous & 0x02) != 0 {
            self.send_mouse_input(MOUSEEVENTF_RIGHTUP, 0, 0, 0)?;
        }

        // Middle button
        if (buttons & 0x04) != 0 && (previous & 0x04) == 0 {
            self.send_mouse_input(MOUSEEVENTF_MIDDLEDOWN, 0, 0, 0)?;
        } else if (buttons & 0x04) == 0 && (previous & 0x04) != 0 {
            self.send_mouse_input(MOUSEEVENTF_MIDDLEUP, 0, 0, 0)?;
        }

        // Scroll wheel
        if wheel != 0 {
            self.send_mouse_input(MOUSEEVENTF_WHEEL, 0, 0, wheel * WHEEL_DELTA)?;
        }

        *old_buttons = buttons;
        Ok(())
    }

    fn destroy(self: Box<Self>) -> Result<()> {
        Ok(())
    }
}

/// Windows SendInput keyboard backend
#[cfg(target_os = "windows")]
pub struct WindowsKeyboardBackend {
    previous: Mutex<[u8; 8]>,
}

#[cfg(target_os = "windows")]
impl WindowsKeyboardBackend {
    pub fn new() -> Result<Self> {
        Ok(Self {
            previous: Mutex::new([0; 8]),
        })
    }

    fn send_key(&self, vk: u16, down: bool) -> Result<()> {
        let flags = if down {
            KEYBD_EVENT_FLAGS::default()
        } else {
            KEYEVENTF_KEYUP
        };

        let input = INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: VIRTUAL_KEY(vk),
                    wScan: 0,
                    dwFlags: flags,
                    time: 0,
                    dwExtraInfo: 0,
                },
            },
        };

        unsafe {
            let sent = SendInput(&[input], size_of::<INPUT>() as i32);
            if sent == 0 {
                return Err(Error::SendFailed("SendInput failed".into()));
            }
        }
        Ok(())
    }

    // Convert USB HID keycode to Windows virtual key code
    fn hid_to_vk(hid: u8) -> Option<u16> {
        Some(match hid {
            0x04..=0x1D => (hid - 0x04 + 0x41) as u16, // A-Z
            0x1E..=0x26 => (hid - 0x1E + 0x31) as u16, // 1-9
            0x27 => 0x30,                              // 0
            0x28 => 0x0D,                              // Enter
            0x29 => 0x1B,                              // Escape
            0x2A => 0x08,                              // Backspace
            0x2B => 0x09,                              // Tab
            0x2C => 0x20,                              // Space
            0x2D => 0xBD,                              // Minus
            0x2E => 0xBB,                              // Equal
            0x2F => 0xDB,                              // Left Bracket
            0x30 => 0xDD,                              // Right Bracket
            0x31 => 0xDC,                              // Backslash
            0x33 => 0xBA,                              // Semicolon
            0x34 => 0xDE,                              // Quote
            0x35 => 0xC0,                              // Grave
            0x36 => 0xBC,                              // Comma
            0x37 => 0xBE,                              // Period
            0x38 => 0xBF,                              // Slash
            0x39 => 0x14,                              // Caps Lock
            0x3A..=0x45 => (hid - 0x3A + 0x70) as u16, // F1-F12
            0x49 => 0x2D,                              // Insert
            0x4A => 0x24,                              // Home
            0x4B => 0x21,                              // Page Up
            0x4C => 0x2E,                              // Delete
            0x4D => 0x23,                              // End
            0x4E => 0x22,                              // Page Down
            0x4F => 0x27,                              // Right Arrow
            0x50 => 0x25,                              // Left Arrow
            0x51 => 0x28,                              // Down Arrow
            0x52 => 0x26,                              // Up Arrow
            _ => return None,
        })
    }

    fn key_events(previous: [u8; 8], next: [u8; 8]) -> Result<Vec<(u16, bool)>> {
        const MODIFIERS: [(u8, u16); 8] = [
            (0x01, 0xA2),
            (0x02, 0xA0),
            (0x04, 0xA4),
            (0x08, 0x5B),
            (0x10, 0xA3),
            (0x20, 0xA1),
            (0x40, 0xA5),
            (0x80, 0x5C),
        ];

        let mut events = Vec::new();
        for key in previous[2..].iter().filter(|key| **key != 0) {
            if !next[2..].contains(key) {
                let vk = Self::hid_to_vk(*key)
                    .ok_or_else(|| Error::SendFailed(format!("Unsupported HID key: {key:#x}")))?;
                events.push((vk, false));
            }
        }
        for (mask, vk) in MODIFIERS {
            if previous[0] & mask != 0 && next[0] & mask == 0 {
                events.push((vk, false));
            }
        }
        for (mask, vk) in MODIFIERS {
            if previous[0] & mask == 0 && next[0] & mask != 0 {
                events.push((vk, true));
            }
        }
        for key in next[2..].iter().filter(|key| **key != 0) {
            if !previous[2..].contains(key) {
                let vk = Self::hid_to_vk(*key)
                    .ok_or_else(|| Error::SendFailed(format!("Unsupported HID key: {key:#x}")))?;
                events.push((vk, true));
            }
        }
        Ok(events)
    }
}

#[cfg(target_os = "windows")]
impl HidBackend for WindowsKeyboardBackend {
    fn send_report(&self, report: &[u8]) -> Result<()> {
        let next: [u8; 8] = report
            .try_into()
            .map_err(|_| Error::SendFailed("Invalid keyboard report".into()))?;
        let mut previous = self
            .previous
            .lock()
            .map_err(|_| Error::SendFailed("Keyboard state lock poisoned".into()))?;
        let events = Self::key_events(*previous, next)?;
        for (vk, down) in events {
            self.send_key(vk, down)?;
        }
        *previous = next;
        Ok(())
    }

    fn destroy(mut self: Box<Self>) -> Result<()> {
        let previous = *self
            .previous
            .get_mut()
            .map_err(|_| Error::SendFailed("Keyboard state lock poisoned".into()))?;
        for (vk, _) in Self::key_events(previous, [0; 8])? {
            self.send_key(vk, false)?;
        }
        Ok(())
    }
}

/// Placeholder gamepad backend (requires ViGEmBus)
#[cfg(target_os = "windows")]
pub struct WindowsGamepadBackend;

#[cfg(target_os = "windows")]
impl HidBackend for WindowsGamepadBackend {
    fn send_report(&self, _report: &[u8]) -> Result<()> {
        Err(Error::PlatformNotSupported(
            "Windows gamepad requires ViGEmBus driver. Install from https://github.com/ViGEm/ViGEmBus".into()
        ))
    }

    fn destroy(self: Box<Self>) -> Result<()> {
        Ok(())
    }
}

#[cfg(target_os = "windows")]
pub fn create_mouse_backend(_name: &str) -> Result<Box<dyn HidBackend>> {
    Ok(Box::new(WindowsMouseBackend::new()?))
}

#[cfg(target_os = "windows")]
pub fn create_keyboard_backend(_name: &str) -> Result<Box<dyn HidBackend>> {
    Ok(Box::new(WindowsKeyboardBackend::new()?))
}

#[cfg(target_os = "windows")]
pub fn create_gamepad_backend(_name: &str) -> Result<Box<dyn HidBackend>> {
    Err(Error::PlatformNotSupported(
        "Windows gamepad requires ViGEmBus driver".into(),
    ))
}

// Non-Windows stubs
#[cfg(not(target_os = "windows"))]
pub fn create_mouse_backend(_name: &str) -> Result<Box<dyn HidBackend>> {
    Err(Error::PlatformNotSupported("Not on Windows".into()))
}

#[cfg(not(target_os = "windows"))]
pub fn create_keyboard_backend(_name: &str) -> Result<Box<dyn HidBackend>> {
    Err(Error::PlatformNotSupported("Not on Windows".into()))
}

#[cfg(not(target_os = "windows"))]
pub fn create_gamepad_backend(_name: &str) -> Result<Box<dyn HidBackend>> {
    Err(Error::PlatformNotSupported("Not on Windows".into()))
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::WindowsKeyboardBackend;

    #[test]
    fn keyboard_reports_generate_transitions_not_automatic_taps() {
        let mut pressed = [0; 8];
        pressed[2] = 0x04;
        assert_eq!(
            WindowsKeyboardBackend::key_events([0; 8], pressed).unwrap(),
            vec![(0x41, true)]
        );
        assert!(WindowsKeyboardBackend::key_events(pressed, pressed)
            .unwrap()
            .is_empty());
        assert_eq!(
            WindowsKeyboardBackend::key_events(pressed, [0; 8]).unwrap(),
            vec![(0x41, false)]
        );
    }

    #[test]
    fn combo_releases_key_before_modifier() {
        let mut previous = [0; 8];
        previous[0] = 0x01;
        previous[2] = 0x06;
        assert_eq!(
            WindowsKeyboardBackend::key_events(previous, [0; 8]).unwrap(),
            vec![(0x43, false), (0xA2, false)]
        );
    }
}
