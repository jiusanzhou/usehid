//! macOS CGEvent fallback backend
//!
//! Uses CGEvent API for input simulation when IOHIDUserDevice is not available.
//! This requires Accessibility permissions instead of entitlements.

use super::HidBackend;
use crate::error::{Error, Result};
use std::cell::UnsafeCell;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventCreateMouseEvent(
        source: *const std::ffi::c_void,
        mouseType: u32,
        mouseCursorPosition: CGPoint,
        mouseButton: u32,
    ) -> *mut std::ffi::c_void;

    fn CGEventCreateKeyboardEvent(
        source: *const std::ffi::c_void,
        virtualKey: u16,
        keyDown: bool,
    ) -> *mut std::ffi::c_void;

    fn CGEventCreateScrollWheelEvent(
        source: *const std::ffi::c_void,
        units: u32,
        wheelCount: u32,
        wheel1: i32,
    ) -> *mut std::ffi::c_void;

    fn CGEventPost(tap: u32, event: *mut std::ffi::c_void);
    fn CFRelease(cf: *const std::ffi::c_void);
    fn CGEventSetFlags(event: *mut std::ffi::c_void, flags: u64);
    fn CGEventKeyboardSetUnicodeString(
        event: *mut std::ffi::c_void,
        length: usize,
        string: *const u16,
    );
    fn CGEventGetLocation(event: *mut std::ffi::c_void) -> CGPoint;
    fn CGEventCreate(source: *const std::ffi::c_void) -> *mut std::ffi::c_void;
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
struct CGPoint {
    x: f64,
    y: f64,
}

// CGEventType
const K_CG_EVENT_LEFT_MOUSE_DOWN: u32 = 1;
const K_CG_EVENT_LEFT_MOUSE_UP: u32 = 2;
const K_CG_EVENT_RIGHT_MOUSE_DOWN: u32 = 3;
const K_CG_EVENT_RIGHT_MOUSE_UP: u32 = 4;
const K_CG_EVENT_MOUSE_MOVED: u32 = 5;
const K_CG_EVENT_OTHER_MOUSE_DOWN: u32 = 25;
const K_CG_EVENT_OTHER_MOUSE_UP: u32 = 26;

// CGMouseButton
const K_CG_MOUSE_BUTTON_LEFT: u32 = 0;
const K_CG_MOUSE_BUTTON_RIGHT: u32 = 1;
const K_CG_MOUSE_BUTTON_CENTER: u32 = 2;

// CGEventTapLocation
const K_CG_HID_EVENT_TAP: u32 = 0;

// Scroll units
const K_CG_SCROLL_EVENT_UNIT_LINE: u32 = 1;

// CGEventFlags
const K_CG_EVENT_FLAG_MASK_SHIFT: u64 = 0x00020000;
const K_CG_EVENT_FLAG_MASK_CONTROL: u64 = 0x00040000;
const K_CG_EVENT_FLAG_MASK_ALTERNATE: u64 = 0x00080000;
const K_CG_EVENT_FLAG_MASK_COMMAND: u64 = 0x00100000;

/// Internal state for mouse backend
struct MouseState {
    current_pos: CGPoint,
    buttons: u8,
}

/// CGEvent-based mouse backend
pub struct CGEventMouseBackend {
    state: UnsafeCell<MouseState>,
}

unsafe impl Send for CGEventMouseBackend {}
unsafe impl Sync for CGEventMouseBackend {}

impl CGEventMouseBackend {
    pub fn new() -> Result<Self> {
        // Get current mouse position
        let pos = unsafe {
            let event = CGEventCreate(std::ptr::null());
            if event.is_null() {
                return Err(Error::CreateFailed("Failed to create CGEvent".into()));
            }
            let pos = CGEventGetLocation(event);
            CFRelease(event as *const std::ffi::c_void);
            pos
        };

        Ok(Self {
            state: UnsafeCell::new(MouseState {
                current_pos: pos,
                buttons: 0,
            }),
        })
    }

    fn post_mouse_event(&self, event_type: u32, button: u32, pos: CGPoint) -> Result<()> {
        unsafe {
            let event = CGEventCreateMouseEvent(std::ptr::null(), event_type, pos, button);
            if event.is_null() {
                return Err(Error::SendFailed("Failed to create mouse event".into()));
            }
            CGEventPost(K_CG_HID_EVENT_TAP, event);
            CFRelease(event as *const std::ffi::c_void);
        }
        Ok(())
    }
}

