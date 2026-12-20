//! useHID - Cross-platform virtual HID device library
//!
//! This library provides a unified API for creating virtual HID devices
//! (mouse, keyboard, gamepad) across macOS, Linux, and Windows.

pub mod accessibility;
pub mod agent;
mod agent_wire;
mod condition;
mod engine;
pub mod error;
pub mod failsafe;
pub mod gamepad;
pub mod geometry;
pub mod hid;
pub mod keyboard;
pub mod mouse;
pub mod platform;
pub mod screen;
pub mod screenshot;
pub mod session;
mod target;
pub mod template;
pub mod tween;
pub mod window;

#[cfg(target_os = "windows")]
mod windows_dpi;

pub use accessibility::{find_ui_element, get_ui_tree, Bounds, UIElement};
pub use agent::AgentHID;
pub use error::{Error, Result};
pub use failsafe::{
    check_failsafe, check_failsafe_default, is_failsafe_enabled, is_failsafe_triggered,
    reset_failsafe, set_failsafe_enabled, FailsafeConfig, FailsafeCorner, FailsafeError,
    FailsafeGuard,
};
pub use gamepad::{Gamepad, GamepadButton};
pub use geometry::{Capture, CaptureMetadata, DisplayInfo, LogicalRect};
pub use keyboard::{Key, Keyboard, Modifiers};
pub use mouse::{Mouse, MouseButton};
pub use screen::{displays, move_to, position, size, Position, ScreenSize};
pub use screenshot::{capture, capture_region, screenshot, screenshot_region};
pub use session::{
    AgentSession, CancelJobOutcome, CancelJobStatus, EventCursor, JobId, JobSnapshot, JobStatus,
    SessionConfig, SessionError, SessionEvent, SessionEventKind,
};
pub use template::{
    find_template, find_template_png, GrayImage, LogicalTemplateMatch, TemplateMatch,
};
pub use tween::{Tween, TweenAnimation};
pub use window::{
    close_window, focus_window, list_windows, maximize_window, minimize_window, move_window,
    resize_window, WindowBounds, WindowInfo, WindowTarget,
};

/// Device trait for all virtual HID devices
pub trait Device {
    /// Create and register the virtual device
    fn create(&mut self) -> Result<()>;

    /// Destroy and unregister the virtual device
    fn destroy(&mut self) -> Result<()>;

    /// Check if device is created
    fn is_created(&self) -> bool;
}
