//! Virtual Keyboard implementation

use crate::error::{Error, Result};
use crate::hid::KeyboardReport;
use crate::platform::HidBackend;
use crate::Device;
use bitflags::bitflags;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

bitflags! {
    /// Keyboard modifier flags
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
    pub struct Modifiers: u8 {
        const LEFT_CTRL = 0x01;
        const LEFT_SHIFT = 0x02;
        const LEFT_ALT = 0x04;
        const LEFT_GUI = 0x08;
        const RIGHT_CTRL = 0x10;
        const RIGHT_SHIFT = 0x20;
        const RIGHT_ALT = 0x40;
        const RIGHT_GUI = 0x80;

        const CTRL = Self::LEFT_CTRL.bits();
        const SHIFT = Self::LEFT_SHIFT.bits();
        const ALT = Self::LEFT_ALT.bits();
        const GUI = Self::LEFT_GUI.bits();
        const CMD = Self::LEFT_GUI.bits();
    }
}

/// Key codes (USB HID usage IDs)
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(u8)]
pub enum Key {
    // Letters
    A = 0x04,
    B = 0x05,
    C = 0x06,
    D = 0x07,
    E = 0x08,
    F = 0x09,
    G = 0x0A,
    H = 0x0B,
    I = 0x0C,
    J = 0x0D,
    K = 0x0E,
    L = 0x0F,
    M = 0x10,
    N = 0x11,
    O = 0x12,
    P = 0x13,
    Q = 0x14,
    R = 0x15,
    S = 0x16,
    T = 0x17,
    U = 0x18,
    V = 0x19,
    W = 0x1A,
    X = 0x1B,
    Y = 0x1C,
    Z = 0x1D,

    // Numbers
    Num1 = 0x1E,
    Num2 = 0x1F,
    Num3 = 0x20,
    Num4 = 0x21,
    Num5 = 0x22,
    Num6 = 0x23,
    Num7 = 0x24,
    Num8 = 0x25,
    Num9 = 0x26,
    Num0 = 0x27,

    // Special keys
    Enter = 0x28,
    Escape = 0x29,
    Backspace = 0x2A,
    Tab = 0x2B,
    Space = 0x2C,
    Minus = 0x2D,
    Equal = 0x2E,
    LeftBracket = 0x2F,
    RightBracket = 0x30,
    Backslash = 0x31,
    Semicolon = 0x33,
    Quote = 0x34,
    Grave = 0x35,
    Comma = 0x36,
    Period = 0x37,
    Slash = 0x38,
    CapsLock = 0x39,

    // Function keys
    F1 = 0x3A,
    F2 = 0x3B,
    F3 = 0x3C,
    F4 = 0x3D,
    F5 = 0x3E,
    F6 = 0x3F,
    F7 = 0x40,
    F8 = 0x41,
    F9 = 0x42,
    F10 = 0x43,
    F11 = 0x44,
    F12 = 0x45,

    // Navigation
    PrintScreen = 0x46,
    ScrollLock = 0x47,
    Pause = 0x48,
    Insert = 0x49,
    Home = 0x4A,
    PageUp = 0x4B,
    Delete = 0x4C,
    End = 0x4D,
    PageDown = 0x4E,
    Right = 0x4F,
    Left = 0x50,
    Down = 0x51,
    Up = 0x52,
}

impl std::str::FromStr for Key {
    type Err = Error;

    fn from_str(s: &str) -> Result<Self> {
        let key = match s.to_lowercase().as_str() {
            "a" => Key::A,
            "b" => Key::B,
            "c" => Key::C,
            "d" => Key::D,
            "e" => Key::E,
            "f" => Key::F,
            "g" => Key::G,
            "h" => Key::H,
            "i" => Key::I,
            "j" => Key::J,
            "k" => Key::K,
            "l" => Key::L,
            "m" => Key::M,
            "n" => Key::N,
            "o" => Key::O,
            "p" => Key::P,
            "q" => Key::Q,
            "r" => Key::R,
            "s" => Key::S,
            "t" => Key::T,
            "u" => Key::U,
            "v" => Key::V,
            "w" => Key::W,
            "x" => Key::X,
            "y" => Key::Y,
            "z" => Key::Z,
            "1" => Key::Num1,
            "2" => Key::Num2,
            "3" => Key::Num3,
            "4" => Key::Num4,
            "5" => Key::Num5,
            "6" => Key::Num6,
            "7" => Key::Num7,
            "8" => Key::Num8,
            "9" => Key::Num9,
            "0" => Key::Num0,
            "enter" | "return" => Key::Enter,
            "escape" | "esc" => Key::Escape,
            "backspace" => Key::Backspace,
            "tab" => Key::Tab,
            "space" | " " => Key::Space,
            "up" => Key::Up,
            "down" => Key::Down,
            "left" => Key::Left,
            "right" => Key::Right,
            "home" => Key::Home,
            "end" => Key::End,
            "pageup" => Key::PageUp,
            "pagedown" => Key::PageDown,
            "delete" => Key::Delete,
            "insert" => Key::Insert,
            "f1" => Key::F1,
            "f2" => Key::F2,
            "f3" => Key::F3,
            "f4" => Key::F4,
            "f5" => Key::F5,
            "f6" => Key::F6,
            "f7" => Key::F7,
            "f8" => Key::F8,
            "f9" => Key::F9,
            "f10" => Key::F10,
            "f11" => Key::F11,
            "f12" => Key::F12,
            _ => return Err(Error::InvalidKey(s.to_string())),
        };
        Ok(key)
    }
}