impl HidBackend for CGEventMouseBackend {
    fn backend_name(&self) -> &'static str {
        "cgevent"
    }

    fn send_report(&self, report: &[u8]) -> Result<()> {
        if report.len() < 4 {
            return Err(Error::SendFailed("Invalid mouse report".into()));
        }

        let buttons = report[0];
        let dx = report[1] as i8;
        let dy = report[2] as i8;
        let wheel = report[3] as i8;

        // SAFETY: We're single-threaded in practice for HID operations
        let state = unsafe { &mut *self.state.get() };

        // Absolute movement is owned by `screen`, so this backend's cached
        // position may be stale by the next button report. Read the current
        // location for every report before applying a relative delta.
        let event = unsafe { CGEventCreate(std::ptr::null()) };
        if event.is_null() {
            return Err(Error::SendFailed(
                "Failed to query cursor before mouse event".into(),
            ));
        }
        state.current_pos = unsafe { CGEventGetLocation(event) };
        unsafe { CFRelease(event as *const std::ffi::c_void) };
        state.current_pos.x += dx as f64;
        state.current_pos.y += dy as f64;

        let pos = state.current_pos;

        // Move mouse
        if dx != 0 || dy != 0 {
            self.post_mouse_event(K_CG_EVENT_MOUSE_MOVED, K_CG_MOUSE_BUTTON_LEFT, pos)?;
        }

        // Handle button changes
        let old_buttons = state.buttons;
        state.buttons = buttons;

        // Left button
        if (buttons & 0x01) != 0 && (old_buttons & 0x01) == 0 {
            self.post_mouse_event(K_CG_EVENT_LEFT_MOUSE_DOWN, K_CG_MOUSE_BUTTON_LEFT, pos)?;
        } else if (buttons & 0x01) == 0 && (old_buttons & 0x01) != 0 {
            self.post_mouse_event(K_CG_EVENT_LEFT_MOUSE_UP, K_CG_MOUSE_BUTTON_LEFT, pos)?;
        }

        // Right button
        if (buttons & 0x02) != 0 && (old_buttons & 0x02) == 0 {
            self.post_mouse_event(K_CG_EVENT_RIGHT_MOUSE_DOWN, K_CG_MOUSE_BUTTON_RIGHT, pos)?;
        } else if (buttons & 0x02) == 0 && (old_buttons & 0x02) != 0 {
            self.post_mouse_event(K_CG_EVENT_RIGHT_MOUSE_UP, K_CG_MOUSE_BUTTON_RIGHT, pos)?;
        }

        // Middle button
        if (buttons & 0x04) != 0 && (old_buttons & 0x04) == 0 {
            self.post_mouse_event(K_CG_EVENT_OTHER_MOUSE_DOWN, K_CG_MOUSE_BUTTON_CENTER, pos)?;
        } else if (buttons & 0x04) == 0 && (old_buttons & 0x04) != 0 {
            self.post_mouse_event(K_CG_EVENT_OTHER_MOUSE_UP, K_CG_MOUSE_BUTTON_CENTER, pos)?;
        }

        // Scroll wheel
        if wheel != 0 {
            unsafe {
                let event = CGEventCreateScrollWheelEvent(
                    std::ptr::null(),
                    K_CG_SCROLL_EVENT_UNIT_LINE,
                    1,
                    wheel as i32,
                );
                if !event.is_null() {
                    CGEventPost(K_CG_HID_EVENT_TAP, event);
                    CFRelease(event as *const std::ffi::c_void);
                }
            }
        }

        Ok(())
    }

    fn destroy(self: Box<Self>) -> Result<()> {
        Ok(())
    }
}

// USB HID modifier bit to macOS virtual keycode: left/right Control, Shift,
// Option, and Command.
const MODIFIER_VIRTUAL_KEYS: [u16; 8] = [0x3B, 0x38, 0x3A, 0x37, 0x3E, 0x3C, 0x3D, 0x36];

#[derive(Debug, PartialEq, Eq)]
struct KeyboardTransition {
    virtual_key: u16,
    key_down: bool,
    flags: u64,
    text: Option<u16>,
}

