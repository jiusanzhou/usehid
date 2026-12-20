//! Agent-friendly HID interface
//!
//! JSON-based interface for LLM agents to control HID devices.

use crate::accessibility::UIElement;
use crate::condition::{poll_condition, poll_until, PollOutcome, Probe};
use crate::error::{Error, Result};
use crate::tween::Tween;
use crate::window::{WindowInfo, WindowTarget};
use crate::{Device, Gamepad, GamepadButton, Key, Keyboard, Modifiers, Mouse, MouseButton};
use serde::{Deserialize, Serialize};

/// Action types for agent interface
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum AgentAction {
    // Screen/Query actions
    Size,
    Position,

    // Failsafe actions
    FailsafeEnable,
    FailsafeDisable,
    FailsafeStatus,
    FailsafeReset,

    // Mouse actions
    MouseMove {
        x: i32,
        y: i32,
        #[serde(default)]
        duration: Option<u64>, // milliseconds
        #[serde(default)]
        tween: Option<String>,
    },
    MouseMoveTo {
        x: i32,
        y: i32,
        #[serde(default)]
        duration: Option<u64>,
        #[serde(default)]
        tween: Option<String>,
    },
    MouseClick {
        button: Option<String>,
    },
    MouseDoubleClick {
        button: Option<String>,
    },
    MouseDown {
        button: Option<String>,
    },
    MouseUp {
        button: Option<String>,
    },
    MouseScroll {
        delta: i8,
    },
    MouseDrag {
        x: i32,
        y: i32,
        button: Option<String>,
        #[serde(default)]
        duration: Option<u64>,
        #[serde(default)]
        tween: Option<String>,
    },
    MouseDragTo {
        x: i32,
        y: i32,
        button: Option<String>,
        #[serde(default)]
        duration: Option<u64>,
        #[serde(default)]
        tween: Option<String>,
    },

    // Keyboard actions
    Type {
        text: String,
        #[serde(default)]
        interval: Option<u64>, // milliseconds between keystrokes
    },
    KeyPress {
        key: String,
    },
    KeyDown {
        key: String,
    },
    KeyUp {
        key: String,
    },
    KeyCombo {
        modifiers: Vec<String>,
        key: String,
    },

    // Gamepad actions
    GamepadPress {
        button: String,
    },
    GamepadRelease {
        button: String,
    },
    GamepadLeftStick {
        x: u8,
        y: u8,
    },
    GamepadRightStick {
        x: u8,
        y: u8,
    },
    GamepadTriggers {
        left: u8,
        right: u8,
    },

    // Screenshot actions
    Screenshot,
    ScreenshotRegion {
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    },

    // Accessibility actions
    GetUiTree {
        #[serde(default)]
        depth: Option<u32>,
        #[serde(default)]
        app: Option<String>,
    },
    FindUiElement {
        #[serde(default)]
        role: Option<String>,
        #[serde(default)]
        title: Option<String>,
    },
}

/// Stable error codes returned by the Agent v1 API.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentErrorCode {
    InvalidJson,
    InvalidParams,
    UnsupportedAction,
    UnsupportedPlatform,
    UnsupportedCharacter,
    FailsafeTriggered,
    PermissionDenied,
    TargetNotFound,
    TargetStale,
    Cancelled,
    Busy,
    VerificationFailed,
    BackendError,
    Timeout,
}

impl AgentErrorCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::InvalidJson => "invalid_json",
            Self::InvalidParams => "invalid_params",
            Self::UnsupportedAction => "unsupported_action",
            Self::UnsupportedPlatform => "unsupported_platform",
            Self::UnsupportedCharacter => "unsupported_character",
            Self::FailsafeTriggered => "failsafe_triggered",
            Self::PermissionDenied => "permission_denied",
            Self::TargetNotFound => "target_not_found",
            Self::TargetStale => "target_stale",
            Self::Cancelled => "cancelled",
            Self::Busy => "busy",
            Self::VerificationFailed => "verification_failed",
            Self::BackendError => "backend_error",
            Self::Timeout => "timeout",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum AgentDiagnostics {
    Match(crate::template::MatchDiagnostics),
    Wait(WaitDiagnostics),
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct WaitDiagnostics {
    pub attempts: u64,
    pub elapsed_ms: u64,
}

/// Result of an agent action.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct AgentResult {
    pub success: bool,
    pub error: Option<AgentErrorCode>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub triggered: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tree: Option<UIElement>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub elements: Option<Vec<UIElement>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub windows: Option<Vec<WindowInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub displays: Option<Vec<crate::geometry::DisplayInfo>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capture: Option<crate::geometry::CaptureMetadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub found: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub matches: Option<Vec<crate::template::LogicalScaledTemplateMatch>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diagnostics: Option<AgentDiagnostics>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub valid: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub capabilities: Option<crate::engine::EngineCapabilities>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub preflight: Option<crate::engine::PreflightResult>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub snapshot: Option<crate::engine::StateSnapshot>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub receipt: Option<crate::engine::ActionReceipt>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cancel: Option<crate::engine::CancelOutcome>,
}

impl AgentResult {
    fn ok() -> Self {
        Self {
            success: true,
            ..Self::default()
        }
    }

    pub(crate) fn err(code: AgentErrorCode, message: impl Into<String>) -> Self {
        Self {
            error: Some(code),
            message: Some(message.into()),
            ..Self::default()
        }
    }

    pub(crate) fn from_error(error: impl Into<Error>) -> Self {
        let error = error.into();
        let code = match error {
            Error::InvalidAction(_) | Error::InvalidKey(_) => AgentErrorCode::InvalidParams,
            Error::PlatformNotSupported(_) => AgentErrorCode::UnsupportedPlatform,
            Error::UnsupportedCharacter(_) => AgentErrorCode::UnsupportedCharacter,
            Error::FailsafeTriggered(_) => AgentErrorCode::FailsafeTriggered,
            Error::PermissionDenied(_) => AgentErrorCode::PermissionDenied,
            Error::TargetNotFound(_) => AgentErrorCode::TargetNotFound,
            Error::TargetStale(_) => AgentErrorCode::TargetStale,
            Error::Cancelled(_) => AgentErrorCode::Cancelled,
            Error::Busy(_) => AgentErrorCode::Busy,
            Error::VerificationFailed(_) => AgentErrorCode::VerificationFailed,
            _ => AgentErrorCode::BackendError,
        };
        Self::err(code, error.to_string())
    }

    fn with_position(x: i32, y: i32) -> Self {
        Self {
            x: Some(x),
            y: Some(y),
            ..Self::ok()
        }
    }

    fn with_size(width: u32, height: u32) -> Self {
        Self {
            width: Some(width),
            height: Some(height),
            ..Self::ok()
        }
    }

    fn with_failsafe_status(enabled: bool, triggered: bool) -> Self {
        Self {
            enabled: Some(enabled),
            triggered: Some(triggered),
            ..Self::ok()
        }
    }

    fn with_data(data: String) -> Self {
        Self {
            data: Some(data),
            ..Self::ok()
        }
    }

    fn with_tree(tree: UIElement) -> Self {
        Self {
            tree: Some(tree),
            ..Self::ok()
        }
    }

    fn with_elements(elements: Vec<UIElement>) -> Self {
        Self {
            elements: Some(elements),
            ..Self::ok()
        }
    }

    fn with_windows(windows: Vec<WindowInfo>) -> Self {
        Self {
            windows: Some(windows),
            ..Self::ok()
        }
    }

    fn with_displays(displays: Vec<crate::geometry::DisplayInfo>) -> Self {
        Self {
            displays: Some(displays),
            ..Self::ok()
        }
    }

    fn with_image_matches(
        matches: Vec<crate::template::LogicalScaledTemplateMatch>,
        include_matches: bool,
    ) -> Self {
        let mut result = match matches.first() {
            Some(best) => Self {
                found: Some(true),
                x: Some(best.x),
                y: Some(best.y),
                width: Some(best.width),
                height: Some(best.height),
                score: Some(best.score),
                ..Self::ok()
            },
            None => Self {
                found: Some(false),
                ..Self::ok()
            },
        };
        if include_matches {
            result.matches = Some(matches);
        }
        result
    }
}

fn checked_target(current: i32, delta: i32) -> Result<i32> {
    i32::try_from(i64::from(current) + i64::from(delta)).map_err(|_| {
        Error::InvalidAction("Relative movement target is outside the coordinate range".into())
    })
}

fn checked_delta(target: i32, current: i32) -> Result<i32> {
    i32::try_from(i64::from(target) - i64::from(current)).map_err(|_| {
        Error::InvalidAction("Drag distance is outside the supported coordinate range".into())
    })
}

fn execute_animation_frames<M, C, S>(
    positions: &[(i32, i32)],
    frame_delay: std::time::Duration,
    mut move_fn: M,
    mut check_fn: C,
    mut sleep_fn: S,
) -> Result<()>
where
    M: FnMut(i32, i32) -> Result<()>,
    C: FnMut() -> Result<()>,
    S: FnMut(std::time::Duration) -> Result<()>,
{
    for (index, &(x, y)) in positions.iter().enumerate() {
        check_fn()?;
        move_fn(x, y)?;
        check_fn()?;
        if index + 1 < positions.len() {
            sleep_fn(frame_delay)?;
        }
    }
    Ok(())
}

fn select_window(windows: Vec<WindowInfo>, target: &WindowTarget) -> Result<Option<WindowInfo>> {
    let mut matches = windows.into_iter().filter(|window| {
        if let Some(id) = &target.id {
            &window.id == id
        } else if let Some(title) = &target.title {
            &window.title == title
        } else {
            false
        }
    });
    let first = matches.next();
    if matches.next().is_some() {
        return Err(Error::InvalidAction(
            "Window selector is ambiguous; use a native window ID".into(),
        ));
    }
    Ok(first)
}

struct NativeObservationProvider;

impl crate::engine::ObservationProvider for NativeObservationProvider {
    fn displays(&mut self) -> Result<Vec<crate::geometry::DisplayInfo>> {
        crate::screen::displays()
    }

    fn windows(&mut self) -> Result<Vec<WindowInfo>> {
        crate::window::list_windows()
    }

    fn cursor(&mut self) -> Result<crate::screen::Position> {
        crate::screen::position()
    }

    fn accessibility(
        &mut self,
        scope: &crate::engine::AccessibilityScope,
    ) -> Result<crate::engine::AccessibilityObservation> {
        let (tree, truncated) = crate::accessibility::get_ui_tree_observed(
            scope.depth.or(Some(3)),
            scope.max_elements.or(Some(256)),
            scope.app.clone(),
        )?;
        Ok(crate::engine::AccessibilityObservation { tree, truncated })
    }

    fn capture(&mut self, scope: &crate::engine::CaptureScope) -> Result<crate::geometry::Capture> {
        if let Some(display) = &scope.display {
            crate::screenshot::capture(Some(display))
        } else if let Some(region) = scope.region {
            crate::screenshot::capture_region(region.x, region.y, region.width, region.height)
        } else {
            Err(Error::InvalidAction(
                "Capture requires exactly one of 'display' or 'region'".into(),
            ))
        }
    }
}

/// Agent HID controller
pub struct AgentHID {
    mouse: Mouse,
    keyboard: Keyboard,
    gamepad: Gamepad,
    mouse_created: bool,
    keyboard_created: bool,
    gamepad_created: bool,
    control: crate::engine::ControlContext,
    created_at: std::time::Instant,
    state_version: u64,
    #[cfg(test)]
    test_runtime_ready: bool,
    #[cfg(test)]
    test_act_barrier: Option<std::sync::Arc<std::sync::Barrier>>,
    #[cfg(test)]
    test_element_target_provider: Option<Box<dyn crate::target::ElementTargetProvider + Send>>,
    #[cfg(test)]
    test_absolute_mouse_moves:
        Option<std::sync::Arc<std::sync::Mutex<Vec<crate::screen::Position>>>>,
}

impl AgentHID {
    /// Create a new agent HID controller
    pub fn new() -> Self {
        Self {
            mouse: Mouse::new(),
            keyboard: Keyboard::new(),
            gamepad: Gamepad::new(),
            mouse_created: false,
            keyboard_created: false,
            gamepad_created: false,
            control: crate::engine::ControlContext::default(),
            created_at: std::time::Instant::now(),
            state_version: 0,
            #[cfg(test)]
            test_runtime_ready: false,
            #[cfg(test)]
            test_act_barrier: None,
            #[cfg(test)]
            test_element_target_provider: None,
            #[cfg(test)]
            test_absolute_mouse_moves: None,
        }
    }

    #[cfg(test)]
    pub(crate) fn intercept_desktop_mutations_for_test(&mut self) {
        self.test_runtime_ready = true;
        self.test_absolute_mouse_moves = Some(Default::default());
    }

    /// Signal a process-local active action without borrowing an AgentHID instance.
    pub fn cancel_action(action_id: &str) -> AgentResult {
        if let Err(error) = crate::engine::validate_action_id(action_id) {
            return AgentResult::from_error(error);
        }
        AgentResult {
            cancel: Some(crate::engine::CancelOutcome {
                action_id: action_id.into(),
                status: crate::engine::cancel_action(action_id),
            }),
            ..AgentResult::ok()
        }
    }

    /// Execute an action from the Agent v1 JSON wire format.
    pub fn execute_json(&mut self, json: &str) -> AgentResult {
        use crate::agent_wire::NormalizedAction;

        let action = match crate::agent_wire::parse(json) {
            Ok(action) => action,
            Err(result) => return *result,
        };
        match action {
            NormalizedAction::Validate(request) => return self.validate_request(request),
            NormalizedAction::Preflight(request) => return self.preflight_request(request),
            _ => {}
        }
        if let Err(error) = self.validate_normalized(&action) {
            let mut result = AgentResult::from_error(error);
            if let NormalizedAction::Act(request) = &action {
                let mut receipt =
                    crate::engine::ActionReceipt::new(&request.action_id, self.state_version);
                receipt.validated = false;
                result.receipt = Some(receipt);
            }
            return result;
        }
        self.execute_normalized(action)
    }

    fn preflight_request(&self, request: serde_json::Value) -> AgentResult {
        use crate::agent_wire::NormalizedAction;
        use crate::engine::{PreflightCheck, PreflightResult};

        let action = match crate::agent_wire::parse_value(request) {
            Ok(action) => action,
            Err(mut result) => {
                let code = result.error.unwrap_or(AgentErrorCode::InvalidParams);
                result.preflight = Some(PreflightResult {
                    ready: false,
                    checks: vec![PreflightCheck::failed(
                        "schema",
                        code.as_str(),
                        result.message.as_deref().unwrap_or("Invalid request"),
                    )],
                });
                return *result;
            }
        };
        if matches!(
            action,
            NormalizedAction::Validate(_)
                | NormalizedAction::Capabilities
                | NormalizedAction::Preflight(_)
                | NormalizedAction::Observe(_)
                | NormalizedAction::Act(_)
                | NormalizedAction::Cancel { .. }
        ) {
            let mut result = AgentResult::err(
                AgentErrorCode::InvalidParams,
                "Nested engine control actions are not supported in preflight",
            );
            result.preflight = Some(PreflightResult {
                ready: false,
                checks: vec![PreflightCheck::failed(
                    "schema",
                    "invalid_params",
                    "Nested engine control actions are not supported in preflight",
                )],
            });
            return result;
        }
        if let Err(error) = self.validate_normalized(&action) {
            let mut result = AgentResult::from_error(error);
            result.preflight = Some(PreflightResult {
                ready: false,
                checks: vec![PreflightCheck::failed(
                    "schema",
                    result
                        .error
                        .unwrap_or(AgentErrorCode::InvalidParams)
                        .as_str(),
                    result.message.as_deref().unwrap_or("Invalid request"),
                )],
            });
            return result;
        }

        AgentResult {
            preflight: Some(self.runtime_preflight(&action)),
            ..AgentResult::ok()
        }
    }