impl Key {
    /// Parse key from string.
    #[allow(clippy::should_implement_trait)]
    pub fn from_str(s: &str) -> Result<Self> {
        <Self as std::str::FromStr>::from_str(s)
    }
}

/// Virtual keyboard device
pub struct Keyboard {
    backend: Option<Box<dyn HidBackend>>,
    report: KeyboardReport,
    name: String,
    char_map: HashMap<char, (Key, bool)>, // (key, needs_shift)
}

impl Keyboard {
    /// Create a new virtual keyboard
    pub fn new() -> Self {
        Self::with_name("useHID Virtual Keyboard")
    }

    /// Create a new virtual keyboard with custom name
    pub fn with_name(name: &str) -> Self {
        let mut kb = Self {
            backend: None,
            report: KeyboardReport::default(),
            name: name.to_string(),
            char_map: HashMap::new(),
        };
        kb.init_char_map();
        kb
    }

    #[cfg(test)]
    pub(crate) fn with_test_backend(backend: crate::platform::test::RecordingBackend) -> Self {
        let mut keyboard = Self::new();
        keyboard.backend = Some(Box::new(backend));
        keyboard
    }

    fn init_char_map(&mut self) {
        // Lowercase letters
        for c in 'a'..='z' {
            let key = match c {
                'a' => Key::A,
                'b' => Key::B,
                'c' => Key::C,
                'd' => Key::D,
                'e' => Key::E,
                'f' => Key::F,
                'g' => Key::G,
                'h' => Key::H,
                'i' => Key::I,
                'j' => Key::J,
                'k' => Key::K,
                'l' => Key::L,
                'm' => Key::M,
                'n' => Key::N,
                'o' => Key::O,
                'p' => Key::P,
                'q' => Key::Q,
                'r' => Key::R,
                's' => Key::S,
                't' => Key::T,
                'u' => Key::U,
                'v' => Key::V,
                'w' => Key::W,
                'x' => Key::X,
                'y' => Key::Y,
                'z' => Key::Z,
                _ => unreachable!(),
            };
            self.char_map.insert(c, (key, false));
            self.char_map.insert(c.to_ascii_uppercase(), (key, true));
        }

        // Numbers
        let numbers = [
            ('1', Key::Num1),
            ('2', Key::Num2),
            ('3', Key::Num3),
            ('4', Key::Num4),
            ('5', Key::Num5),
            ('6', Key::Num6),
            ('7', Key::Num7),
            ('8', Key::Num8),
            ('9', Key::Num9),
            ('0', Key::Num0),
        ];
        for (c, key) in numbers {
            self.char_map.insert(c, (key, false));
        }

        // Shifted numbers (symbols)
        let shifted = [
            ('!', Key::Num1),
            ('@', Key::Num2),
            ('#', Key::Num3),
            ('$', Key::Num4),
            ('%', Key::Num5),
            ('^', Key::Num6),
            ('&', Key::Num7),
            ('*', Key::Num8),
            ('(', Key::Num9),
            (')', Key::Num0),
        ];
        for (c, key) in shifted {
            self.char_map.insert(c, (key, true));
        }

        // Other characters
        self.char_map.insert(' ', (Key::Space, false));
        self.char_map.insert('\n', (Key::Enter, false));
        self.char_map.insert('\t', (Key::Tab, false));
        self.char_map.insert('-', (Key::Minus, false));
        self.char_map.insert('_', (Key::Minus, true));
        self.char_map.insert('=', (Key::Equal, false));
        self.char_map.insert('+', (Key::Equal, true));
        self.char_map.insert('[', (Key::LeftBracket, false));
        self.char_map.insert('{', (Key::LeftBracket, true));
        self.char_map.insert(']', (Key::RightBracket, false));
        self.char_map.insert('}', (Key::RightBracket, true));
        self.char_map.insert('\\', (Key::Backslash, false));
        self.char_map.insert('|', (Key::Backslash, true));
        self.char_map.insert(';', (Key::Semicolon, false));
        self.char_map.insert(':', (Key::Semicolon, true));
        self.char_map.insert('\'', (Key::Quote, false));
        self.char_map.insert('"', (Key::Quote, true));
        self.char_map.insert('`', (Key::Grave, false));
        self.char_map.insert('~', (Key::Grave, true));
        self.char_map.insert(',', (Key::Comma, false));
        self.char_map.insert('<', (Key::Comma, true));
        self.char_map.insert('.', (Key::Period, false));
        self.char_map.insert('>', (Key::Period, true));
        self.char_map.insert('/', (Key::Slash, false));
        self.char_map.insert('?', (Key::Slash, true));
    }