struct KeyboardState {
    report: [u8; 8],
}

/// CGEvent-based keyboard backend
pub struct CGEventKeyboardBackend {
    state: UnsafeCell<KeyboardState>,
}

unsafe impl Send for CGEventKeyboardBackend {}
unsafe impl Sync for CGEventKeyboardBackend {}

impl CGEventKeyboardBackend {
    pub fn new() -> Result<Self> {
        Ok(Self {
            state: UnsafeCell::new(KeyboardState { report: [0; 8] }),
        })
    }

    fn get_flags(modifiers: u8) -> u64 {
        let mut flags = 0u64;
        if modifiers & 0x01 != 0 || modifiers & 0x10 != 0 {
            flags |= K_CG_EVENT_FLAG_MASK_CONTROL;
        }
        if modifiers & 0x02 != 0 || modifiers & 0x20 != 0 {
            flags |= K_CG_EVENT_FLAG_MASK_SHIFT;
        }
        if modifiers & 0x04 != 0 || modifiers & 0x40 != 0 {
            flags |= K_CG_EVENT_FLAG_MASK_ALTERNATE;
        }
        if modifiers & 0x08 != 0 || modifiers & 0x80 != 0 {
            flags |= K_CG_EVENT_FLAG_MASK_COMMAND;
        }
        flags
    }

    // Convert USB HID keycode to macOS virtual keycode
    fn hid_to_virtual_key(hid: u8) -> Option<u16> {
        Some(match hid {
            0x04 => 0x00, // A
            0x05 => 0x0B, // B
            0x06 => 0x08, // C
            0x07 => 0x02, // D
            0x08 => 0x0E, // E
            0x09 => 0x03, // F
            0x0A => 0x05, // G
            0x0B => 0x04, // H
            0x0C => 0x22, // I
            0x0D => 0x26, // J
            0x0E => 0x28, // K
            0x0F => 0x25, // L
            0x10 => 0x2E, // M
            0x11 => 0x2D, // N
            0x12 => 0x1F, // O
            0x13 => 0x23, // P
            0x14 => 0x0C, // Q
            0x15 => 0x0F, // R
            0x16 => 0x01, // S
            0x17 => 0x11, // T
            0x18 => 0x20, // U
            0x19 => 0x09, // V
            0x1A => 0x0D, // W
            0x1B => 0x07, // X
            0x1C => 0x10, // Y
            0x1D => 0x06, // Z
            0x1E => 0x12, // 1
            0x1F => 0x13, // 2
            0x20 => 0x14, // 3
            0x21 => 0x15, // 4
            0x22 => 0x17, // 5
            0x23 => 0x16, // 6
            0x24 => 0x1A, // 7
            0x25 => 0x1C, // 8
            0x26 => 0x19, // 9
            0x27 => 0x1D, // 0
            0x28 => 0x24, // Enter
            0x29 => 0x35, // Escape
            0x2A => 0x33, // Backspace
            0x2B => 0x30, // Tab
            0x2C => 0x31, // Space
            0x2D => 0x1B, // Minus
            0x2E => 0x18, // Equal
            0x2F => 0x21, // Left Bracket
            0x30 => 0x1E, // Right Bracket
            0x31 => 0x2A, // Backslash
            0x33 => 0x29, // Semicolon
            0x34 => 0x27, // Quote
            0x35 => 0x32, // Grave
            0x36 => 0x2B, // Comma
            0x37 => 0x2F, // Period
            0x38 => 0x2C, // Slash
            0x4F => 0x7C, // Right Arrow
            0x50 => 0x7B, // Left Arrow
            0x51 => 0x7D, // Down Arrow
            0x52 => 0x7E, // Up Arrow
            _ => return None,
        })
    }