    fn runtime_preflight(
        &self,
        action: &crate::agent_wire::NormalizedAction,
    ) -> crate::engine::PreflightResult {
        use crate::agent_wire::NormalizedAction;
        use crate::engine::{
            CapabilityStatus, PermissionStatus, PreflightCheck, PreflightCheckStatus,
            PreflightResult,
        };

        #[cfg(test)]
        if self.test_runtime_ready {
            return PreflightResult {
                ready: true,
                checks: vec![PreflightCheck::passed("schema")],
            };
        }

        let required = Self::required_capabilities(action);
        let capabilities = crate::engine::capabilities_for(&required);
        let mut checks = vec![PreflightCheck::passed("schema")];
        for name in required {
            let Some(capability) = capabilities.features.get(name) else {
                continue;
            };
            let check = format!("capability.{name}");
            match capability.status {
                CapabilityStatus::Available
                    if capability.permission != PermissionStatus::Denied =>
                {
                    checks.push(PreflightCheck::passed(check));
                }
                CapabilityStatus::Unknown => checks.push(PreflightCheck {
                    check,
                    status: PreflightCheckStatus::Unknown,
                    code: None,
                    message: capability.detail.clone(),
                }),
                _ => checks.push(PreflightCheck::failed(
                    check,
                    if capability.permission == PermissionStatus::Denied {
                        "permission_denied"
                    } else if !capability.supported {
                        "unsupported_platform"
                    } else {
                        "backend_error"
                    },
                    capability
                        .detail
                        .clone()
                        .unwrap_or_else(|| format!("{name} is unavailable")),
                )),
            }
        }

        if let Some(display) = Self::requested_display(action) {
            match crate::screen::display_by_id(display) {
                Ok(_) => checks.push(PreflightCheck::passed("target.display")),
                Err(error) => checks.push(PreflightCheck::failed(
                    "target.display",
                    "target_not_found",
                    error.to_string(),
                )),
            }
        }
        if let NormalizedAction::Window(request) = action {
            let target = WindowTarget::new(request.id.clone(), request.title.clone())
                .expect("window target was statically validated");
            let check = match crate::window::list_windows()
                .and_then(|windows| select_window(windows, &target))
            {
                Ok(Some(_)) => PreflightCheck::passed("target.window"),
                Ok(None) => PreflightCheck::failed(
                    "target.window",
                    "target_not_found",
                    "The requested window does not exist",
                ),
                Err(error) => {
                    let result = AgentResult::from_error(error);
                    PreflightCheck::failed(
                        "target.window",
                        result
                            .error
                            .unwrap_or(AgentErrorCode::BackendError)
                            .as_str(),
                        result
                            .message
                            .unwrap_or_else(|| "The requested window could not be resolved".into()),
                    )
                }
            };
            checks.push(check);
        }

        let ready = checks
            .iter()
            .all(|check| check.status == PreflightCheckStatus::Passed);
        PreflightResult { ready, checks }
    }

    fn requested_display(action: &crate::agent_wire::NormalizedAction) -> Option<&str> {
        use crate::agent_wire::NormalizedAction;
        match action {
            NormalizedAction::Screenshot { display } => display.as_deref(),
            NormalizedAction::FindImage(image) | NormalizedAction::WaitForImage { image, .. } => {
                image.display.as_deref()
            }
            _ => None,
        }
    }