    /// Press a key
    pub fn press_key(&mut self, key: Key) -> Result<()> {
        let previous = self.report;
        for slot in &mut self.report.keys {
            if *slot == 0 {
                *slot = key as u8;
                break;
            }
        }
        self.send_report().inspect_err(|_| self.report = previous)
    }

    /// Release a key
    pub fn release_key(&mut self, key: Key) -> Result<()> {
        let previous = self.report;
        for slot in &mut self.report.keys {
            if *slot == key as u8 {
                *slot = 0;
                break;
            }
        }
        self.send_report().inspect_err(|_| self.report = previous)
    }

    /// Press modifier(s)
    pub fn press_modifiers(&mut self, mods: Modifiers) -> Result<()> {
        let previous = self.report;
        self.report.modifiers |= mods.bits();
        self.send_report().inspect_err(|_| self.report = previous)
    }

    /// Release modifier(s)
    pub fn release_modifiers(&mut self, mods: Modifiers) -> Result<()> {
        let previous = self.report;
        self.report.modifiers &= !mods.bits();
        self.send_report().inspect_err(|_| self.report = previous)
    }

    /// Tap a key (press and release)
    pub fn tap(&mut self, key: Key) -> Result<()> {
        self.tap_with(key, |duration| {
            std::thread::sleep(duration);
            Ok(())
        })
    }

    pub(crate) fn tap_with<F>(&mut self, key: Key, mut sleep: F) -> Result<()>
    where
        F: FnMut(std::time::Duration) -> Result<()>,
    {
        self.press_key(key)?;
        if let Err(error) = sleep(std::time::Duration::from_millis(10)) {
            let _ = self.release_key(key);
            return Err(error);
        }
        self.release_key(key).inspect_err(|_| {
            let _ = self.release_key(key);
        })
    }

    /// Press key combination (e.g., Ctrl+C)
    pub fn press_combo(&mut self, mods: Modifiers, key: Key) -> Result<()> {
        self.press_combo_with(mods, key, |duration| {
            std::thread::sleep(duration);
            Ok(())
        })
    }

    pub(crate) fn press_combo_with<F>(
        &mut self,
        mods: Modifiers,
        key: Key,
        mut sleep: F,
    ) -> Result<()>
    where
        F: FnMut(std::time::Duration) -> Result<()>,
    {
        self.press_modifiers(mods)?;
        let tap_result = self.tap_with(key, &mut sleep);
        let release_result = self.release_modifiers(mods);

        match (tap_result, release_result) {
            (Err(error), release) => {
                if release.is_err() {
                    let _ = self.release_modifiers(mods);
                }
                Err(error)
            }
            (Ok(()), Err(error)) => {
                let _ = self.release_modifiers(mods);
                Err(error)
            }
            (Ok(()), Ok(())) => Ok(()),
        }
    }

    pub(crate) fn validate_text(&self, text: &str) -> Result<()> {
        for c in text.chars() {
            self.key_for_char(c)?;
        }
        Ok(())
    }

    fn key_for_char(&self, c: char) -> Result<(Key, bool)> {
        self.char_map
            .get(&c)
            .copied()
            .ok_or(Error::UnsupportedCharacter(c))
    }

    /// Type a string
    pub fn type_text(&mut self, text: &str) -> Result<()> {
        self.type_text_with(text, |duration| {
            std::thread::sleep(duration);
            Ok(())
        })
    }

    pub(crate) fn type_text_with<F>(&mut self, text: &str, mut sleep: F) -> Result<()>
    where
        F: FnMut(std::time::Duration) -> Result<()>,
    {
        self.validate_text(text)?;
        for c in text.chars() {
            self.type_char_with(c, &mut sleep)?;
            sleep(std::time::Duration::from_millis(5))?;
        }
        Ok(())
    }