    fn text_for_key(virtual_key: u16, flags: u64, key_down: bool) -> Option<u16> {
        if !key_down
            || flags
                & (K_CG_EVENT_FLAG_MASK_CONTROL
                    | K_CG_EVENT_FLAG_MASK_ALTERNATE
                    | K_CG_EVENT_FLAG_MASK_COMMAND)
                != 0
        {
            return None;
        }
        let shifted = flags & K_CG_EVENT_FLAG_MASK_SHIFT != 0;
        let character = match virtual_key {
            0x00 => {
                if shifted {
                    'A'
                } else {
                    'a'
                }
            }
            0x0B => {
                if shifted {
                    'B'
                } else {
                    'b'
                }
            }
            0x08 => {
                if shifted {
                    'C'
                } else {
                    'c'
                }
            }
            0x02 => {
                if shifted {
                    'D'
                } else {
                    'd'
                }
            }
            0x0E => {
                if shifted {
                    'E'
                } else {
                    'e'
                }
            }
            0x03 => {
                if shifted {
                    'F'
                } else {
                    'f'
                }
            }
            0x05 => {
                if shifted {
                    'G'
                } else {
                    'g'
                }
            }
            0x04 => {
                if shifted {
                    'H'
                } else {
                    'h'
                }
            }
            0x22 => {
                if shifted {
                    'I'
                } else {
                    'i'
                }
            }
            0x26 => {
                if shifted {
                    'J'
                } else {
                    'j'
                }
            }
            0x28 => {
                if shifted {
                    'K'
                } else {
                    'k'
                }
            }
            0x25 => {
                if shifted {
                    'L'
                } else {
                    'l'
                }
            }
            0x2E => {
                if shifted {
                    'M'
                } else {
                    'm'
                }
            }
            0x2D => {
                if shifted {
                    'N'
                } else {
                    'n'
                }
            }
            0x1F => {
                if shifted {
                    'O'
                } else {
                    'o'
                }
            }
            0x23 => {
                if shifted {
                    'P'
                } else {
                    'p'
                }
            }
            0x0C => {
                if shifted {
                    'Q'
                } else {
                    'q'
                }
            }
            0x0F => {
                if shifted {
                    'R'
                } else {
                    'r'
                }
            }
            0x01 => {
                if shifted {
                    'S'
                } else {
                    's'
                }
            }
            0x11 => {
                if shifted {
                    'T'
                } else {
                    't'
                }
            }
            0x20 => {
                if shifted {
                    'U'
                } else {
                    'u'
                }
            }
            0x09 => {
                if shifted {
                    'V'
                } else {
                    'v'
                }
            }
            0x0D => {
                if shifted {
                    'W'
                } else {
                    'w'
                }
            }
            0x07 => {
                if shifted {
                    'X'
                } else {
                    'x'
                }
            }
            0x10 => {
                if shifted {
                    'Y'
                } else {
                    'y'
                }
            }
            0x06 => {
                if shifted {
                    'Z'
                } else {
                    'z'
                }
            }
            0x12 => {
                if shifted {
                    '!'
                } else {
                    '1'
                }
            }
            0x13 => {
                if shifted {
                    '@'
                } else {
                    '2'
                }
            }
            0x14 => {
                if shifted {
                    '#'
                } else {
                    '3'
                }
            }
            0x15 => {
                if shifted {
                    '$'
                } else {
                    '4'
                }
            }
            0x17 => {
                if shifted {
                    '%'
                } else {
                    '5'
                }
            }
            0x16 => {
                if shifted {
                    '^'
                } else {
                    '6'
                }
            }
            0x1A => {
                if shifted {
                    '&'
                } else {
                    '7'
                }
            }
            0x1C => {
                if shifted {
                    '*'
                } else {
                    '8'
                }
            }
            0x19 => {
                if shifted {
                    '('
                } else {
                    '9'
                }
            }
            0x1D => {
                if shifted {
                    ')'
                } else {
                    '0'
                }
            }
            0x24 => '\n',
            0x30 => '\t',
            0x31 => ' ',
            0x1B => {
                if shifted {
                    '_'
                } else {
                    '-'
                }
            }
            0x18 => {
                if shifted {
                    '+'
                } else {
                    '='
                }
            }
            0x21 => {
                if shifted {
                    '{'
                } else {
                    '['
                }
            }
            0x1E => {
                if shifted {
                    '}'
                } else {
                    ']'
                }
            }
            0x2A => {
                if shifted {
                    '|'
                } else {
                    '\\'
                }
            }
            0x29 => {
                if shifted {
                    ':'
                } else {
                    ';'
                }
            }
            0x27 => {
                if shifted {
                    '"'
                } else {
                    '\''
                }
            }
            0x32 => {
                if shifted {
                    '~'
                } else {
                    '`'
                }
            }
            0x2B => {
                if shifted {
                    '<'
                } else {
                    ','
                }
            }
            0x2F => {
                if shifted {
                    '>'
                } else {
                    '.'
                }
            }
            0x2C => {
                if shifted {
                    '?'
                } else {
                    '/'
                }
            }
            _ => return None,
        };
        Some(character as u16)
    }