    fn required_capabilities(action: &crate::agent_wire::NormalizedAction) -> Vec<&'static str> {
        use crate::agent_wire::NormalizedAction;
        match action {
            NormalizedAction::Action(action) => match action {
                AgentAction::Size => vec!["displays"],
                AgentAction::Position => vec!["cursor"],
                AgentAction::MouseMove { .. }
                | AgentAction::MouseMoveTo { .. }
                | AgentAction::MouseClick { .. }
                | AgentAction::MouseDoubleClick { .. }
                | AgentAction::MouseDown { .. }
                | AgentAction::MouseUp { .. }
                | AgentAction::MouseScroll { .. }
                | AgentAction::MouseDrag { .. }
                | AgentAction::MouseDragTo { .. } => vec!["mouse"],
                AgentAction::Type { .. }
                | AgentAction::KeyPress { .. }
                | AgentAction::KeyDown { .. }
                | AgentAction::KeyUp { .. }
                | AgentAction::KeyCombo { .. } => vec!["keyboard"],
                AgentAction::GamepadPress { .. }
                | AgentAction::GamepadRelease { .. }
                | AgentAction::GamepadLeftStick { .. }
                | AgentAction::GamepadRightStick { .. }
                | AgentAction::GamepadTriggers { .. } => vec!["gamepad"],
                AgentAction::Screenshot | AgentAction::ScreenshotRegion { .. } => vec!["capture"],
                AgentAction::GetUiTree { .. } | AgentAction::FindUiElement { .. } => {
                    vec!["accessibility"]
                }
                AgentAction::FailsafeEnable
                | AgentAction::FailsafeDisable
                | AgentAction::FailsafeStatus
                | AgentAction::FailsafeReset => vec![],
            },
            NormalizedAction::TargetedClick { .. } => {
                vec!["mouse", "element_target", "accessibility", "displays"]
            }
            NormalizedAction::TargetedType { .. } | NormalizedAction::TypeAt { .. } => vec![
                "keyboard",
                "mouse",
                "element_target",
                "accessibility",
                "displays",
            ],
            NormalizedAction::Click { .. }
            | NormalizedAction::LongClick { .. }
            | NormalizedAction::Swipe { .. } => vec!["mouse"],
            NormalizedAction::SwipeDirection(_) => vec!["mouse", "displays"],
            NormalizedAction::FindImage(image) | NormalizedAction::WaitForImage { image, .. } => {
                if image.display.is_some() {
                    vec!["capture", "displays"]
                } else {
                    vec!["capture"]
                }
            }
            NormalizedAction::DisplayList => vec!["displays"],
            NormalizedAction::Screenshot { display } => {
                if display.is_some() {
                    vec!["capture", "displays"]
                } else {
                    vec!["capture"]
                }
            }
            NormalizedAction::WindowList | NormalizedAction::WaitForWindow { .. } => {
                vec!["window_read"]
            }
            NormalizedAction::Window(_) => vec!["window_read", "window_write"],
            NormalizedAction::WaitForElement { .. } => vec!["accessibility"],
            NormalizedAction::WaitFor { condition, .. } => {
                let mut capabilities = Vec::new();
                condition.required_capabilities(&mut capabilities);
                capabilities
            }
            NormalizedAction::Validate(_)
            | NormalizedAction::Capabilities
            | NormalizedAction::Preflight(_)
            | NormalizedAction::Observe(_)
            | NormalizedAction::Act(_)
            | NormalizedAction::Cancel { .. } => vec![],
        }
    }

    fn validate_request(&self, request: serde_json::Value) -> AgentResult {
        use crate::agent_wire::NormalizedAction;

        let action = match crate::agent_wire::parse_value(request) {
            Ok(action) => action,
            Err(mut result) => {
                result.valid = Some(false);
                return *result;
            }
        };
        if matches!(action, NormalizedAction::Validate(_)) {
            let mut result = AgentResult::err(
                AgentErrorCode::InvalidParams,
                "Nested validate actions are not supported",
            );
            result.valid = Some(false);
            return result;
        }
        match self.validate_normalized(&action) {
            Ok(()) => AgentResult {
                valid: Some(true),
                ..AgentResult::ok()
            },
            Err(error) => {
                let mut result = AgentResult::from_error(error);
                result.valid = Some(false);
                result
            }
        }
    }

    fn validate_normalized(&self, action: &crate::agent_wire::NormalizedAction) -> Result<()> {
        use crate::agent_wire::NormalizedAction;

        match action {
            NormalizedAction::Action(action) => self.validate_action(action),
            NormalizedAction::Click { x, y, button, .. }
            | NormalizedAction::LongClick { x, y, button, .. } => {
                Self::parse_mouse_button(button.as_deref())?;
                Self::validate_coordinate_pair(*x, *y)
            }
            NormalizedAction::TargetedClick { target, button } => {
                Self::parse_mouse_button(button.as_deref())?;
                target.validate()
            }
            NormalizedAction::TargetedType { target, text, .. } => {
                target.validate()?;
                self.keyboard.validate_text(text)
            }
            NormalizedAction::TypeAt { text, .. } => self.keyboard.validate_text(text),
            NormalizedAction::Screenshot { display } => {
                if display.as_deref().is_some_and(str::is_empty) {
                    return Err(Error::InvalidAction("Display ID cannot be empty".into()));
                }
                Ok(())
            }
            NormalizedAction::Window(request) => {
                crate::window::WindowTarget::new(request.id.clone(), request.title.clone())?;
                if request.width == Some(0) || request.height == Some(0) {
                    return Err(Error::InvalidAction(
                        "Window width and height must be greater than zero".into(),
                    ));
                }
                Ok(())
            }
            NormalizedAction::Validate(_) => Err(Error::InvalidAction(
                "Nested validate actions are not supported".into(),
            )),
            NormalizedAction::Capabilities => Ok(()),
            NormalizedAction::Observe(scope) => scope.validate(),
            NormalizedAction::Preflight(request) => {
                let nested = crate::agent_wire::parse_value(request.clone()).map_err(|result| {
                    Error::InvalidAction(
                        result
                            .message
                            .clone()
                            .unwrap_or_else(|| "Invalid preflight request".into()),
                    )
                })?;
                if matches!(
                    nested,
                    NormalizedAction::Validate(_)
                        | NormalizedAction::Capabilities
                        | NormalizedAction::Preflight(_)
                        | NormalizedAction::Observe(_)
                        | NormalizedAction::Act(_)
                        | NormalizedAction::Cancel { .. }
                ) {
                    return Err(Error::InvalidAction(
                        "Nested engine control actions are not supported in preflight".into(),
                    ));
                }
                self.validate_normalized(&nested)
            }
            NormalizedAction::Act(request) => {
                crate::engine::validate_action_id(&request.action_id)?;
                if matches!(
                    request.request.as_ref(),
                    NormalizedAction::Validate(_)
                        | NormalizedAction::Capabilities
                        | NormalizedAction::Preflight(_)
                        | NormalizedAction::Observe(_)
                        | NormalizedAction::Act(_)
                        | NormalizedAction::Cancel { .. }
                ) {
                    return Err(Error::InvalidAction(
                        "Nested engine control actions are not supported in act".into(),
                    ));
                }
                self.validate_normalized(&request.request)?;
                if let Some(preconditions) = &request.preconditions {
                    if let Some(window) = &preconditions.window {
                        if window.id.is_empty() {
                            return Err(Error::InvalidAction(
                                "Precondition window ID cannot be empty".into(),
                            ));
                        }
                        if !matches!(*request.request, NormalizedAction::Window(_)) {
                            return Err(Error::InvalidAction(
                                "A window precondition requires a window request".into(),
                            ));
                        }
                    }
                }
                if let Some(verify) = &request.verify {
                    verify.validate()?;
                }
                Ok(())
            }
            NormalizedAction::Cancel { action_id } => crate::engine::validate_action_id(action_id),
            NormalizedAction::Swipe { .. }
            | NormalizedAction::SwipeDirection(_)
            | NormalizedAction::FindImage(_)
            | NormalizedAction::WaitForImage { .. }
            | NormalizedAction::DisplayList
            | NormalizedAction::WindowList
            | NormalizedAction::WaitForWindow { .. }
            | NormalizedAction::WaitForElement { .. }
            | NormalizedAction::WaitFor { .. } => Ok(()),
        }
    }

    fn execute_act(&mut self, mut request: crate::agent_wire::ActRequest) -> AgentResult {
        let mutation = Self::normalized_action_is_mutation(&request.request);
        let mut receipt = crate::engine::ActionReceipt::new(&request.action_id, self.state_version);
        let preflight = self.runtime_preflight(&request.request);
        if let Some(check) = preflight
            .checks
            .iter()
            .find(|check| check.status == crate::engine::PreflightCheckStatus::Failed)
        {
            let code = match check.code.as_deref() {
                Some("permission_denied") => AgentErrorCode::PermissionDenied,
                Some("target_not_found") => AgentErrorCode::TargetNotFound,
                Some("unsupported_platform") => AgentErrorCode::UnsupportedPlatform,
                _ => AgentErrorCode::BackendError,
            };
            let mut result = AgentResult::err(
                code,
                check
                    .message
                    .clone()
                    .unwrap_or_else(|| "Runtime preflight failed".into()),
            );
            result.preflight = Some(preflight);
            if request.verify.is_some() {
                receipt.verification.status = crate::engine::VerificationStatus::Failed;
            }
            result.receipt = Some(receipt);
            return result;
        }
        if let Err(error) = self.control.checkpoint() {
            let mut result = AgentResult::from_error(error);
            result.receipt = Some(receipt);
            return result;
        }
        if let Err(error) =
            self.resolve_act_preconditions(&mut request.request, request.preconditions.as_ref())
        {
            let mut result = AgentResult::from_error(error);
            if request.verify.is_some() {
                receipt.verification.status = crate::engine::VerificationStatus::Failed;
            }
            result.receipt = Some(receipt);
            return result;
        }
        if let Err(error) = self.control.checkpoint() {
            let mut result = AgentResult::from_error(error);
            result.receipt = Some(receipt);
            return result;
        }
        #[cfg(test)]
        if let Some(barrier) = &self.test_act_barrier {
            barrier.wait();
            barrier.wait();
        }
        if let Err(error) = self.control.checkpoint() {
            let mut result = AgentResult::from_error(error);
            result.receipt = Some(receipt);
            return result;
        }
        if let Err(error) = self.prepare_targeted_action(&mut request.request) {
            let mut result = AgentResult::from_error(error);
            if request.verify.is_some() {
                receipt.verification.status = crate::engine::VerificationStatus::Failed;
            }
            result.receipt = Some(receipt);
            return result;
        }
        if mutation {
            if let Err(error) = self.advance_state_version() {
                let mut result = AgentResult::from_error(error);
                result.receipt = Some(receipt);
                return result;
            }
        }
        receipt.state_version = self.state_version;
        let mut result = self.execute_normalized_inner(*request.request);
        if let Some(verify) = &request.verify {
            if result.success {
                let verification = match verify {
                    crate::agent_wire::ActVerification::Window(options) => {
                        self.verify_window(options)
                    }
                    crate::agent_wire::ActVerification::Condition { condition, wait } => {
                        self.verify_condition(condition, *wait)
                    }
                };
                match verification {
                    Ok(()) => {
                        receipt.verification.status = crate::engine::VerificationStatus::Passed;
                    }
                    Err(error) => {
                        receipt.verification.status = crate::engine::VerificationStatus::Failed;
                        result = AgentResult::from_error(error);
                    }
                }
            } else {
                receipt.verification.status = crate::engine::VerificationStatus::Failed;
            }
        }
        result.receipt = Some(receipt);
        result
    }

    fn prepare_targeted_action(
        &mut self,
        action: &mut crate::agent_wire::NormalizedAction,
    ) -> Result<()> {
        use crate::agent_wire::NormalizedAction;

        let target = match action {
            NormalizedAction::TargetedClick { target, .. }
            | NormalizedAction::TargetedType { target, .. } => target.clone(),
            _ => return Ok(()),
        };
        self.control.checkpoint()?;
        let resolved = {
            #[cfg(test)]
            if let Some(provider) = self.test_element_target_provider.as_mut() {
                crate::target::resolve_unique_element(provider.as_mut(), &target)
            } else {
                crate::target::resolve_unique_element(
                    &mut crate::target::NativeElementTargetProvider,
                    &target,
                )
            }
            #[cfg(not(test))]
            {
                crate::target::resolve_unique_element(
                    &mut crate::target::NativeElementTargetProvider,
                    &target,
                )
            }
        }?;
        self.control.checkpoint()?;
        *action = match std::mem::replace(action, NormalizedAction::Action(AgentAction::Size)) {
            NormalizedAction::TargetedClick { button, .. } => NormalizedAction::Click {
                x: Some(resolved.point.x),
                y: Some(resolved.point.y),
                button,
                double: false,
            },
            NormalizedAction::TargetedType { text, interval, .. } => NormalizedAction::TypeAt {
                x: resolved.point.x,
                y: resolved.point.y,
                text,
                interval,
            },
            _ => unreachable!("only targeted actions reach preparation"),
        };
        Ok(())
    }

    fn resolve_act_preconditions(
        &self,
        request: &mut crate::agent_wire::NormalizedAction,
        preconditions: Option<&crate::engine::ActPreconditions>,
    ) -> Result<()> {
        if let Some(expected) = preconditions.and_then(|preconditions| preconditions.state_version)
        {
            if expected != self.state_version {
                return Err(Error::TargetStale(format!(
                    "Expected state_version {expected}, current version is {}",
                    self.state_version
                )));
            }
        }

        let expected_window = preconditions.and_then(|preconditions| preconditions.window.as_ref());
        let crate::agent_wire::NormalizedAction::Window(window_request) = request else {
            return Ok(());
        };
        let windows = crate::window::list_windows()?;
        let target = WindowTarget::new(window_request.id.clone(), window_request.title.clone())?;
        let selected = select_window(windows.clone(), &target)?
            .ok_or_else(|| Error::TargetNotFound("The requested window does not exist".into()))?;
        if let Some(expected) = expected_window {
            let expected_target = WindowTarget::new(Some(expected.id.clone()), None)?;
            let actual = select_window(windows, &expected_target)?.ok_or_else(|| {
                Error::TargetNotFound(format!(
                    "Precondition window '{}' does not exist",
                    expected.id
                ))
            })?;
            if actual.id != selected.id {
                return Err(Error::TargetStale(
                    "The request and precondition resolve to different windows".into(),
                ));
            }
            if !Self::window_attributes_match(
                &actual,
                expected.title.as_deref(),
                expected.app.as_deref(),
                expected.bounds,
            ) {
                return Err(Error::TargetStale(format!(
                    "Window '{}' attributes no longer match the precondition",
                    expected.id
                )));
            }
        }
        window_request.id = Some(selected.id);
        window_request.title = None;
        Ok(())
    }

    fn window_attributes_match(
        window: &WindowInfo,
        title: Option<&str>,
        app: Option<&str>,
        bounds: Option<crate::engine::WindowBounds>,
    ) -> bool {
        title.is_none_or(|title| window.title == title)
            && app.is_none_or(|app| window.app == app)
            && bounds.is_none_or(|bounds| window.bounds == bounds.into())
    }

    fn verify_window(&self, options: &crate::engine::VerificationOptions) -> Result<()> {
        let expected = &options.window;
        let started = std::time::Instant::now();
        let outcome = poll_until(
            options.wait_options(),
            || {
                let windows = crate::window::list_windows()?;
                let window = windows.into_iter().find(|window| window.id == expected.id);
                let ready = if expected.exists == Some(false) {
                    window.is_none()
                } else {
                    window.as_ref().is_some_and(|window| {
                        Self::window_attributes_match(
                            window,
                            expected.title.as_deref(),
                            expected.app.as_deref(),
                            expected.bounds,
                        )
                    })
                };
                Ok(if ready {
                    Probe::Ready(())
                } else {
                    Probe::Pending
                })
            },
            || started.elapsed(),
            |duration| self.control.sleep(duration),
        );
        match outcome {
            Ok(outcome) if outcome.value.is_some() => Ok(()),
            Ok(_) => Err(Error::VerificationFailed(format!(
                "Window '{}' did not reach the requested state before the deadline",
                expected.id
            ))),
            Err(Error::Cancelled(message)) => Err(Error::Cancelled(message)),
            Err(error) => Err(Error::VerificationFailed(format!(
                "Window verification could not complete: {error}"
            ))),
        }
    }

    fn verify_condition(
        &self,
        condition: &crate::condition::Condition,
        wait: crate::agent_wire::WaitOptions,
    ) -> Result<()> {
        let started = std::time::Instant::now();
        let outcome = poll_condition(
            condition,
            wait,
            &mut crate::condition::NativeConditionProvider,
            || started.elapsed(),
            |duration| self.control.sleep(duration),
        )?;
        if outcome.value.is_some() {
            Ok(())
        } else {
            Err(Error::VerificationFailed(
                "Condition did not match before the verification deadline".into(),
            ))
        }
    }

    fn advance_state_version(&mut self) -> Result<u64> {
        let version = self
            .state_version
            .checked_add(1)
            .ok_or_else(|| Error::QueryFailed("Session state revision exhausted".into()))?;
        self.state_version = version;
        Ok(version)
    }

    fn observe(&mut self, scope: crate::engine::ObservationScope) -> AgentResult {
        let state_version = match self.state_version.checked_add(1) {
            Some(version) => version,
            None => {
                return AgentResult::from_error(Error::QueryFailed(
                    "Session state revision exhausted".into(),
                ))
            }
        };
        let timestamp_ms = u64::try_from(self.created_at.elapsed().as_millis()).unwrap_or(u64::MAX);
        let snapshot = crate::engine::observe_with(
            scope,
            state_version,
            timestamp_ms,
            &mut NativeObservationProvider,
        );
        self.state_version = state_version;
        let success = snapshot.effective_scope.displays
            || snapshot.effective_scope.windows
            || snapshot.effective_scope.cursor
            || snapshot.effective_scope.accessibility
            || snapshot.effective_scope.capture;
        if success {
            AgentResult {
                snapshot: Some(snapshot),
                ..AgentResult::ok()
            }
        } else {
            let error = snapshot.errors.first().map(|error| error.code);
            AgentResult {
                error,
                message: Some("All requested observation components failed".into()),
                snapshot: Some(snapshot),
                ..AgentResult::default()
            }
        }
    }

    fn execute_normalized(
        &mut self,
        mut action: crate::agent_wire::NormalizedAction,
    ) -> AgentResult {
        use crate::agent_wire::NormalizedAction;

        let mutation = Self::normalized_action_is_mutation(&action);
        let check_failsafe = mutation && Self::normalized_action_checks_failsafe(&action);
        let act_id = match &action {
            NormalizedAction::Act(request) => Some(request.action_id.clone()),
            _ => None,
        };
        let receipt_state_version = self.state_version;
        let failure = |error: Error| {
            let mut result = AgentResult::from_error(error);
            if let Some(action_id) = &act_id {
                let mut receipt =
                    crate::engine::ActionReceipt::new(action_id, receipt_state_version);
                if !mutation {
                    receipt.submission.status = crate::engine::SubmissionStatus::NotApplicable;
                }
                result.receipt = Some(receipt);
            }
            result
        };

        let _gate = if mutation {
            match crate::engine::MutationGuard::try_acquire() {
                Ok(gate) => Some(gate),
                Err(error) => return failure(error),
            }
        } else {
            None
        };

        let mut previous_control = None;
        let mut active_action = None;
        let mut submission_guard = None;
        if let NormalizedAction::Act(request) = &action {
            let token = crate::engine::CancellationToken::default();
            match crate::engine::ActiveAction::register(&request.action_id, token.clone()) {
                Ok(active) => active_action = Some(active),
                Err(error) => return failure(error),
            }
            let control = crate::engine::ControlContext::for_action(token);
            #[cfg(test)]
            let control = control.without_failsafe();
            previous_control = Some(std::mem::replace(&mut self.control, control));
            if mutation {
                self.control.mark_mutation();
            }
            submission_guard = Some(crate::engine::SubmissionGuard::install(&self.control));
        }

        let precheck = if check_failsafe {
            self.control.checkpoint()
        } else {
            self.control.check_cancelled()
        };
        let mut result = match precheck {
            Ok(()) => {
                let prepared = if mutation && act_id.is_none() {
                    self.prepare_targeted_action(&mut action)
                        .and_then(|()| self.advance_state_version().map(|_| ()))
                } else {
                    Ok(())
                };
                match prepared {
                    Ok(()) => self.execute_normalized_inner(action),
                    Err(error) => AgentResult::from_error(error),
                }
            }
            Err(error) => AgentResult::from_error(error),
        };
        if result.success && check_failsafe {
            if let Err(error) = self.control.checkpoint() {
                let mut failure = AgentResult::from_error(error);
                failure.receipt = result.receipt.take();
                failure.preflight = result.preflight.take();
                result = failure;
            }
        }
        if let Some(action_id) = &act_id {
            if result.receipt.is_none() {
                result.receipt = Some(crate::engine::ActionReceipt::new(
                    action_id,
                    self.state_version,
                ));
            }
        }
        let execution_started = act_id.is_none() || self.state_version != receipt_state_version;
        if mutation && !result.success && execution_started {
            let cleanup_needed =
                self.mouse_created || self.keyboard_created || self.gamepad_created;
            let cleanup = {
                let _pause = crate::engine::SubmissionPause::install();
                self.neutralize_created()
            };
            if let Some(receipt) = &mut result.receipt {
                receipt.cleanup.status = if !cleanup_needed {
                    crate::engine::CleanupStatus::NotNeeded
                } else if cleanup.is_ok() {
                    crate::engine::CleanupStatus::Passed
                } else {
                    crate::engine::CleanupStatus::Failed
                };
            }
            if let Err(cleanup) = cleanup {
                let message = format!(
                    "{}; input cleanup also failed: {cleanup}",
                    result.message.as_deref().unwrap_or("Action failed")
                );
                result.message = Some(message);
            }
        }
        if let Some(receipt) = &mut result.receipt {
            receipt.state_version = self.state_version;
            receipt.submission.status = self.control.submission_status();
        }

        if let Some(control) = previous_control {
            self.control = control;
        }
        drop(submission_guard);
        drop(active_action);
        result
    }

    fn normalized_action_is_mutation(action: &crate::agent_wire::NormalizedAction) -> bool {
        use crate::agent_wire::NormalizedAction;
        match action {
            NormalizedAction::Action(action) => matches!(
                action,
                AgentAction::MouseMove { .. }
                    | AgentAction::MouseMoveTo { .. }
                    | AgentAction::MouseClick { .. }
                    | AgentAction::MouseDoubleClick { .. }
                    | AgentAction::MouseDown { .. }
                    | AgentAction::MouseUp { .. }
                    | AgentAction::MouseScroll { .. }
                    | AgentAction::MouseDrag { .. }
                    | AgentAction::MouseDragTo { .. }
                    | AgentAction::Type { .. }
                    | AgentAction::KeyPress { .. }
                    | AgentAction::KeyDown { .. }
                    | AgentAction::KeyUp { .. }
                    | AgentAction::KeyCombo { .. }
                    | AgentAction::GamepadPress { .. }
                    | AgentAction::GamepadRelease { .. }
                    | AgentAction::GamepadLeftStick { .. }
                    | AgentAction::GamepadRightStick { .. }
                    | AgentAction::GamepadTriggers { .. }
            ),
            NormalizedAction::Click { .. }
            | NormalizedAction::TargetedClick { .. }
            | NormalizedAction::TargetedType { .. }
            | NormalizedAction::TypeAt { .. }
            | NormalizedAction::LongClick { .. }
            | NormalizedAction::Swipe { .. }
            | NormalizedAction::SwipeDirection(_)
            | NormalizedAction::Window(_) => true,
            NormalizedAction::Act(request) => Self::normalized_action_is_mutation(&request.request),
            _ => false,
        }
    }

    fn normalized_action_checks_failsafe(action: &crate::agent_wire::NormalizedAction) -> bool {
        if let crate::agent_wire::NormalizedAction::Act(request) = action {
            return Self::normalized_action_checks_failsafe(&request.request);
        }
        !matches!(
            action,
            crate::agent_wire::NormalizedAction::Action(
                AgentAction::MouseUp { .. }
                    | AgentAction::KeyUp { .. }
                    | AgentAction::GamepadRelease { .. }
            )
        )
    }

    fn execute_normalized_inner(
        &mut self,
        action: crate::agent_wire::NormalizedAction,
    ) -> AgentResult {
        use crate::agent_wire::{NormalizedAction, SwipeDirection};

        match action {
            NormalizedAction::Action(action) => self.execute_validated(action),
            NormalizedAction::Click {
                x,
                y,
                button,
                double,
            } => self.mouse_click_at(x, y, button, double),
            NormalizedAction::TypeAt {
                x,
                y,
                text,
                interval,
            } => self.type_text_at(x, y, &text, interval),
            NormalizedAction::TargetedClick { .. } | NormalizedAction::TargetedType { .. } => {
                AgentResult::err(
                    AgentErrorCode::BackendError,
                    "Semantic target was not prepared before execution",
                )
            }
            NormalizedAction::LongClick {
                x,
                y,
                button,
                duration,
            } => self.mouse_long_click_at(x, y, button, duration),
            NormalizedAction::Swipe {
                x1,
                y1,
                x2,
                y2,
                duration,
            } => self.mouse_swipe(x1, y1, x2, y2, duration),
            NormalizedAction::SwipeDirection(direction) => {
                let (width, height) = match crate::screen::size() {
                    Ok(size) => (size.width as i32, size.height as i32),
                    Err(error) => return AgentResult::from_error(error),
                };
                let (x1, y1, x2, y2) = match direction {
                    SwipeDirection::Up => (width / 2, height * 3 / 4, width / 2, height / 4),
                    SwipeDirection::Down => (width / 2, height / 4, width / 2, height * 3 / 4),
                    SwipeDirection::Left => (width * 3 / 4, height / 2, width / 4, height / 2),
                    SwipeDirection::Right => (width / 4, height / 2, width * 3 / 4, height / 2),
                };
                self.mouse_swipe(x1, y1, x2, y2, None)
            }
            NormalizedAction::FindImage(request) => self.find_image(&request),
            NormalizedAction::WaitFor { condition, wait } => {
                self.wait_for_condition(&condition, wait)
            }
            NormalizedAction::WaitForImage { image, wait } => self.wait_for_image(&image, wait),
            NormalizedAction::WaitForWindow { target, wait } => self.wait_for_window(target, wait),
            NormalizedAction::WaitForElement { role, title, wait } => {
                self.wait_for_element(role, title, wait)
            }
            NormalizedAction::DisplayList => match crate::screen::displays() {
                Ok(displays) => AgentResult::with_displays(displays),
                Err(error) => AgentResult::from_error(error),
            },
            NormalizedAction::Screenshot { display } => self.take_screenshot(display),
            NormalizedAction::WindowList => match crate::window::list_windows() {
                Ok(windows) => AgentResult::with_windows(windows),
                Err(error) => AgentResult::from_error(error),
            },
            NormalizedAction::Window(request) => self.execute_window(request),
            NormalizedAction::Capabilities => AgentResult {
                capabilities: Some(crate::engine::capabilities()),
                ..AgentResult::ok()
            },
            NormalizedAction::Observe(scope) => self.observe(scope),
            NormalizedAction::Act(request) => self.execute_act(request),
            NormalizedAction::Cancel { action_id } => Self::cancel_action(&action_id),
            NormalizedAction::Validate(_) | NormalizedAction::Preflight(_) => {
                unreachable!("validation and preflight are handled before execution")
            }
        }
    }

    /// Execute an action
    pub fn execute(&mut self, action: AgentAction) -> AgentResult {
        if let Err(error) = self.validate_action(&action) {
            return AgentResult::from_error(error);
        }
        self.execute_normalized(crate::agent_wire::NormalizedAction::Action(action))
    }

    fn execute_validated(&mut self, action: AgentAction) -> AgentResult {
        // Check failsafe before executing (except for failsafe control actions and read-only queries)
        if !matches!(
            action,
            AgentAction::FailsafeEnable
                | AgentAction::FailsafeDisable
                | AgentAction::FailsafeStatus
                | AgentAction::FailsafeReset
                | AgentAction::MouseUp { .. }
                | AgentAction::KeyUp { .. }
                | AgentAction::GamepadRelease { .. }
                | AgentAction::Size
                | AgentAction::Position
                | AgentAction::Screenshot
                | AgentAction::ScreenshotRegion { .. }
                | AgentAction::GetUiTree { .. }
                | AgentAction::FindUiElement { .. }
        ) {
            if let Err(e) = self.control.checkpoint() {
                return AgentResult::from_error(e);
            }
        }

        match action {
            // Screen/Query
            AgentAction::Size => self.get_size(),
            AgentAction::Position => self.get_position(),

            // Failsafe
            AgentAction::FailsafeEnable => {
                crate::failsafe::set_failsafe_enabled(true);
                AgentResult::ok()
            }
            AgentAction::FailsafeDisable => {
                crate::failsafe::set_failsafe_enabled(false);
                AgentResult::ok()
            }
            AgentAction::FailsafeStatus => AgentResult::with_failsafe_status(
                crate::failsafe::is_failsafe_enabled(),
                crate::failsafe::is_failsafe_triggered(),
            ),
            AgentAction::FailsafeReset => {
                crate::failsafe::reset_failsafe();
                AgentResult::ok()
            }

            // Mouse
            AgentAction::MouseMove {
                x,
                y,
                duration,
                tween,
            } => self.mouse_move_with_duration(x, y, duration, tween),
            AgentAction::MouseMoveTo {
                x,
                y,
                duration,
                tween,
            } => self.mouse_move_to_with_duration(x, y, duration, tween),
            AgentAction::MouseClick { button } => self.mouse_click(button),
            AgentAction::MouseDoubleClick { button } => self.mouse_double_click(button),
            AgentAction::MouseDown { button } => self.mouse_down(button),
            // Release operations must remain available while the failsafe is latched.
            AgentAction::MouseUp { button } => self.mouse_up(button),
            AgentAction::MouseScroll { delta } => self.mouse_scroll(delta),
            AgentAction::MouseDrag {
                x,
                y,
                button,
                duration,
                tween,
            } => self.mouse_drag_with_duration(x, y, button, duration, tween),
            AgentAction::MouseDragTo {
                x,
                y,
                button,
                duration,
                tween,
            } => self.mouse_drag_to_with_duration(x, y, button, duration, tween),

            // Keyboard
            AgentAction::Type { text, interval } => self.type_text_with_interval(&text, interval),
            AgentAction::KeyPress { key } => self.key_press(&key),
            AgentAction::KeyDown { key } => self.key_down(&key),
            AgentAction::KeyUp { key } => self.key_up(&key),
            AgentAction::KeyCombo { modifiers, key } => self.key_combo(&modifiers, &key),

            // Gamepad
            AgentAction::GamepadPress { button } => self.gamepad_press(&button),
            AgentAction::GamepadRelease { button } => self.gamepad_release(&button),
            AgentAction::GamepadLeftStick { x, y } => self.gamepad_left_stick(x, y),
            AgentAction::GamepadRightStick { x, y } => self.gamepad_right_stick(x, y),
            AgentAction::GamepadTriggers { left, right } => self.gamepad_triggers(left, right),

            // Screenshot
            AgentAction::Screenshot => self.take_screenshot(None),
            AgentAction::ScreenshotRegion {
                x,
                y,
                width,
                height,
            } => self.take_screenshot_region(x, y, width, height),

            // Accessibility
            AgentAction::GetUiTree { depth, app } => self.get_ui_tree(depth, app),
            AgentAction::FindUiElement { role, title } => self.find_ui_element(role, title),
        }
    }

    fn ensure_mouse(&mut self) -> Result<()> {
        if !self.mouse_created {
            self.mouse.create()?;
            self.mouse_created = true;
        }
        Ok(())
    }

    fn ensure_keyboard(&mut self) -> Result<()> {
        if !self.keyboard_created {
            self.keyboard.create()?;
            self.keyboard_created = true;
        }
        Ok(())
    }

    fn ensure_gamepad(&mut self) -> Result<()> {
        if !self.gamepad_created {
            self.gamepad.create()?;
            self.gamepad_created = true;
        }
        Ok(())
    }

    fn neutralize_created(&mut self) -> Result<()> {
        let mut first_error = None;
        for _ in 0..2 {
            let mut failed = false;
            if self.mouse_created {
                if let Err(error) = self.mouse.release_all() {
                    failed = true;
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
            if self.keyboard_created {
                if let Err(error) = self.keyboard.release_all() {
                    failed = true;
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
            if self.gamepad_created {
                if let Err(error) = self.gamepad.reset() {
                    failed = true;
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
            if !failed {
                return Ok(());
            }
        }
        Err(first_error.unwrap_or_else(|| Error::SendFailed("Input cleanup failed".into())))
    }

    fn parse_mouse_button(button: Option<&str>) -> Result<MouseButton> {
        match button {
            None | Some("left") => Ok(MouseButton::LEFT),
            Some("right") => Ok(MouseButton::RIGHT),
            Some("middle") => Ok(MouseButton::MIDDLE),
            Some(button) => Err(Error::InvalidAction(format!(
                "Unknown mouse button: {button}; expected left, right, or middle"
            ))),
        }
    }

    fn parse_gamepad_button(s: &str) -> Result<GamepadButton> {
        let btn = match s.to_lowercase().as_str() {
            "a" => GamepadButton::A,
            "b" => GamepadButton::B,
            "x" => GamepadButton::X,
            "y" => GamepadButton::Y,
            "lb" | "left_bumper" => GamepadButton::LB,
            "rb" | "right_bumper" => GamepadButton::RB,
            "back" | "select" => GamepadButton::BACK,
            "start" => GamepadButton::START,
            "guide" | "home" => GamepadButton::GUIDE,
            "left_stick" | "ls" => GamepadButton::LEFT_STICK,
            "right_stick" | "rs" => GamepadButton::RIGHT_STICK,
            "dpad_up" | "up" => GamepadButton::DPAD_UP,
            "dpad_down" | "down" => GamepadButton::DPAD_DOWN,
            "dpad_left" | "left" => GamepadButton::DPAD_LEFT,
            "dpad_right" | "right" => GamepadButton::DPAD_RIGHT,
            _ => {
                return Err(Error::InvalidAction(format!(
                    "Unknown gamepad button: {}",
                    s
                )))
            }
        };
        Ok(btn)
    }

    fn parse_modifiers(modifiers: &[String]) -> Result<Modifiers> {
        let mut result = Modifiers::empty();
        for modifier in modifiers {
            match modifier.to_lowercase().as_str() {
                "ctrl" | "control" => result |= Modifiers::CTRL,
                "shift" => result |= Modifiers::SHIFT,
                "alt" | "option" => result |= Modifiers::ALT,
                "cmd" | "command" | "meta" | "gui" | "win" => result |= Modifiers::CMD,
                _ => {
                    return Err(Error::InvalidAction(format!(
                        "Unknown modifier: {modifier}"
                    )))
                }
            }
        }
        Ok(result)
    }

    fn parse_tween(tween: Option<&str>) -> Result<Tween> {
        match tween {
            Some(tween) => Tween::from_str(tween)
                .ok_or_else(|| Error::InvalidAction(format!("Unknown tween function: {tween}"))),
            None => Ok(Tween::EaseInOutQuad),
        }
    }

    fn validate_coordinate_pair(x: Option<i32>, y: Option<i32>) -> Result<()> {
        if matches!((x, y), (Some(_), None) | (None, Some(_))) {
            return Err(Error::InvalidAction(
                "Fields 'x' and 'y' must be provided together".into(),
            ));
        }
        Ok(())
    }

    fn validate_action(&self, action: &AgentAction) -> Result<()> {
        match action {
            AgentAction::MouseClick { button }
            | AgentAction::MouseDoubleClick { button }
            | AgentAction::MouseDown { button }
            | AgentAction::MouseUp { button } => {
                Self::parse_mouse_button(button.as_deref())?;
            }
            AgentAction::MouseMove { tween, .. } | AgentAction::MouseMoveTo { tween, .. } => {
                Self::parse_tween(tween.as_deref())?;
            }
            AgentAction::MouseDrag { button, tween, .. }
            | AgentAction::MouseDragTo { button, tween, .. } => {
                Self::parse_mouse_button(button.as_deref())?;
                Self::parse_tween(tween.as_deref())?;
            }
            AgentAction::Type { text, .. } => self.keyboard.validate_text(text)?,
            AgentAction::KeyPress { key }
            | AgentAction::KeyDown { key }
            | AgentAction::KeyUp { key } => {
                Key::from_str(key)?;
            }
            AgentAction::KeyCombo { modifiers, key } => {
                Self::parse_modifiers(modifiers)?;
                Key::from_str(key)?;
            }
            AgentAction::GamepadPress { button } | AgentAction::GamepadRelease { button } => {
                Self::parse_gamepad_button(button)?;
            }
            AgentAction::ScreenshotRegion { width: 0, .. }
            | AgentAction::ScreenshotRegion { height: 0, .. } => {
                return Err(Error::InvalidAction(
                    "Screenshot width and height must be greater than zero".into(),
                ));
            }
            _ => {}
        }
        Ok(())
    }

    // Mouse actions
    fn get_size(&self) -> AgentResult {
        match crate::screen::size() {
            Ok(s) => AgentResult::with_size(s.width, s.height),
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn get_position(&self) -> AgentResult {
        match crate::screen::position() {
            Ok(p) => AgentResult::with_position(p.x, p.y),
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn mouse_move(&mut self, x: i32, y: i32) -> AgentResult {
        if let Err(e) = self.ensure_mouse() {
            return AgentResult::from_error(e);
        }
        match self.mouse.move_by(x, y) {
            Ok(_) => AgentResult::ok(),
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn mouse_move_with_duration(
        &mut self,
        x: i32,
        y: i32,
        duration: Option<u64>,
        tween: Option<String>,
    ) -> AgentResult {
        let duration_ms = duration.unwrap_or(0);
        if duration_ms == 0 {
            return self.mouse_move(x, y);
        }

        // Get current position for relative move calculation
        let current = match crate::screen::position() {
            Ok(p) => p,
            Err(e) => return AgentResult::from_error(e),
        };

        let target_x = match checked_target(current.x, x) {
            Ok(target) => target,
            Err(error) => return AgentResult::from_error(error),
        };
        let target_y = match checked_target(current.y, y) {
            Ok(target) => target,
            Err(error) => return AgentResult::from_error(error),
        };

        self.animate_move(current.x, current.y, target_x, target_y, duration_ms, tween)
    }

    fn mouse_move_to(&mut self, x: i32, y: i32) -> AgentResult {
        match crate::screen::move_to(x, y) {
            Ok(_) => AgentResult::ok(),
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn mouse_move_to_with_duration(
        &mut self,
        x: i32,
        y: i32,
        duration: Option<u64>,
        tween: Option<String>,
    ) -> AgentResult {
        let duration_ms = duration.unwrap_or(0);
        if duration_ms == 0 {
            return self.mouse_move_to(x, y);
        }

        let current = match crate::screen::position() {
            Ok(p) => p,
            Err(e) => return AgentResult::from_error(e),
        };

        self.animate_move(current.x, current.y, x, y, duration_ms, tween)
    }

    fn animate_move(
        &mut self,
        start_x: i32,
        start_y: i32,
        end_x: i32,
        end_y: i32,
        duration_ms: u64,
        tween: Option<String>,
    ) -> AgentResult {
        let tween_fn = match Self::parse_tween(tween.as_deref()) {
            Ok(tween) => tween,
            Err(error) => return AgentResult::from_error(error),
        };

        let anim = crate::tween::TweenAnimation::new(
            start_x as f64,
            start_y as f64,
            end_x as f64,
            end_y as f64,
            duration_ms,
            tween_fn,
        );

        // Use 60 FPS for smooth animation
        let positions = anim.generate_positions(60);
        let frame_delay =
            std::time::Duration::from_millis(duration_ms / positions.len().max(1) as u64);

        let control = self.control.clone();
        match execute_animation_frames(
            &positions,
            frame_delay,
            crate::screen::move_to,
            || control.checkpoint(),
            |duration| control.sleep(duration),
        ) {
            Ok(()) => AgentResult::ok(),
            Err(error) => AgentResult::from_error(error),
        }
    }

    fn mouse_click(&mut self, button: Option<String>) -> AgentResult {
        if let Err(e) = self.ensure_mouse() {
            return AgentResult::from_error(e);
        }
        let btn = match Self::parse_mouse_button(button.as_deref()) {
            Ok(button) => button,
            Err(error) => return AgentResult::from_error(error),
        };
        let control = self.control.clone();
        match self
            .mouse
            .click_with(btn, |duration| control.sleep(duration))
        {
            Ok(_) => AgentResult::ok(),
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn mouse_double_click(&mut self, button: Option<String>) -> AgentResult {
        if let Err(e) = self.ensure_mouse() {
            return AgentResult::from_error(e);
        }
        let btn = match Self::parse_mouse_button(button.as_deref()) {
            Ok(button) => button,
            Err(error) => return AgentResult::from_error(error),
        };
        let control = self.control.clone();
        match self
            .mouse
            .double_click_with(btn, |duration| control.sleep(duration))
        {
            Ok(_) => AgentResult::ok(),
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn move_to_position(&self, x: i32, y: i32) -> Result<()> {
        #[cfg(test)]
        if let Some(moves) = &self.test_absolute_mouse_moves {
            moves
                .lock()
                .expect("test mouse move lock")
                .push(crate::screen::Position { x, y });
            return Ok(());
        }
        crate::screen::move_to(x, y)
    }

    fn move_to_optional_position(&self, x: Option<i32>, y: Option<i32>) -> Result<()> {
        match (x, y) {
            (Some(x), Some(y)) => self.move_to_position(x, y),
            (None, None) => Ok(()),
            _ => Err(Error::InvalidAction(
                "Fields 'x' and 'y' must be provided together".into(),
            )),
        }
    }

    fn mouse_click_at(
        &mut self,
        x: Option<i32>,
        y: Option<i32>,
        button: Option<String>,
        double: bool,
    ) -> AgentResult {
        if let Err(error) = Self::parse_mouse_button(button.as_deref()) {
            return AgentResult::from_error(error);
        }
        if matches!((x, y), (Some(_), None) | (None, Some(_))) {
            return AgentResult::from_error(Error::InvalidAction(
                "Fields 'x' and 'y' must be provided together".into(),
            ));
        }
        if let Err(error) = self.control.checkpoint() {
            return AgentResult::from_error(error);
        }
        if let Err(error) = self.move_to_optional_position(x, y) {
            return AgentResult::from_error(error);
        }
        if double {
            self.mouse_double_click(button)
        } else {
            self.mouse_click(button)
        }
    }

    fn mouse_long_click_at(
        &mut self,
        x: Option<i32>,
        y: Option<i32>,
        button: Option<String>,
        duration: Option<u64>,
    ) -> AgentResult {
        let button = match Self::parse_mouse_button(button.as_deref()) {
            Ok(button) => button,
            Err(error) => return AgentResult::from_error(error),
        };
        if matches!((x, y), (Some(_), None) | (None, Some(_))) {
            return AgentResult::from_error(Error::InvalidAction(
                "Fields 'x' and 'y' must be provided together".into(),
            ));
        }
        if let Err(error) = self.control.checkpoint() {
            return AgentResult::from_error(error);
        }
        if let Err(error) = self.move_to_optional_position(x, y) {
            return AgentResult::from_error(error);
        }
        if let Err(error) = self.ensure_mouse() {
            return AgentResult::from_error(error);
        }
        if let Err(error) = self.mouse.press(button) {
            return AgentResult::from_error(error);
        }
        if let Err(error) = self
            .control
            .sleep(std::time::Duration::from_millis(duration.unwrap_or(500)))
        {
            let _ = self.mouse.release(button);
            return AgentResult::from_error(error);
        }
        let release = self.mouse.release(button);
        if let Err(error) = self.control.checkpoint() {
            let _ = self.mouse.release(button);
            return AgentResult::from_error(error);
        }
        match release {
            Ok(()) => AgentResult::ok(),
            Err(error) => {
                let _ = self.mouse.release(button);
                AgentResult::from_error(error)
            }
        }
    }

    fn mouse_swipe(
        &mut self,
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        duration: Option<u64>,
    ) -> AgentResult {
        if let Err(error) = self.control.checkpoint() {
            return AgentResult::from_error(error);
        }
        if let Err(error) = crate::screen::move_to(x1, y1) {
            return AgentResult::from_error(error);
        }
        self.mouse_drag_to_with_duration(
            x2,
            y2,
            Some("left".into()),
            Some(duration.unwrap_or(300)),
            None,
        )
    }

    fn mouse_down(&mut self, button: Option<String>) -> AgentResult {
        if let Err(e) = self.ensure_mouse() {
            return AgentResult::from_error(e);
        }
        let btn = match Self::parse_mouse_button(button.as_deref()) {
            Ok(button) => button,
            Err(error) => return AgentResult::from_error(error),
        };
        match self.mouse.press(btn) {
            Ok(_) => AgentResult::ok(),
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn mouse_up(&mut self, button: Option<String>) -> AgentResult {
        if let Err(e) = self.ensure_mouse() {
            return AgentResult::from_error(e);
        }
        let btn = match Self::parse_mouse_button(button.as_deref()) {
            Ok(button) => button,
            Err(error) => return AgentResult::from_error(error),
        };
        match self.mouse.release(btn) {
            Ok(_) => AgentResult::ok(),
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn mouse_scroll(&mut self, delta: i8) -> AgentResult {
        if let Err(e) = self.ensure_mouse() {
            return AgentResult::from_error(e);
        }
        match self.mouse.scroll(delta) {
            Ok(_) => AgentResult::ok(),
            Err(e) => AgentResult::from_error(e),
        }
    }

    // Keyboard actions
    fn type_text(&mut self, text: &str) -> AgentResult {
        if let Err(e) = self.keyboard.validate_text(text) {
            return AgentResult::from_error(e);
        }
        if let Err(e) = self.ensure_keyboard() {
            return AgentResult::from_error(e);
        }
        let control = self.control.clone();
        match self
            .keyboard
            .type_text_with(text, |duration| control.sleep(duration))
        {
            Ok(_) => AgentResult::ok(),
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn type_text_at(&mut self, x: i32, y: i32, text: &str, interval: Option<u64>) -> AgentResult {
        if let Err(error) = self.control.checkpoint() {
            return AgentResult::from_error(error);
        }
        if let Err(error) = self.move_to_position(x, y) {
            return AgentResult::from_error(error);
        }
        let clicked = self.mouse_click(Some("left".into()));
        if !clicked.success {
            return clicked;
        }
        if let Err(error) = self.control.checkpoint() {
            return AgentResult::from_error(error);
        }
        self.type_text_with_interval(text, interval)
    }

    fn type_text_with_interval(&mut self, text: &str, interval: Option<u64>) -> AgentResult {
        let interval_ms = interval.unwrap_or(0);
        if interval_ms == 0 {
            return self.type_text(text);
        }

        if let Err(e) = self.keyboard.validate_text(text) {
            return AgentResult::from_error(e);
        }
        if let Err(e) = self.ensure_keyboard() {
            return AgentResult::from_error(e);
        }

        let delay = std::time::Duration::from_millis(interval_ms);
        for c in text.chars() {
            let control = self.control.clone();
            if let Err(e) = self
                .keyboard
                .type_char_with(c, |duration| control.sleep(duration))
            {
                return AgentResult::from_error(e);
            }
            if let Err(e) = self.control.sleep(delay) {
                return AgentResult::from_error(e);
            }
        }
        AgentResult::ok()
    }

    fn key_press(&mut self, key: &str) -> AgentResult {
        if let Err(e) = self.ensure_keyboard() {
            return AgentResult::from_error(e);
        }
        match Key::from_str(key) {
            Ok(k) => {
                let control = self.control.clone();
                match self
                    .keyboard
                    .tap_with(k, |duration| control.sleep(duration))
                {
                    Ok(_) => AgentResult::ok(),
                    Err(e) => AgentResult::from_error(e),
                }
            }
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn key_down(&mut self, key: &str) -> AgentResult {
        if let Err(e) = self.ensure_keyboard() {
            return AgentResult::from_error(e);
        }
        match Key::from_str(key) {
            Ok(k) => match self.keyboard.press_key(k) {
                Ok(_) => AgentResult::ok(),
                Err(e) => AgentResult::from_error(e),
            },
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn key_up(&mut self, key: &str) -> AgentResult {
        if let Err(e) = self.ensure_keyboard() {
            return AgentResult::from_error(e);
        }
        match Key::from_str(key) {
            Ok(k) => match self.keyboard.release_key(k) {
                Ok(_) => AgentResult::ok(),
                Err(e) => AgentResult::from_error(e),
            },
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn key_combo(&mut self, modifiers: &[String], key: &str) -> AgentResult {
        if let Err(e) = self.ensure_keyboard() {
            return AgentResult::from_error(e);
        }
        let mods = match Self::parse_modifiers(modifiers) {
            Ok(modifiers) => modifiers,
            Err(error) => return AgentResult::from_error(error),
        };
        match Key::from_str(key) {
            Ok(k) => {
                let control = self.control.clone();
                match self
                    .keyboard
                    .press_combo_with(mods, k, |duration| control.sleep(duration))
                {
                    Ok(_) => AgentResult::ok(),
                    Err(e) => AgentResult::from_error(e),
                }
            }
            Err(e) => AgentResult::from_error(e),
        }
    }

    // Gamepad actions
    fn gamepad_press(&mut self, button: &str) -> AgentResult {
        if let Err(e) = self.ensure_gamepad() {
            return AgentResult::from_error(e);
        }
        match Self::parse_gamepad_button(button) {
            Ok(btn) => match self.gamepad.press(btn) {
                Ok(_) => AgentResult::ok(),
                Err(e) => AgentResult::from_error(e),
            },
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn gamepad_release(&mut self, button: &str) -> AgentResult {
        if let Err(e) = self.ensure_gamepad() {
            return AgentResult::from_error(e);
        }
        match Self::parse_gamepad_button(button) {
            Ok(btn) => match self.gamepad.release(btn) {
                Ok(_) => AgentResult::ok(),
                Err(e) => AgentResult::from_error(e),
            },
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn gamepad_left_stick(&mut self, x: u8, y: u8) -> AgentResult {
        if let Err(e) = self.ensure_gamepad() {
            return AgentResult::from_error(e);
        }
        match self.gamepad.set_left_stick(x, y) {
            Ok(_) => AgentResult::ok(),
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn gamepad_right_stick(&mut self, x: u8, y: u8) -> AgentResult {
        if let Err(e) = self.ensure_gamepad() {
            return AgentResult::from_error(e);
        }
        match self.gamepad.set_right_stick(x, y) {
            Ok(_) => AgentResult::ok(),
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn gamepad_triggers(&mut self, left: u8, right: u8) -> AgentResult {
        if let Err(e) = self.ensure_gamepad() {
            return AgentResult::from_error(e);
        }
        if let Err(e) = self.gamepad.set_left_trigger(left) {
            return AgentResult::from_error(e);
        }
        match self.gamepad.set_right_trigger(right) {
            Ok(_) => AgentResult::ok(),
            Err(e) => AgentResult::from_error(e),
        }
    }

    // Drag operations
    fn mouse_drag(&mut self, x: i32, y: i32, button: Option<String>) -> AgentResult {
        if let Err(e) = self.ensure_mouse() {
            return AgentResult::from_error(e);
        }
        let btn = match Self::parse_mouse_button(button.as_deref()) {
            Ok(button) => button,
            Err(error) => return AgentResult::from_error(error),
        };

        // Press, move, release
        if let Err(e) = self.mouse.press(btn) {
            return AgentResult::from_error(e);
        }
        if let Err(error) = self.control.sleep(std::time::Duration::from_millis(10)) {
            let _ = self.mouse.release(btn);
            return AgentResult::from_error(error);
        }

        if let Err(e) = self.mouse.move_by(x, y) {
            let _ = self.mouse.release(btn);
            return AgentResult::from_error(e);
        }
        if let Err(error) = self.control.sleep(std::time::Duration::from_millis(10)) {
            let _ = self.mouse.release(btn);
            return AgentResult::from_error(error);
        }

        match self.mouse.release(btn) {
            Ok(_) => AgentResult::ok(),
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn mouse_drag_with_duration(
        &mut self,
        x: i32,
        y: i32,
        button: Option<String>,
        duration: Option<u64>,
        tween: Option<String>,
    ) -> AgentResult {
        let duration_ms = duration.unwrap_or(0);
        if duration_ms == 0 {
            return self.mouse_drag(x, y, button);
        }

        let btn = match Self::parse_mouse_button(button.as_deref()) {
            Ok(button) => button,
            Err(error) => return AgentResult::from_error(error),
        };
        let current = match crate::screen::position() {
            Ok(p) => p,
            Err(e) => return AgentResult::from_error(e),
        };
        let target_x = match checked_target(current.x, x) {
            Ok(target) => target,
            Err(error) => return AgentResult::from_error(error),
        };
        let target_y = match checked_target(current.y, y) {
            Ok(target) => target,
            Err(error) => return AgentResult::from_error(error),
        };

        if let Err(e) = self.ensure_mouse() {
            return AgentResult::from_error(e);
        }
        if let Err(e) = self.mouse.press(btn) {
            return AgentResult::from_error(e);
        }
        if let Err(error) = self.control.sleep(std::time::Duration::from_millis(10)) {
            let _ = self.mouse.release(btn);
            return AgentResult::from_error(error);
        }

        let result =
            self.animate_move(current.x, current.y, target_x, target_y, duration_ms, tween);

        if let Err(error) = self.control.sleep(std::time::Duration::from_millis(10)) {
            let _ = self.mouse.release(btn);
            return AgentResult::from_error(error);
        }
        let release = self.mouse.release(btn);
        if !result.success {
            if release.is_err() {
                let _ = self.mouse.release(btn);
            }
            return result;
        }
        match release {
            Ok(()) => result,
            Err(error) => {
                let _ = self.mouse.release(btn);
                AgentResult::from_error(error)
            }
        }
    }

    fn mouse_drag_to(&mut self, x: i32, y: i32, button: Option<String>) -> AgentResult {
        let btn = match Self::parse_mouse_button(button.as_deref()) {
            Ok(button) => button,
            Err(error) => return AgentResult::from_error(error),
        };

        // Get current position
        let current = match crate::screen::position() {
            Ok(p) => p,
            Err(e) => return AgentResult::from_error(e),
        };

        let dx = match checked_delta(x, current.x) {
            Ok(delta) => delta,
            Err(error) => return AgentResult::from_error(error),
        };
        let dy = match checked_delta(y, current.y) {
            Ok(delta) => delta,
            Err(error) => return AgentResult::from_error(error),
        };

        // Press at current position
        if let Err(e) = self.ensure_mouse() {
            return AgentResult::from_error(e);
        }
        if let Err(e) = self.mouse.press(btn) {
            return AgentResult::from_error(e);
        }
        if let Err(error) = self.control.sleep(std::time::Duration::from_millis(10)) {
            let _ = self.mouse.release(btn);
            return AgentResult::from_error(error);
        }

        // Move to target
        if let Err(e) = self.mouse.move_by(dx, dy) {
            let _ = self.mouse.release(btn);
            return AgentResult::from_error(e);
        }
        if let Err(error) = self.control.sleep(std::time::Duration::from_millis(10)) {
            let _ = self.mouse.release(btn);
            return AgentResult::from_error(error);
        }

        // Release
        match self.mouse.release(btn) {
            Ok(_) => AgentResult::ok(),
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn mouse_drag_to_with_duration(
        &mut self,
        x: i32,
        y: i32,
        button: Option<String>,
        duration: Option<u64>,
        tween: Option<String>,
    ) -> AgentResult {
        let duration_ms = duration.unwrap_or(0);
        if duration_ms == 0 {
            return self.mouse_drag_to(x, y, button);
        }

        let btn = match Self::parse_mouse_button(button.as_deref()) {
            Ok(button) => button,
            Err(error) => return AgentResult::from_error(error),
        };
        let current = match crate::screen::position() {
            Ok(p) => p,
            Err(e) => return AgentResult::from_error(e),
        };

        if let Err(e) = self.ensure_mouse() {
            return AgentResult::from_error(e);
        }
        if let Err(e) = self.mouse.press(btn) {
            return AgentResult::from_error(e);
        }
        if let Err(error) = self.control.sleep(std::time::Duration::from_millis(10)) {
            let _ = self.mouse.release(btn);
            return AgentResult::from_error(error);
        }

        let result = self.animate_move(current.x, current.y, x, y, duration_ms, tween);

        if let Err(error) = self.control.sleep(std::time::Duration::from_millis(10)) {
            let _ = self.mouse.release(btn);
            return AgentResult::from_error(error);
        }
        let release = self.mouse.release(btn);
        if !result.success {
            if release.is_err() {
                let _ = self.mouse.release(btn);
            }
            return result;
        }
        match release {
            Ok(()) => result,
            Err(error) => {
                let _ = self.mouse.release(btn);
                AgentResult::from_error(error)
            }
        }
    }

    fn find_image(&self, request: &crate::agent_wire::PreparedFindImage) -> AgentResult {
        let capture = match request.region {
            Some(region) => {
                crate::screenshot::capture_region(region.x, region.y, region.width, region.height)
            }
            None => crate::screenshot::capture(request.display.as_deref()),
        };
        let capture = match capture {
            Ok(capture) => capture,
            Err(error) => return AgentResult::from_error(error),
        };
        let search = match crate::target::search_image_capture(
            &capture,
            &request.template,
            &request.options,
        ) {
            Ok(search) => search,
            Err(error) => return AgentResult::from_error(error),
        };
        let mut result = AgentResult::with_image_matches(search.matches, request.include_matches);
        result.capture = Some(search.metadata);
        if request.diagnostics {
            result.diagnostics = Some(AgentDiagnostics::Match(search.diagnostics));
        }
        result
    }

    fn wait_for_condition(
        &self,
        condition: &crate::condition::Condition,
        wait: crate::agent_wire::WaitOptions,
    ) -> AgentResult {
        let started = std::time::Instant::now();
        let outcome = poll_condition(
            condition,
            wait,
            &mut crate::condition::NativeConditionProvider,
            || started.elapsed(),
            |duration| self.control.sleep(duration),
        );
        let diagnostics = outcome
            .as_ref()
            .ok()
            .map(|outcome| outcome.diagnostics.clone());
        let mut result = match outcome {
            Ok(PollOutcome {
                value: Some(()), ..
            }) => AgentResult::ok(),
            Ok(PollOutcome { value: None, .. }) => AgentResult::err(
                AgentErrorCode::Timeout,
                "Condition did not match before the deadline",
            ),
            Err(error) => AgentResult::from_error(error),
        };
        if let (true, Some(diagnostics)) = (wait.diagnostics, diagnostics) {
            result.diagnostics = Some(AgentDiagnostics::Wait(diagnostics));
        }
        result
    }

    fn wait_for_window(
        &self,
        target: WindowTarget,
        wait: crate::agent_wire::WaitOptions,
    ) -> AgentResult {
        let start = std::time::Instant::now();
        let control = self.control.clone();
        let outcome = poll_until(
            wait,
            || {
                let windows = crate::window::list_windows()?;
                Ok::<_, Error>(match select_window(windows, &target)? {
                    Some(window) => Probe::Ready(window),
                    None => Probe::Pending,
                })
            },
            || start.elapsed(),
            |duration| control.sleep(duration),
        );
        let diagnostics = outcome
            .as_ref()
            .ok()
            .map(|outcome| outcome.diagnostics.clone());
        let mut result = match outcome {
            Ok(PollOutcome {
                value: Some(window),
                ..
            }) => AgentResult::with_windows(vec![window]),
            Ok(PollOutcome { value: None, .. }) => AgentResult::err(
                AgentErrorCode::Timeout,
                "Timed out waiting for the requested window",
            ),
            Err(error) => AgentResult::from_error(error),
        };
        if let (true, Some(diagnostics)) = (wait.diagnostics, diagnostics) {
            result.diagnostics = Some(AgentDiagnostics::Wait(diagnostics));
        }
        result
    }

    fn wait_for_element(
        &self,
        role: Option<String>,
        title: Option<String>,
        wait: crate::agent_wire::WaitOptions,
    ) -> AgentResult {
        let start = std::time::Instant::now();
        let control = self.control.clone();
        let outcome = poll_until(
            wait,
            || {
                let elements =
                    crate::accessibility::find_ui_element(role.as_deref(), title.as_deref())?;
                Ok::<_, Error>(if elements.is_empty() {
                    Probe::Pending
                } else {
                    Probe::Ready(elements)
                })
            },
            || start.elapsed(),
            |duration| control.sleep(duration),
        );
        let diagnostics = outcome
            .as_ref()
            .ok()
            .map(|outcome| outcome.diagnostics.clone());
        let mut result = match outcome {
            Ok(PollOutcome {
                value: Some(elements),
                ..
            }) => AgentResult::with_elements(elements),
            Ok(PollOutcome { value: None, .. }) => AgentResult::err(
                AgentErrorCode::Timeout,
                "Timed out waiting for a matching UI element",
            ),
            Err(error) => AgentResult::from_error(error),
        };
        if let (true, Some(diagnostics)) = (wait.diagnostics, diagnostics) {
            result.diagnostics = Some(AgentDiagnostics::Wait(diagnostics));
        }
        result
    }

    fn wait_for_image(
        &self,
        image: &crate::agent_wire::PreparedFindImage,
        wait: crate::agent_wire::WaitOptions,
    ) -> AgentResult {
        let start = std::time::Instant::now();
        let control = self.control.clone();
        let outcome = poll_until(
            wait,
            || {
                let result = self.find_image(image);
                if !result.success {
                    return Err(Box::new(result));
                }
                Ok(if result.found == Some(true) {
                    Probe::Ready(result)
                } else {
                    Probe::Pending
                })
            },
            || start.elapsed(),
            |duration| {
                control
                    .sleep(duration)
                    .map_err(|error| Box::new(AgentResult::from_error(error)))
            },
        );
        let diagnostics = outcome
            .as_ref()
            .ok()
            .map(|outcome| outcome.diagnostics.clone());
        let mut result = match outcome {
            Ok(PollOutcome {
                value: Some(result),
                ..
            }) => result,
            Ok(PollOutcome { value: None, .. }) => {
                let mut result = AgentResult::err(
                    AgentErrorCode::Timeout,
                    "Timed out waiting for the requested image",
                );
                result.found = Some(false);
                result
            }
            Err(result) => *result,
        };
        if let (true, Some(diagnostics)) = (wait.diagnostics, diagnostics) {
            result.diagnostics = Some(AgentDiagnostics::Wait(diagnostics));
        }
        result
    }

    fn execute_window(&mut self, request: crate::agent_wire::WindowRequest) -> AgentResult {
        use crate::agent_wire::WindowOperation;

        let target = match WindowTarget::new(request.id, request.title) {
            Ok(target) => target,
            Err(error) => return AgentResult::from_error(error),
        };
        if request.width == Some(0) || request.height == Some(0) {
            return AgentResult::from_error(Error::InvalidAction(
                "Window width and height must be greater than zero".into(),
            ));
        }
        if let Err(error) = self.control.checkpoint() {
            return AgentResult::from_error(error);
        }
        let result = match request.operation {
            WindowOperation::Focus => crate::window::focus_window(&target),
            WindowOperation::Minimize => crate::window::minimize_window(&target),
            WindowOperation::Maximize => crate::window::maximize_window(&target),
            WindowOperation::Move => match (request.x, request.y) {
                (Some(x), Some(y)) => crate::window::move_window(&target, x, y),
                _ => Err(Error::InvalidAction(
                    "Window move requires both 'x' and 'y'".into(),
                )),
            },
            WindowOperation::Resize => match (request.width, request.height) {
                (Some(width), Some(height)) => crate::window::resize_window(&target, width, height),
                _ => Err(Error::InvalidAction(
                    "Window resize requires both 'width' and 'height'".into(),
                )),
            },
            WindowOperation::Close => crate::window::close_window(&target),
        };
        crate::engine::record_window_submission(&result);
        match result {
            Ok(()) => AgentResult::ok(),
            Err(error) => AgentResult::from_error(error),
        }
    }

    // Screenshot actions
    fn take_screenshot(&self, display: Option<String>) -> AgentResult {
        if display.as_deref().is_some_and(str::is_empty) {
            return AgentResult::from_error(Error::InvalidAction(
                "Display ID cannot be empty".into(),
            ));
        }
        match crate::screenshot::capture(display.as_deref()) {
            Ok(capture) => {
                use base64::Engine;
                let b64 = base64::engine::general_purpose::STANDARD.encode(&capture.png);
                let mut result = AgentResult::with_data(b64);
                result.capture = Some(capture.metadata);
                result
            }
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn take_screenshot_region(&self, x: i32, y: i32, width: u32, height: u32) -> AgentResult {
        match crate::screenshot::capture_region(x, y, width, height) {
            Ok(capture) => {
                use base64::Engine;
                let b64 = base64::engine::general_purpose::STANDARD.encode(&capture.png);
                let mut result = AgentResult::with_data(b64);
                result.capture = Some(capture.metadata);
                result
            }
            Err(e) => AgentResult::from_error(e),
        }
    }

    // Accessibility actions
    fn get_ui_tree(&self, depth: Option<u32>, app: Option<String>) -> AgentResult {
        match crate::accessibility::get_ui_tree(depth, app.as_deref()) {
            Ok(tree) => AgentResult::with_tree(tree),
            Err(e) => AgentResult::from_error(e),
        }
    }

    fn find_ui_element(&self, role: Option<String>, title: Option<String>) -> AgentResult {
        match crate::accessibility::find_ui_element(role.as_deref(), title.as_deref()) {
            Ok(elements) => AgentResult::with_elements(elements),
            Err(e) => AgentResult::from_error(e),
        }
    }
}

impl Default for AgentHID {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AgentHID {
    fn drop(&mut self) {
        if self.mouse_created {
            let _ = self.mouse.destroy();
        }
        if self.keyboard_created {
            let _ = self.keyboard.destroy();
        }
        if self.gamepad_created {
            let _ = self.gamepad.destroy();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{
        checked_delta, checked_target, execute_animation_frames, poll_until, select_window,
        AgentDiagnostics, AgentErrorCode, AgentHID, AgentResult, Probe,
    };
    use crate::error::Error;
    use std::cell::Cell;
    use std::time::Duration;

    #[test]
    fn coordinate_arithmetic_cannot_overflow() {
        assert_eq!(checked_target(10, -20).unwrap(), -10);
        assert_eq!(checked_delta(-10, 20).unwrap(), -30);
        assert!(checked_target(i32::MAX, 1).is_err());
        assert!(checked_target(i32::MIN, -1).is_err());
        assert!(checked_delta(i32::MIN, i32::MAX).is_err());
        assert!(checked_delta(i32::MAX, i32::MIN).is_err());
    }

    #[test]
    fn multi_match_results_keep_legacy_best_fields() {
        let matches = vec![
            crate::template::LogicalScaledTemplateMatch {
                x: -20,
                y: 10,
                width: 30,
                height: 40,
                score: 0.9,
                scale: 1.5,
            },
            crate::template::LogicalScaledTemplateMatch {
                x: 50,
                y: 60,
                width: 10,
                height: 20,
                score: 0.8,
                scale: 1.0,
            },
        ];
        let result = AgentResult::with_image_matches(matches, true);
        assert_eq!(result.found, Some(true));
        assert_eq!((result.x, result.y), (Some(-20), Some(10)));
        assert_eq!(result.score, Some(0.9));
        assert_eq!(result.matches.as_ref().unwrap().len(), 2);
        assert_eq!(result.matches.as_ref().unwrap()[0].scale, 1.5);
    }

    fn wait_options(timeout_ms: u64, poll_interval_ms: u64) -> crate::agent_wire::WaitOptions {
        crate::agent_wire::WaitOptions {
            timeout: Duration::from_millis(timeout_ms),
            poll_interval: Duration::from_millis(poll_interval_ms),
            diagnostics: true,
        }
    }

    #[test]
    fn polling_succeeds_immediately_without_sleeping() {
        let sleeps = Cell::new(0);
        let outcome = poll_until(
            wait_options(0, 100),
            || Ok::<_, ()>(Probe::Ready("ready")),
            || Duration::ZERO,
            |_| {
                sleeps.set(sleeps.get() + 1);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(outcome.value, Some("ready"));
        assert_eq!(outcome.diagnostics.attempts, 1);
        assert_eq!(outcome.diagnostics.elapsed_ms, 0);
        assert_eq!(sleeps.get(), 0);
    }

    #[test]
    fn zero_timeout_probes_exactly_once() {
        let attempts = Cell::new(0);
        let sleeps = Cell::new(0);
        let outcome = poll_until(
            wait_options(0, 100),
            || {
                attempts.set(attempts.get() + 1);
                Ok::<_, ()>(Probe::<()>::Pending)
            },
            || Duration::ZERO,
            |_| {
                sleeps.set(sleeps.get() + 1);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(outcome.value, None);
        assert_eq!(attempts.get(), 1);
        assert_eq!(sleeps.get(), 0);
    }

    #[test]
    fn polling_caps_sleep_and_has_no_trailing_sleep() {
        let now = Cell::new(Duration::ZERO);
        let attempts = Cell::new(0);
        let mut sleeps = Vec::new();
        let outcome = poll_until(
            wait_options(50, 100),
            || {
                attempts.set(attempts.get() + 1);
                Ok::<_, ()>(Probe::<()>::Pending)
            },
            || now.get(),
            |duration| {
                sleeps.push(duration);
                now.set(now.get() + duration);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(outcome.value, None);
        assert_eq!(attempts.get(), 2);
        assert_eq!(sleeps, vec![Duration::from_millis(50)]);
        assert_eq!(outcome.diagnostics.elapsed_ms, 50);
    }

    #[test]
    fn polling_can_succeed_on_the_deadline_attempt() {
        let now = Cell::new(Duration::ZERO);
        let attempts = Cell::new(0);
        let outcome = poll_until(
            wait_options(100, 50),
            || {
                attempts.set(attempts.get() + 1);
                Ok::<_, ()>(if attempts.get() == 3 {
                    Probe::Ready("deadline")
                } else {
                    Probe::Pending
                })
            },
            || now.get(),
            |duration| {
                now.set(now.get() + duration);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(outcome.value, Some("deadline"));
        assert_eq!(outcome.diagnostics.attempts, 3);
        assert_eq!(outcome.diagnostics.elapsed_ms, 100);
    }

    #[test]
    fn polling_propagates_probe_errors_immediately() {
        let sleeps = Cell::new(0);
        let result = poll_until(
            wait_options(5_000, 100),
            || Err::<Probe<()>, _>("backend failed"),
            || Duration::ZERO,
            |_| {
                sleeps.set(sleeps.get() + 1);
                Ok(())
            },
        );
        assert_eq!(result.unwrap_err(), "backend failed");
        assert_eq!(sleeps.get(), 0);
    }

    #[test]
    fn polling_propagates_sleep_cancellation() {
        let result = poll_until(
            wait_options(5_000, 100),
            || Ok::<_, &str>(Probe::<()>::Pending),
            || Duration::ZERO,
            |_| Err("cancelled"),
        );
        assert_eq!(result.unwrap_err(), "cancelled");
    }

    #[test]
    fn window_waiting_distinguishes_pending_unique_and_ambiguous_matches() {
        let window = |id: &str, title: &str| crate::window::WindowInfo {
            id: id.into(),
            title: title.into(),
            app: "Fixture".into(),
            bounds: crate::geometry::LogicalRect {
                x: 0,
                y: 0,
                width: 10,
                height: 10,
            },
            display_id: None,
        };
        let title = crate::window::WindowTarget::new(None, Some("Editor".into())).unwrap();
        assert_eq!(select_window(vec![], &title).unwrap(), None);
        assert_eq!(
            select_window(vec![window("1", "Editor")], &title)
                .unwrap()
                .unwrap()
                .id,
            "1"
        );
        assert!(select_window(vec![window("1", "Editor"), window("2", "Editor")], &title).is_err());
    }

    #[test]
    fn validate_is_pure_and_shares_static_validation() {
        let mut agent = AgentHID::new();
        for request in [
            r#"{"action":"click","x":10,"y":20}"#,
            r#"{"action":"screenshot"}"#,
            r#"{"action":"window_list"}"#,
            r#"{"action":"wait_for_element","title":"Fixture","timeout_ms":0}"#,
            r#"{"action":"click","target":{"window_id":"42","role":"button","name":"Run"}}"#,
            r#"{"action":"type","text":"fixture","target":{"window_id":"42","role":"text_field","name":"Input"}}"#,
            r#"{"action":"wait_for","condition":{"all":[{"cursor":{"x":0}},{"not":{"window":{"id":"42"}}}]},"timeout_ms":0}"#,
        ] {
            let result =
                agent.execute_json(&format!(r#"{{"action":"validate","request":{request}}}"#));
            assert_eq!(result.valid, Some(true), "{request}: {result:?}");
            assert!(result.success);
        }
        let invalid = agent
            .execute_json(r#"{"action":"validate","request":{"action":"click","button":"back"}}"#);
        assert!(!invalid.success);
        assert_eq!(invalid.valid, Some(false));
        assert_eq!(invalid.error, Some(AgentErrorCode::InvalidParams));
        let nested = agent.execute_json(
            r#"{"action":"validate","request":{"action":"validate","request":{"action":"size"}}}"#,
        );
        assert_eq!(nested.valid, Some(false));
        assert_eq!(nested.error, Some(AgentErrorCode::InvalidParams));
    }

    #[test]
    fn engine_validation_is_static_and_rejects_recursive_controls() {
        let mut agent = AgentHID::new();
        for request in [
            r#"{"action":"capabilities"}"#,
            r#"{"action":"preflight","request":{"action":"click","x":1,"y":2}}"#,
            r#"{"action":"observe"}"#,
            r#"{"action":"observe","scope":{"displays":false,"capture":{"region":{"x":0,"y":0,"width":10,"height":10}}}}"#,
            r#"{"action":"act","action_id":"fixture-1","request":{"action":"key_up","key":"a"},"preconditions":{"state_version":0},"verify":{"window":{"id":"42","exists":true},"timeout_ms":0}}"#,
            r#"{"action":"act","action_id":"fixture-1","request":{"action":"position"},"verify":{"condition":{"cursor":{"x":0}},"timeout_ms":0}}"#,
            r#"{"action":"cancel","action_id":"fixture-1"}"#,
        ] {
            let result =
                agent.execute_json(&format!(r#"{{"action":"validate","request":{request}}}"#));
            assert_eq!(result.valid, Some(true), "{request}: {result:?}");
            assert!(result.capabilities.is_none());
            assert!(result.preflight.is_none());
        }

        let recursive = agent.execute_json(
            r#"{"action":"preflight","request":{"action":"preflight","request":{"action":"size"}}}"#,
        );
        assert_eq!(recursive.error, Some(AgentErrorCode::InvalidParams));
        let preflight = recursive.preflight.unwrap();
        assert!(!preflight.ready);
        assert_eq!(preflight.checks.len(), 1);
        assert_eq!(preflight.checks[0].check, "schema");

        let invalid = agent.execute_json(
            r#"{"action":"preflight","request":{"action":"window_move","id":"42","x":0,"y":0,"extra":true}}"#,
        );
        assert_eq!(invalid.error, Some(AgentErrorCode::InvalidParams));
        assert_eq!(invalid.preflight.unwrap().checks.len(), 1);

        for request in [
            r#"{"action":"observe","scope":{"capture":{"display":"primary","region":{"x":0,"y":0,"width":1,"height":1}}}}"#,
            r#"{"action":"observe","scope":{"displays":false,"windows":false,"cursor":false}}"#,
            r#"{"action":"observe","scope":{"accessibility":{"depth":9}}}"#,
            r#"{"action":"observe","scope":{"unknown":true}}"#,
            r#"{"action":"observe","scope":{"capture":{"display":"primary","max_bytes":16777217}}}"#,
        ] {
            let result = agent.execute_json(request);
            assert_eq!(
                result.error,
                Some(AgentErrorCode::InvalidParams),
                "{request}"
            );
            assert!(result.snapshot.is_none(), "{request}");
        }
    }

    #[test]
    fn act_validation_rejects_bad_envelopes_before_runtime_probes() {
        let mut agent = AgentHID::new();
        for request in [
            r#"{"action":"act","action_id":"bad id","request":{"action":"key_up","key":"a"}}"#,
            r#"{"action":"act","action_id":"recursive","request":{"action":"cancel","action_id":"other"}}"#,
            r#"{"action":"act","action_id":"wrong-target","request":{"action":"click"},"preconditions":{"window":{"id":"42"}}}"#,
            r#"{"action":"act","action_id":"bad-verify","request":{"action":"key_up","key":"a"},"verify":{"window":{"id":"42","exists":false,"title":"contradiction"}}}"#,
            r#"{"action":"act","action_id":"bad-condition","request":{"action":"position"},"verify":{"condition":{"cursor":{}}}}"#,
            r#"{"action":"act","action_id":"mixed-verify","request":{"action":"position"},"verify":{"window":{"id":"42"},"condition":{"cursor":{"x":0}}}}"#,
            r#"{"action":"act","action_id":"condition-extra","request":{"action":"position"},"verify":{"condition":{"cursor":{"x":0}},"extra":true}}"#,
            r#"{"action":"act","action_id":"unknown-field","request":{"action":"key_up","key":"a"},"unknown":true}"#,
        ] {
            let result = agent.execute_json(request);
            assert_eq!(
                result.error,
                Some(AgentErrorCode::InvalidParams),
                "{request}: {result:?}"
            );
        }

        let invalid = agent.execute_json(
            r#"{"action":"act","action_id":"receipt-validation","request":{"action":"key_up","key":"not-a-key"}}"#,
        );
        assert_eq!(invalid.error, Some(AgentErrorCode::InvalidParams));
        assert!(!invalid.receipt.unwrap().validated);

        let cancel = agent.execute_json(r#"{"action":"cancel","action_id":"not-active"}"#);
        assert!(cancel.success);
        assert_eq!(
            cancel.cancel.unwrap().status,
            crate::engine::CancelStatus::NotActive
        );
    }

    #[test]
    fn targeted_wire_schema_rejects_conflicts_and_unknown_fields_without_devices() {
        let _serial = EXECUTION_TEST_LOCK.lock().unwrap();
        for request in [
            r#"{"action":"click","x":10,"y":20,"target":{"window_id":"42","role":"button"}}"#,
            r#"{"action":"click","target":{"window_id":"42"}}"#,
            r#"{"action":"click","target":{"window_id":"42","role":"button","unknown":true}}"#,
            r#"{"action":"double_click","target":{"window_id":"42","role":"button"}}"#,
            r#"{"action":"type","text":"abc","target":{"window_id":"42","role":"unknown"}}"#,
            r#"{"action":"type","text":"abc","target":{"window_id":"42","role":"text_field","extra":true}}"#,
        ] {
            let mut agent = AgentHID::new();
            let result = agent.execute_json(request);
            assert_eq!(
                result.error,
                Some(AgentErrorCode::InvalidParams),
                "{request}: {result:?}"
            );
            assert_eq!(agent.state_version, 0);
        }
    }

    #[test]
    fn targeted_static_failures_and_preflight_never_resolve_or_emit() {
        let _serial = EXECUTION_TEST_LOCK.lock().unwrap();
        let provider = FakeTargetProvider::default();
        let backend = crate::platform::test::RecordingBackend::default();
        let (mut agent, moves) = targeted_agent(provider.clone(), backend.clone());
        let invalid = agent.execute_json(
            r#"{"action":"type","text":"A你B","target":{"window_id":"42","role":"text_field"}}"#,
        );
        assert_eq!(invalid.error, Some(AgentErrorCode::UnsupportedCharacter));
        let preflight = agent.execute_json(
            r#"{"action":"preflight","request":{"action":"click","target":{"window_id":"42","role":"button","name":"Run"}}}"#,
        );
        assert!(preflight.success, "{preflight:?}");
        assert_eq!(provider.state.lock().unwrap().calls, 0);
        assert_eq!(agent.state_version, 0);
        assert!(reports(&backend).is_empty());
        assert!(moves.lock().unwrap().is_empty());
    }

    #[test]
    fn targeted_cancellation_after_resolution_stops_before_input() {
        let _serial = EXECUTION_TEST_LOCK.lock().unwrap();
        let provider = FakeTargetProvider::default();
        {
            let mut state = provider.state.lock().unwrap();
            state.trees.push_back(Ok((
                fixture_tree(vec![fixture_element("Run", 10.0, 10.0, true)]),
                false,
            )));
            state.cancel_after_tree = Some("target-cancel-after-resolve".into());
        }
        let backend = crate::platform::test::RecordingBackend::default();
        let (mut agent, moves) = targeted_agent(provider, backend.clone());
        let result = agent.execute_json(&act("target-cancel-after-resolve", target_request("Run")));
        assert_eq!(result.error, Some(AgentErrorCode::Cancelled));
        assert_eq!(agent.state_version, 0);
        assert!(reports(&backend).is_empty());
        assert!(moves.lock().unwrap().is_empty());
        assert_eq!(
            result.receipt.unwrap().submission.status,
            crate::engine::SubmissionStatus::NotAttempted
        );
    }

    #[test]
    fn capability_requirements_are_derived_from_normalized_actions() {
        for (json, expected) in [
            (r#"{"action":"position"}"#, vec!["cursor"]),
            (r#"{"action":"key_down","key":"a"}"#, vec!["keyboard"]),
            (r#"{"action":"swipe_up"}"#, vec!["mouse", "displays"]),
            (
                r#"{"action":"click","target":{"window_id":"42","role":"button","name":"Run"}}"#,
                vec!["mouse", "element_target", "accessibility", "displays"],
            ),
            (
                r#"{"action":"type","text":"abc","target":{"window_id":"42","role":"text_field","name":"Input"}}"#,
                vec![
                    "keyboard",
                    "mouse",
                    "element_target",
                    "accessibility",
                    "displays",
                ],
            ),
            (
                r#"{"action":"window_move","id":"42","x":1,"y":2}"#,
                vec!["window_read", "window_write"],
            ),
            (
                r#"{"action":"screenshot","display":"primary"}"#,
                vec!["capture", "displays"],
            ),
            (
                r#"{"action":"wait_for","condition":{"all":[{"cursor":{"x":0}},{"window":{"id":"42"}}]}}"#,
                vec!["cursor", "window_read"],
            ),
        ] {
            let action = crate::agent_wire::parse(json).unwrap();
            assert_eq!(AgentHID::required_capabilities(&action), expected, "{json}");
        }
    }

    #[test]
    fn condition_wait_and_verification_have_distinct_timeouts_without_revision_churn() {
        let mut agent = AgentHID::new();
        let cursor = crate::screen::position().unwrap();
        let mismatch = if cursor.x == i32::MAX {
            i32::MIN
        } else {
            cursor.x + 1
        };
        let request = serde_json::json!({
            "action": "wait_for",
            "condition": {"cursor": {"x": mismatch}},
            "timeout_ms": 0,
            "diagnostics": true
        })
        .to_string();
        let result = agent.execute_json(&request);
        assert_eq!(result.error, Some(AgentErrorCode::Timeout));
        let Some(AgentDiagnostics::Wait(wait)) = result.diagnostics else {
            panic!("wait_for must return wait diagnostics");
        };
        // A native cursor probe has platform-dependent latency even with a zero timeout.
        assert_eq!(wait.attempts, 1);
        assert_eq!(agent.state_version, 0);

        let request = serde_json::json!({
            "action": "act",
            "action_id": "condition-verification-timeout",
            "request": {"action": "failsafe_status"},
            "verify": {
                "condition": {"cursor": {"x": mismatch}},
                "timeout_ms": 0
            }
        })
        .to_string();
        let result = agent.execute_json(&request);
        assert_eq!(result.error, Some(AgentErrorCode::VerificationFailed));
        assert_eq!(agent.state_version, 0);
        let receipt = result.receipt.unwrap();
        assert_eq!(
            receipt.verification.status,
            crate::engine::VerificationStatus::Failed
        );
        assert_eq!(
            receipt.submission.status,
            crate::engine::SubmissionStatus::NotApplicable
        );

        let request = serde_json::json!({
            "action": "wait_for",
            "condition": {"cursor": {"x": cursor.x, "y": cursor.y}},
            "timeout_ms": 0,
            "diagnostics": true
        })
        .to_string();
        let result = agent.execute_json(&request);
        assert!(result.success, "{result:?}");
        assert_eq!(agent.state_version, 0);
    }

    #[test]
    fn validate_prepares_png_templates_without_capturing() {
        let mut png = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png, 1, 1);
            encoder.set_color(png::ColorType::Grayscale);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[0]).unwrap();
        }
        use base64::Engine;
        let template = base64::engine::general_purpose::STANDARD.encode(png);
        let mut agent = AgentHID::new();
        let result = agent.execute_json(&format!(
            r#"{{"action":"validate","request":{{"action":"wait_for_image","template":"{template}","timeout_ms":0,"diagnostics":true}}}}"#
        ));
        assert_eq!(result.valid, Some(true), "{result:?}");
        assert!(result.capture.is_none());
        assert!(result.diagnostics.is_none());
    }

    #[test]
    fn diagnostics_serialization_keeps_match_and_wait_shapes() {
        let wait = AgentDiagnostics::Wait(super::WaitDiagnostics {
            attempts: 2,
            elapsed_ms: 100,
        });
        assert_eq!(
            serde_json::to_value(wait).unwrap(),
            serde_json::json!({"attempts": 2, "elapsed_ms": 100})
        );
    }

    #[test]
    fn animation_stops_when_failsafe_triggers_between_frames() {
        let positions = [(0, 0), (1, 1), (2, 2)];
        let checks = Cell::new(0);
        let mut moves = Vec::new();
        let result = execute_animation_frames(
            &positions,
            Duration::ZERO,
            |x, y| {
                moves.push((x, y));
                Ok(())
            },
            || {
                checks.set(checks.get() + 1);
                if checks.get() == 4 {
                    Err(Error::FailsafeTriggered("triggered".into()))
                } else {
                    Ok(())
                }
            },
            |_| Ok(()),
        );
        assert!(matches!(
            result,
            Err(Error::FailsafeTriggered(message)) if message == "triggered"
        ));
        assert_eq!(moves, vec![(0, 0), (1, 1)]);
        assert_eq!(checks.get(), 4);
    }

    #[test]
    fn animation_checks_after_last_frame_without_extra_sleep() {
        let positions = [(0, 0), (1, 1)];
        let checks = Cell::new(0);
        let sleeps = Cell::new(0);
        let result = execute_animation_frames(
            &positions,
            Duration::from_millis(1),
            |_, _| Ok(()),
            || {
                checks.set(checks.get() + 1);
                if checks.get() == 4 {
                    Err(Error::FailsafeTriggered("last frame triggered".into()))
                } else {
                    Ok(())
                }
            },
            |_| {
                sleeps.set(sleeps.get() + 1);
                Ok(())
            },
        );
        assert!(matches!(
            result,
            Err(Error::FailsafeTriggered(message)) if message == "last frame triggered"
        ));
        assert_eq!(checks.get(), 4);
        assert_eq!(sleeps.get(), 1);
    }

    use crate::engine::TEST_MUTATION_LOCK as EXECUTION_TEST_LOCK;

    fn recording_agent(backend: crate::platform::test::RecordingBackend) -> AgentHID {
        let mut agent = AgentHID::new();
        agent.mouse = crate::mouse::Mouse::with_test_backend(backend);
        agent.mouse_created = true;
        agent.test_runtime_ready = true;
        agent
    }

    fn act(action_id: &str, request: serde_json::Value) -> String {
        serde_json::json!({
            "action": "act",
            "action_id": action_id,
            "request": request
        })
        .to_string()
    }

    fn reports(backend: &crate::platform::test::RecordingBackend) -> Vec<Vec<u8>> {
        backend.reports.lock().unwrap().clone()
    }

    #[derive(Clone, Default)]
    struct FakeTargetProvider {
        state: std::sync::Arc<std::sync::Mutex<FakeTargetState>>,
    }

    #[derive(Default)]
    struct FakeTargetState {
        trees: std::collections::VecDeque<
            crate::error::Result<(crate::accessibility::UIElement, bool)>,
        >,
        calls: usize,
        cancel_after_tree: Option<String>,
    }

    impl crate::target::ElementTargetProvider for FakeTargetProvider {
        fn element_tree(
            &mut self,
            _window_id: &str,
            _depth: u32,
            _max_elements: usize,
        ) -> crate::error::Result<(crate::accessibility::UIElement, bool)> {
            let mut state = self.state.lock().unwrap();
            state.calls += 1;
            let tree = state.trees.pop_front().unwrap_or_else(|| {
                Err(Error::TargetStale(
                    "injected native element invalidation".into(),
                ))
            });
            if let Some(action_id) = state.cancel_after_tree.take() {
                AgentHID::cancel_action(&action_id);
            }
            tree
        }

        fn displays(&mut self) -> crate::error::Result<Vec<crate::geometry::DisplayInfo>> {
            Ok(vec![crate::geometry::DisplayInfo {
                id: "test".into(),
                bounds: crate::geometry::LogicalRect {
                    x: 0,
                    y: 0,
                    width: 500,
                    height: 500,
                },
                primary: true,
            }])
        }
    }

    fn fixture_element(
        name: &str,
        x: f64,
        y: f64,
        enabled: bool,
    ) -> crate::accessibility::UIElement {
        crate::accessibility::UIElement {
            role: "button".into(),
            native_role: Some("AXButton".into()),
            window_id: Some("42".into()),
            title: Some(name.into()),
            value: None,
            description: None,
            enabled: Some(enabled),
            focused: None,
            bounds: Some(crate::accessibility::Bounds {
                x,
                y,
                width: 20.0,
                height: 20.0,
            }),
            children: Vec::new(),
            actions: None,
        }
    }

    fn fixture_tree(
        children: Vec<crate::accessibility::UIElement>,
    ) -> crate::accessibility::UIElement {
        crate::accessibility::UIElement {
            role: "window".into(),
            native_role: Some("AXWindow".into()),
            window_id: Some("42".into()),
            title: Some("Fixture".into()),
            value: None,
            description: None,
            enabled: Some(true),
            focused: None,
            bounds: None,
            children,
            actions: None,
        }
    }

    fn targeted_agent(
        provider: FakeTargetProvider,
        backend: crate::platform::test::RecordingBackend,
    ) -> (
        AgentHID,
        std::sync::Arc<std::sync::Mutex<Vec<crate::screen::Position>>>,
    ) {
        let moves = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let mut agent = recording_agent(backend.clone());
        agent.keyboard = crate::keyboard::Keyboard::with_test_backend(backend);
        agent.keyboard_created = true;
        agent.test_element_target_provider = Some(Box::new(provider));
        agent.test_absolute_mouse_moves = Some(moves.clone());
        (agent, moves)
    }

    fn target_request(name: &str) -> serde_json::Value {
        serde_json::json!({
            "action": "click",
            "target": {"window_id": "42", "role": "button", "name": name}
        })
    }

    #[test]
    fn targeted_resolution_failures_emit_no_input_or_revision() {
        let _serial = EXECUTION_TEST_LOCK.lock().unwrap();
        for (name, tree, error) in [
            (
                "missing",
                Ok((fixture_tree(Vec::new()), false)),
                AgentErrorCode::TargetNotFound,
            ),
            (
                "ambiguous",
                Ok((
                    fixture_tree(vec![
                        fixture_element("Run", 10.0, 10.0, true),
                        fixture_element("Run", 100.0, 10.0, true),
                    ]),
                    false,
                )),
                AgentErrorCode::InvalidParams,
            ),
            (
                "truncated",
                Ok((
                    fixture_tree(vec![fixture_element("Run", 10.0, 10.0, true)]),
                    true,
                )),
                AgentErrorCode::InvalidParams,
            ),
            (
                "disabled",
                Ok((
                    fixture_tree(vec![fixture_element("Run", 10.0, 10.0, false)]),
                    false,
                )),
                AgentErrorCode::InvalidParams,
            ),
            (
                "off-display",
                Ok((
                    fixture_tree(vec![fixture_element("Run", 900.0, 10.0, true)]),
                    false,
                )),
                AgentErrorCode::InvalidParams,
            ),
            (
                "stale",
                Err(Error::TargetStale("native element disappeared".into())),
                AgentErrorCode::TargetStale,
            ),
        ] {
            let provider = FakeTargetProvider::default();
            provider.state.lock().unwrap().trees.push_back(tree);
            let backend = crate::platform::test::RecordingBackend::default();
            let (mut agent, moves) = targeted_agent(provider, backend.clone());
            let result = agent.execute_json(&act(name, target_request("Run")));
            assert_eq!(result.error, Some(error), "{name}: {result:?}");
            assert_eq!(agent.state_version, 0, "{name}");
            assert!(reports(&backend).is_empty(), "{name}");
            assert!(moves.lock().unwrap().is_empty(), "{name}");
            let receipt = result.receipt.unwrap();
            assert_eq!(receipt.state_version, 0, "{name}");
            assert_eq!(
                receipt.submission.status,
                crate::engine::SubmissionStatus::NotAttempted,
                "{name}"
            );
        }
    }

    #[test]
    fn targeted_clicks_resolve_fresh_names_and_positions() {
        let _serial = EXECUTION_TEST_LOCK.lock().unwrap();
        let provider = FakeTargetProvider::default();
        {
            let mut state = provider.state.lock().unwrap();
            state.trees.push_back(Ok((
                fixture_tree(vec![fixture_element("Run", 10.0, 20.0, true)]),
                false,
            )));
            state.trees.push_back(Ok((
                fixture_tree(vec![fixture_element("Renamed", 200.0, 20.0, true)]),
                false,
            )));
            state.trees.push_back(Ok((
                fixture_tree(vec![fixture_element("Run", 300.0, 20.0, true)]),
                false,
            )));
        }
        let backend = crate::platform::test::RecordingBackend::default();
        let (mut agent, moves) = targeted_agent(provider.clone(), backend.clone());
        assert!(
            agent
                .execute_json(&act("target-old", target_request("Run")))
                .success
        );
        let first = moves.lock().unwrap()[0];
        assert_eq!((first.x, first.y), (20, 30));

        let renamed = agent.execute_json(&act("target-renamed", target_request("Run")));
        assert_eq!(renamed.error, Some(AgentErrorCode::TargetNotFound));
        assert_eq!(agent.state_version, 1);
        assert_eq!(reports(&backend).len(), 2);
        assert_eq!(moves.lock().unwrap().len(), 1);

        assert!(
            agent
                .execute_json(&act("target-moved", target_request("Run")))
                .success
        );
        let second = moves.lock().unwrap()[1];
        assert_eq!((second.x, second.y), (310, 30));
        assert_eq!(agent.state_version, 2);
        assert_eq!(provider.state.lock().unwrap().calls, 3);
    }

    #[test]
    fn targeted_type_clicks_before_keyboard_and_preserves_partial_submission() {
        let _serial = EXECUTION_TEST_LOCK.lock().unwrap();
        let request = serde_json::json!({
            "action": "type",
            "text": "A",
            "target": {"window_id": "42", "role": "text_field", "name": "Input"}
        });
        let provider = FakeTargetProvider::default();
        provider.state.lock().unwrap().trees.push_back(Ok((
            fixture_tree(vec![crate::accessibility::UIElement {
                native_role: Some("AXTextField".into()),
                role: "text_field".into(),
                title: Some("Input".into()),
                ..fixture_element("Input", 30.0, 40.0, true)
            }]),
            false,
        )));
        let backend = crate::platform::test::RecordingBackend::default();
        let (mut agent, moves) = targeted_agent(provider, backend.clone());
        let result = agent.execute_json(&act("target-type-order", request.clone()));
        assert!(result.success, "{result:?}");
        let point = moves.lock().unwrap()[0];
        assert_eq!((point.x, point.y), (40, 50));
        let normal_reports = reports(&backend);
        assert_eq!(normal_reports.len(), 6);
        assert!(normal_reports[..2].iter().all(|report| report.len() == 4));
        assert!(normal_reports[2..].iter().all(|report| report.len() == 8));
        assert_eq!(normal_reports[0][0], crate::MouseButton::LEFT.bits());
        assert_eq!(normal_reports[1][0], 0);

        let provider = FakeTargetProvider::default();
        provider.state.lock().unwrap().trees.push_back(Ok((
            fixture_tree(vec![crate::accessibility::UIElement {
                native_role: Some("AXTextField".into()),
                role: "text_field".into(),
                title: Some("Input".into()),
                ..fixture_element("Input", 30.0, 40.0, true)
            }]),
            false,
        )));
        let backend = crate::platform::test::RecordingBackend::failing(2);
        let (mut agent, _) = targeted_agent(provider, backend.clone());
        let result = agent.execute_json(&act("target-type-partial", request));
        assert!(!result.success, "{result:?}");
        let receipt = result.receipt.unwrap();
        assert_eq!(receipt.state_version, 1);
        assert_eq!(
            receipt.submission.status,
            crate::engine::SubmissionStatus::Partial
        );
        assert_eq!(receipt.cleanup.status, crate::engine::CleanupStatus::Passed);
        assert_eq!(reports(&backend)[..2].len(), 2);
    }

    #[test]
    fn targeted_click_verification_failure_keeps_the_click_receipt() {
        let _serial = EXECUTION_TEST_LOCK.lock().unwrap();
        let provider = FakeTargetProvider::default();
        provider.state.lock().unwrap().trees.push_back(Ok((
            fixture_tree(vec![fixture_element("Run", 10.0, 10.0, true)]),
            false,
        )));
        let backend = crate::platform::test::RecordingBackend::default();
        let (mut agent, moves) = targeted_agent(provider, backend.clone());
        let cursor = crate::screen::position().unwrap();
        let mismatch = if cursor.x == i32::MAX {
            i32::MIN
        } else {
            cursor.x + 1
        };
        let request = serde_json::json!({
            "action": "act",
            "action_id": "target-wrong-verifier",
            "request": target_request("Run"),
            "verify": {"condition": {"cursor": {"x": mismatch}}, "timeout_ms": 0}
        })
        .to_string();
        let result = agent.execute_json(&request);
        assert_eq!(result.error, Some(AgentErrorCode::VerificationFailed));
        assert_eq!(moves.lock().unwrap().len(), 1);
        assert!(reports(&backend).len() >= 2);
        let receipt = result.receipt.unwrap();
        assert_eq!(receipt.state_version, 1);
        assert_eq!(
            receipt.submission.status,
            crate::engine::SubmissionStatus::Emitted
        );
        assert_eq!(
            receipt.verification.status,
            crate::engine::VerificationStatus::Failed
        );
    }

    #[test]
    fn act_condition_verification_failure_preserves_submission_and_revision() {
        let _serial = EXECUTION_TEST_LOCK.lock().unwrap();
        let backend = crate::platform::test::RecordingBackend::default();
        let mut agent = recording_agent(backend.clone());
        let cursor = crate::screen::position().unwrap();
        let mismatch = if cursor.x == i32::MAX {
            i32::MIN
        } else {
            cursor.x + 1
        };
        let request = serde_json::json!({
            "action": "act",
            "action_id": "test-condition-verification",
            "request": {"action": "mouse_move", "x": 300, "y": 0},
            "verify": {
                "condition": {"cursor": {"x": mismatch}},
                "timeout_ms": 0
            }
        })
        .to_string();
        let result = agent.execute_json(&request);
        assert_eq!(result.error, Some(AgentErrorCode::VerificationFailed));
        let receipt = result.receipt.unwrap();
        assert_eq!(receipt.state_version, 1);
        assert_eq!(
            receipt.submission.status,
            crate::engine::SubmissionStatus::Emitted
        );
        assert_eq!(
            receipt.verification.status,
            crate::engine::VerificationStatus::Failed
        );
        assert_eq!(receipt.cleanup.status, crate::engine::CleanupStatus::Passed);
        assert!(!reports(&backend).is_empty());
    }

    #[test]
    fn act_cancel_before_emit_neutralizes_without_marking_submission() {
        let _serial = EXECUTION_TEST_LOCK.lock().unwrap();
        let backend = crate::platform::test::RecordingBackend::default();
        let mut agent = recording_agent(backend.clone());
        let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
        agent.test_act_barrier = Some(barrier.clone());
        let worker = std::thread::spawn(move || {
            agent.execute_json(&act(
                "test-cancel-before-emit",
                serde_json::json!({
                    "action": "mouse_down", "button": "left"
                }),
            ))
        });
        barrier.wait();
        let cancel = AgentHID::cancel_action("test-cancel-before-emit");
        assert_eq!(
            cancel.cancel.unwrap().status,
            crate::engine::CancelStatus::Signalled
        );
        barrier.wait();
        let result = worker.join().unwrap();
        assert_eq!(result.error, Some(AgentErrorCode::Cancelled));
        let receipt = result.receipt.unwrap();
        assert_eq!(receipt.state_version, 0);
        assert_eq!(
            receipt.submission.status,
            crate::engine::SubmissionStatus::NotAttempted
        );
        assert_eq!(
            receipt.cleanup.status,
            crate::engine::CleanupStatus::NotNeeded
        );
        let reports = reports(&backend);
        assert!(!reports.is_empty());
        assert!(reports.iter().all(|report| report[0] == 0));
        assert_eq!(
            AgentHID::cancel_action("test-cancel-before-emit")
                .cancel
                .unwrap()
                .status,
            crate::engine::CancelStatus::NotActive
        );
    }

    #[test]
    fn act_cancellation_during_long_click_releases_the_button() {
        let _serial = EXECUTION_TEST_LOCK.lock().unwrap();
        let backend = crate::platform::test::RecordingBackend::default();
        let mut agent = recording_agent(backend.clone());
        let worker = std::thread::spawn(move || {
            agent.execute_json(&act(
                "test-cancel-long-click",
                serde_json::json!({
                    "action": "long_click", "duration": 5000
                }),
            ))
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        while reports(&backend).is_empty() {
            assert!(
                std::time::Instant::now() < deadline,
                "mouse press was not emitted"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            AgentHID::cancel_action("test-cancel-long-click")
                .cancel
                .unwrap()
                .status,
            crate::engine::CancelStatus::Signalled
        );
        let result = worker.join().unwrap();
        assert_eq!(result.error, Some(AgentErrorCode::Cancelled));
        let receipt = result.receipt.unwrap();
        assert_eq!(
            receipt.submission.status,
            crate::engine::SubmissionStatus::Emitted
        );
        assert_eq!(receipt.cleanup.status, crate::engine::CleanupStatus::Passed);
        let reports = reports(&backend);
        assert!(reports.len() >= 2);
        assert_eq!(reports.first().unwrap()[0], crate::MouseButton::LEFT.bits());
        assert_eq!(reports.last().unwrap()[0], 0);
    }

    #[test]
    fn act_reports_partial_submission_and_preserves_cleanup() {
        let _serial = EXECUTION_TEST_LOCK.lock().unwrap();
        let backend = crate::platform::test::RecordingBackend::failing(1);
        let mut agent = recording_agent(backend.clone());
        let result = agent.execute_json(&act(
            "test-partial",
            serde_json::json!({
                "action": "mouse_move", "x": 300, "y": 0
            }),
        ));
        assert!(!result.success);
        let receipt = result.receipt.unwrap();
        assert_eq!(
            receipt.submission.status,
            crate::engine::SubmissionStatus::Partial
        );
        assert_eq!(receipt.cleanup.status, crate::engine::CleanupStatus::Passed);
        assert_eq!(receipt.state_version, 1);
        let reports = reports(&backend);
        assert_eq!(reports.len(), 2);
        assert_eq!(reports.last().unwrap()[0], 0);
    }

    #[test]
    fn act_distinguishes_unknown_submission_and_cleanup_failure() {
        let _serial = EXECUTION_TEST_LOCK.lock().unwrap();
        let backend = crate::platform::test::RecordingBackend::failing(0);
        let mut agent = recording_agent(backend);
        let result = agent.execute_json(&act(
            "test-unknown",
            serde_json::json!({
                "action": "mouse_down", "button": "left"
            }),
        ));
        assert!(!result.success);
        assert_eq!(
            result.receipt.unwrap().submission.status,
            crate::engine::SubmissionStatus::Unknown
        );

        let backend = crate::platform::test::RecordingBackend::failing_always();
        let mut agent = recording_agent(backend);
        let result = agent.execute_json(&act(
            "test-cleanup-failure",
            serde_json::json!({
                "action": "mouse_down", "button": "left"
            }),
        ));
        assert!(!result.success);
        assert!(result
            .message
            .unwrap()
            .contains("input cleanup also failed"));
        let receipt = result.receipt.unwrap();
        assert_eq!(
            receipt.submission.status,
            crate::engine::SubmissionStatus::Unknown
        );
        assert_eq!(receipt.cleanup.status, crate::engine::CleanupStatus::Failed);
    }

    #[test]
    fn act_rejects_busy_and_stale_requests_before_mutation() {
        let _serial = EXECUTION_TEST_LOCK.lock().unwrap();
        let backend = crate::platform::test::RecordingBackend::default();
        let mut agent = recording_agent(backend.clone());
        let active = crate::engine::ActiveAction::register(
            "test-duplicate",
            crate::engine::CancellationToken::default(),
        )
        .unwrap();
        let result = agent.execute_json(&act(
            "test-duplicate",
            serde_json::json!({
                "action": "mouse_down"
            }),
        ));
        assert_eq!(result.error, Some(AgentErrorCode::Busy));
        assert!(reports(&backend).is_empty());
        drop(active);

        let gate = crate::engine::MutationGuard::try_acquire().unwrap();
        let result = agent.execute_json(&act(
            "test-busy",
            serde_json::json!({
                "action": "mouse_down"
            }),
        ));
        assert_eq!(result.error, Some(AgentErrorCode::Busy));
        assert!(reports(&backend).is_empty());
        drop(gate);

        let result = agent.execute_json(
            &serde_json::json!({
                "action": "act",
                "action_id": "test-stale",
                "request": {"action": "mouse_down"},
                "preconditions": {"state_version": 1}
            })
            .to_string(),
        );
        assert_eq!(result.error, Some(AgentErrorCode::TargetStale));
        assert_eq!(result.receipt.unwrap().state_version, 0);
        assert!(reports(&backend).is_empty());
    }

    #[test]
    fn dropping_agent_releases_successfully_held_buttons() {
        let _serial = EXECUTION_TEST_LOCK.lock().unwrap();
        let backend = crate::platform::test::RecordingBackend::default();
        let mut agent = recording_agent(backend.clone());
        let result = agent.execute_json(&act(
            "test-held-drop",
            serde_json::json!({
                "action": "mouse_down", "button": "left"
            }),
        ));
        assert!(result.success);
        assert_eq!(
            reports(&backend).last().unwrap()[0],
            crate::MouseButton::LEFT.bits()
        );
        drop(agent);
        assert_eq!(reports(&backend).last().unwrap()[0], 0);
        assert!(backend.destroyed.load(std::sync::atomic::Ordering::SeqCst));
    }
}