    /// Type a single character
    pub fn type_char(&mut self, c: char) -> Result<()> {
        self.type_char_with(c, |duration| {
            std::thread::sleep(duration);
            Ok(())
        })
    }

    pub(crate) fn type_char_with<F>(&mut self, c: char, mut sleep: F) -> Result<()>
    where
        F: FnMut(std::time::Duration) -> Result<()>,
    {
        let (key, shift) = self.key_for_char(c)?;
        if !shift {
            return self.tap_with(key, sleep);
        }

        self.press_modifiers(Modifiers::SHIFT)?;
        let tap_result = self.tap_with(key, &mut sleep);
        let release_result = self.release_modifiers(Modifiers::SHIFT);
        match (tap_result, release_result) {
            (Err(error), release) => {
                if release.is_err() {
                    let _ = self.release_modifiers(Modifiers::SHIFT);
                }
                Err(error)
            }
            (Ok(()), Err(error)) => {
                let _ = self.release_modifiers(Modifiers::SHIFT);
                Err(error)
            }
            (Ok(()), Ok(())) => Ok(()),
        }
    }

    /// Release all keys
    pub fn release_all(&mut self) -> Result<()> {
        let previous = self.report;
        self.report = KeyboardReport::default();
        self.send_report().inspect_err(|_| self.report = previous)
    }

    fn send_report(&self) -> Result<()> {
        if let Some(backend) = &self.backend {
            let result = backend.send_report(self.report.as_bytes());
            crate::engine::record_hid_submission(&result);
            result
        } else {
            Err(Error::DeviceNotCreated)
        }
    }
}

impl Default for Keyboard {
    fn default() -> Self {
        Self::new()
    }
}

impl Device for Keyboard {
    fn create(&mut self) -> Result<()> {
        if self.backend.is_some() {
            return Err(Error::DeviceAlreadyExists);
        }

        let backend = crate::platform::create_keyboard_backend(&self.name)?;
        self.backend = Some(backend);
        Ok(())
    }

    fn destroy(&mut self) -> Result<()> {
        if self.backend.is_none() {
            return Err(Error::DeviceNotCreated);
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

    fn keyboard_with_backend(backend: RecordingBackend) -> Keyboard {
        let mut keyboard = Keyboard::new();
        keyboard.backend = Some(Box::new(backend));
        keyboard
    }

    fn reports(backend: &RecordingBackend) -> Vec<Vec<u8>> {
        backend.reports.lock().unwrap().clone()
    }

    #[test]
    fn unsupported_character_fails_before_device_creation() {
        let mut keyboard = Keyboard::new();
        assert!(matches!(
            keyboard.type_char('你'),
            Err(Error::UnsupportedCharacter('你'))
        ));
        assert!(matches!(
            keyboard.type_text("A你B"),
            Err(Error::UnsupportedCharacter('你'))
        ));
    }

    #[test]
    fn text_validation_prevents_partial_input() {
        let backend = RecordingBackend::default();
        let mut keyboard = keyboard_with_backend(backend.clone());
        assert!(keyboard.type_text("A你B").is_err());
        assert!(reports(&backend).is_empty());
    }

    #[test]
    fn shifted_characters_release_shift_and_key() {
        let backend = RecordingBackend::default();
        let mut keyboard = keyboard_with_backend(backend.clone());
        keyboard.type_char('A').unwrap();
        let reports = reports(&backend);
        assert_eq!(reports.len(), 4);
        assert_eq!(reports[0][0], Modifiers::SHIFT.bits());
        assert_eq!(reports[1][2], Key::A as u8);
        assert_eq!(reports.last().unwrap()[0], 0);
        assert!(reports.last().unwrap()[2..].iter().all(|key| *key == 0));
    }

    #[test]
    fn combo_releases_modifiers_after_tap_failure() {
        let backend = RecordingBackend::failing(1);
        let mut keyboard = keyboard_with_backend(backend.clone());
        assert!(keyboard.press_combo(Modifiers::CTRL, Key::C).is_err());
        let reports = reports(&backend);
        assert_eq!(reports.len(), 2);
        assert_eq!(reports.last().unwrap()[0], 0);
        assert!(reports.last().unwrap()[2..].iter().all(|key| *key == 0));
        assert_eq!(keyboard.report, KeyboardReport::default());
    }

    #[test]
    fn tap_retries_release_after_transport_failure() {
        let backend = RecordingBackend::failing(1);
        let mut keyboard = keyboard_with_backend(backend.clone());
        assert!(keyboard.tap(Key::A).is_err());
        let reports = reports(&backend);
        assert_eq!(reports.len(), 2);
        assert!(reports.last().unwrap()[2..].iter().all(|key| *key == 0));
        assert_eq!(keyboard.report, KeyboardReport::default());
    }
}