    fn transition(virtual_key: u16, key_down: bool, flags: u64) -> KeyboardTransition {
        KeyboardTransition {
            virtual_key,
            key_down,
            flags,
            text: Self::text_for_key(virtual_key, flags, key_down),
        }
    }

    fn keyboard_transitions(previous: &[u8; 8], next: &[u8; 8]) -> Vec<KeyboardTransition> {
        let mut transitions = Vec::new();
        let previous_flags = Self::get_flags(previous[0]);

        // Release keys before changing modifiers so their key-up events retain
        // the modifier state in which they were pressed.
        for &key in &previous[2..8] {
            if key != 0 && !next[2..8].contains(&key) {
                if let Some(virtual_key) = Self::hid_to_virtual_key(key) {
                    transitions.push(Self::transition(virtual_key, false, previous_flags));
                }
            }
        }

        let mut event_modifiers = previous[0];

        for (bit, &virtual_key) in MODIFIER_VIRTUAL_KEYS.iter().enumerate() {
            let mask = 1u8 << bit;
            if previous[0] & mask != 0 && next[0] & mask == 0 {
                event_modifiers &= !mask;
                transitions.push(Self::transition(
                    virtual_key,
                    false,
                    Self::get_flags(event_modifiers),
                ));
            }
        }

        for (bit, &virtual_key) in MODIFIER_VIRTUAL_KEYS.iter().enumerate() {
            let mask = 1u8 << bit;
            if previous[0] & mask == 0 && next[0] & mask != 0 {
                event_modifiers |= mask;
                transitions.push(Self::transition(
                    virtual_key,
                    true,
                    Self::get_flags(event_modifiers),
                ));
            }
        }

        let next_flags = Self::get_flags(next[0]);
        for &key in &next[2..8] {
            if key != 0 && !previous[2..8].contains(&key) {
                if let Some(virtual_key) = Self::hid_to_virtual_key(key) {
                    transitions.push(Self::transition(virtual_key, true, next_flags));
                }
            }
        }

        transitions
    }

    fn post_key_event(transition: &KeyboardTransition) -> Result<()> {
        unsafe {
            let event = CGEventCreateKeyboardEvent(
                std::ptr::null(),
                transition.virtual_key,
                transition.key_down,
            );
            if event.is_null() {
                return Err(Error::SendFailed("Failed to create keyboard event".into()));
            }
            CGEventSetFlags(event, transition.flags);
            if let Some(text) = transition.text {
                CGEventKeyboardSetUnicodeString(event, 1, &text);
            }
            CGEventPost(K_CG_HID_EVENT_TAP, event);
            CFRelease(event as *const std::ffi::c_void);
        }
        Ok(())
    }
}

impl HidBackend for CGEventKeyboardBackend {
    fn backend_name(&self) -> &'static str {
        "cgevent"
    }

    fn send_report(&self, report: &[u8]) -> Result<()> {
        if report.len() < 8 {
            return Err(Error::SendFailed("Invalid keyboard report".into()));
        }

        let mut next = [0u8; 8];
        next.copy_from_slice(&report[..8]);

        let transitions = {
            // SAFETY: HID operations are single-threaded, and this reference
            // does not escape the scoped transition computation.
            let state = unsafe { &*self.state.get() };
            Self::keyboard_transitions(&state.report, &next)
        };

        for transition in transitions {
            Self::post_key_event(&transition)?;
        }

        {
            // SAFETY: HID operations are single-threaded, no other state
            // reference is live, and this reference does not escape the block.
            let state = unsafe { &mut *self.state.get() };
            state.report = next;
        }

        Ok(())
    }

    fn destroy(self: Box<Self>) -> Result<()> {
        // Destruction is best-effort: a zero report releases every held key and
        // modifier without turning a cleanup failure into a new public error.
        let _ = self.send_report(&[0; 8]);
        Ok(())
    }
}

pub fn create_cgevent_mouse_backend() -> Result<Box<dyn HidBackend>> {
    Ok(Box::new(CGEventMouseBackend::new()?))
}

pub fn create_cgevent_keyboard_backend() -> Result<Box<dyn HidBackend>> {
    Ok(Box::new(CGEventKeyboardBackend::new()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report(modifiers: u8, keys: &[u8]) -> [u8; 8] {
        assert!(keys.len() <= 6);
        let mut report = [0u8; 8];
        report[0] = modifiers;
        report[2..2 + keys.len()].copy_from_slice(keys);
        report
    }

    fn transition(virtual_key: u16, key_down: bool, flags: u64) -> KeyboardTransition {
        CGEventKeyboardBackend::transition(virtual_key, key_down, flags)
    }

    #[test]
    fn key_down_sets_text_but_key_up_and_shortcuts_do_not() {
        assert_eq!(
            CGEventKeyboardBackend::text_for_key(0x1B, 0, true),
            Some('-' as u16)
        );
        assert_eq!(
            CGEventKeyboardBackend::text_for_key(0x1B, K_CG_EVENT_FLAG_MASK_SHIFT, true),
            Some('_' as u16)
        );
        assert_eq!(
            CGEventKeyboardBackend::text_for_key(0x00, K_CG_EVENT_FLAG_MASK_SHIFT, true),
            Some('A' as u16)
        );
        assert_eq!(
            CGEventKeyboardBackend::text_for_key(0x00, K_CG_EVENT_FLAG_MASK_CONTROL, true),
            None
        );
        assert_eq!(CGEventKeyboardBackend::text_for_key(0x1B, 0, false), None);
    }

    #[test]
    fn key_down_and_key_up_emit_only_their_transition() {
        let released = report(0, &[]);
        let pressed = report(0, &[0x04]);

        assert_eq!(
            CGEventKeyboardBackend::keyboard_transitions(&released, &pressed),
            vec![transition(0x00, true, 0)]
        );
        assert_eq!(
            CGEventKeyboardBackend::keyboard_transitions(&pressed, &released),
            vec![transition(0x00, false, 0)]
        );
    }

    #[test]
    fn repeated_identical_report_emits_no_transitions() {
        let previous = report(0x21, &[0x04, 0x05]);

        assert!(CGEventKeyboardBackend::keyboard_transitions(&previous, &previous).is_empty());
    }

    #[test]
    fn rollover_releases_and_presses_only_changed_keys() {
        let previous = report(0, &[0x04, 0x05]);
        let next = report(0, &[0x05, 0x06]);

        assert_eq!(
            CGEventKeyboardBackend::keyboard_transitions(&previous, &next),
            vec![transition(0x00, false, 0), transition(0x08, true, 0)]
        );
    }

    #[test]
    fn modifier_transitions_cover_both_sides_and_precede_new_keys() {
        let previous = report(0, &[]);
        let next = report(0xFF, &[0x04]);
        let transitions = CGEventKeyboardBackend::keyboard_transitions(&previous, &next);

        assert_eq!(transitions.len(), 9);
        assert_eq!(
            transitions[..8]
                .iter()
                .map(|event| event.virtual_key)
                .collect::<Vec<_>>(),
            MODIFIER_VIRTUAL_KEYS
        );
        assert!(transitions[..8].iter().all(|event| event.key_down));
        assert_eq!(
            transitions[8],
            transition(
                0x00,
                true,
                K_CG_EVENT_FLAG_MASK_CONTROL
                    | K_CG_EVENT_FLAG_MASK_SHIFT
                    | K_CG_EVENT_FLAG_MASK_ALTERNATE
                    | K_CG_EVENT_FLAG_MASK_COMMAND
            )
        );
    }

    #[test]
    fn zero_report_releases_held_keys_then_modifiers() {
        let previous = report(0x03, &[0x04, 0x05]);
        let released = report(0, &[]);
        let control_and_shift = K_CG_EVENT_FLAG_MASK_CONTROL | K_CG_EVENT_FLAG_MASK_SHIFT;

        assert_eq!(
            CGEventKeyboardBackend::keyboard_transitions(&previous, &released),
            vec![
                transition(0x00, false, control_and_shift),
                transition(0x0B, false, control_and_shift),
                transition(0x3B, false, K_CG_EVENT_FLAG_MASK_SHIFT),
                transition(0x38, false, 0),
            ]
        );
    }
}
