//! Agent v1 JSON wire format and compatibility aliases.

use crate::agent::{AgentAction, AgentErrorCode, AgentResult};
use crate::error::{Error, Result};
use serde::Deserialize;

#[derive(Debug)]
pub(crate) enum NormalizedAction {
    Action(AgentAction),
    Click {
        x: Option<i32>,
        y: Option<i32>,
        button: Option<String>,
        double: bool,
    },
    TargetedClick {
        target: crate::target::ElementTarget,
        button: Option<String>,
    },
    TargetedType {
        target: crate::target::ElementTarget,
        text: String,
        interval: Option<u64>,
    },
    TypeAt {
        x: i32,
        y: i32,
        text: String,
        interval: Option<u64>,
    },
    LongClick {
        x: Option<i32>,
        y: Option<i32>,
        button: Option<String>,
        duration: Option<u64>,
    },
    Swipe {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        duration: Option<u64>,
    },
    SwipeDirection(SwipeDirection),
    FindImage(PreparedFindImage),
    WaitFor {
        condition: crate::condition::Condition,
        wait: WaitOptions,
    },
    WaitForImage {
        image: PreparedFindImage,
        wait: WaitOptions,
    },
    DisplayList,
    Screenshot {
        display: Option<String>,
    },
    WindowList,
    Window(WindowRequest),
    WaitForWindow {
        target: crate::window::WindowTarget,
        wait: WaitOptions,
    },
    WaitForElement {
        role: Option<String>,
        title: Option<String>,
        wait: WaitOptions,
    },
    Validate(serde_json::Value),
    Capabilities,
    Preflight(serde_json::Value),
    Observe(crate::engine::ObservationScope),
    Act(ActRequest),
    Cancel {
        action_id: String,
    },
}

#[derive(Debug)]
pub(crate) struct ActRequest {
    pub action_id: String,
    pub request: Box<NormalizedAction>,
    pub preconditions: Option<crate::engine::ActPreconditions>,
    pub verify: Option<ActVerification>,
}

#[derive(Debug)]
pub(crate) enum ActVerification {
    Window(crate::engine::VerificationOptions),
    Condition {
        condition: crate::condition::Condition,
        wait: WaitOptions,
    },
}

impl ActVerification {
    pub(crate) fn validate(&self) -> Result<()> {
        match self {
            Self::Window(options) => options.validate(),
            Self::Condition { .. } => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct ImageRegion {
    pub x: i32,
    pub y: i32,
    pub width: u32,
    pub height: u32,
}

#[derive(Debug)]
struct FindImageRequest {
    template: String,
    threshold: Option<f64>,
    region: Option<ImageRegion>,
    display: Option<String>,
    scales: Option<Vec<f64>>,
    mask: Option<String>,
    max_matches: Option<usize>,
    nms_threshold: Option<f64>,
    diagnostics: bool,
}

#[derive(Debug)]
pub(crate) struct PreparedFindImage {
    pub template: crate::template::GrayImage,
    pub options: crate::template::MatchOptions,
    pub region: Option<ImageRegion>,
    pub display: Option<String>,
    pub include_matches: bool,
    pub diagnostics: bool,
}

#[derive(Debug, Clone, Copy)]
pub(crate) struct WaitOptions {
    pub timeout: std::time::Duration,
    pub poll_interval: std::time::Duration,
    pub diagnostics: bool,
}

impl WaitOptions {
    fn new(
        timeout_ms: Option<u64>,
        poll_interval_ms: Option<u64>,
        diagnostics: bool,
    ) -> Result<Self> {
        let timeout_ms = timeout_ms.unwrap_or(5_000);
        let poll_interval_ms = poll_interval_ms.unwrap_or(100);
        if timeout_ms > 300_000 {
            return Err(Error::InvalidAction(
                "timeout_ms must be between 0 and 300000".into(),
            ));
        }
        if !(1..=10_000).contains(&poll_interval_ms) {
            return Err(Error::InvalidAction(
                "poll_interval_ms must be between 1 and 10000".into(),
            ));
        }
        Ok(Self {
            timeout: std::time::Duration::from_millis(timeout_ms),
            poll_interval: std::time::Duration::from_millis(poll_interval_ms),
            diagnostics,
        })
    }
}

const MAX_BASE64_IMAGE_PAYLOAD: usize = 16 * 1024 * 1024;

fn decode_base64_png(encoded: &str, field: &str) -> Result<crate::template::GrayImage> {
    use base64::Engine;

    let max_encoded_len = MAX_BASE64_IMAGE_PAYLOAD.div_ceil(3) * 4;
    if encoded.len() > max_encoded_len {
        return Err(Error::InvalidAction(format!(
            "{field} exceeds the 16 MiB decoded payload limit"
        )));
    }
    let bytes = base64::engine::general_purpose::STANDARD
        .decode(encoded)
        .map_err(|error| {
            Error::InvalidAction(format!("{field} must be valid Base64 PNG data: {error}"))
        })?;
    if bytes.len() > MAX_BASE64_IMAGE_PAYLOAD {
        return Err(Error::InvalidAction(format!(
            "{field} exceeds the 16 MiB decoded payload limit"
        )));
    }
    crate::template::GrayImage::from_png_with_limit(&bytes, crate::template::MAX_TEMPLATE_PIXELS)
        .map_err(|error| {
            Error::InvalidAction(format!("{field} must be a supported PNG image: {error}"))
        })
}

fn prepare_find_image(request: FindImageRequest) -> Result<PreparedFindImage> {
    if request
        .region
        .is_some_and(|region| region.width == 0 || region.height == 0)
    {
        return Err(Error::InvalidAction(
            "Image region width and height must be greater than zero".into(),
        ));
    }
    if request.region.is_some() && request.display.is_some() {
        return Err(Error::InvalidAction(
            "Fields 'display' and 'region' are mutually exclusive".into(),
        ));
    }
    if request.display.as_deref().is_some_and(str::is_empty) {
        return Err(Error::InvalidAction("Display ID cannot be empty".into()));
    }
    let template = decode_base64_png(&request.template, "Template")?;
    let mask = request
        .mask
        .as_deref()
        .map(|mask| decode_base64_png(mask, "Mask"))
        .transpose()?;
    let include_matches = request
        .max_matches
        .is_some_and(|max_matches| max_matches > 1);
    let options = crate::template::MatchOptions {
        threshold: request.threshold.unwrap_or(0.8),
        scales: request.scales.unwrap_or_else(|| vec![1.0]),
        mask,
        max_matches: request.max_matches.unwrap_or(1),
        nms_threshold: request.nms_threshold.unwrap_or(0.3),
    };
    crate::template::validate_match_options(&template, &options)?;
    Ok(PreparedFindImage {
        template,
        options,
        region: request.region,
        display: request.display,
        include_matches,
        diagnostics: request.diagnostics,
    })
}

pub(crate) fn prepare_condition_image(
    image: crate::condition::ImageCondition,
) -> Result<(PreparedFindImage, bool)> {
    let exists = image.exists;
    let prepared = prepare_find_image(FindImageRequest {
        template: image.template,
        threshold: image.threshold,
        region: image.region,
        display: image.display,
        scales: image.scales,
        mask: image.mask,
        max_matches: image.max_matches,
        nms_threshold: image.nms_threshold,
        diagnostics: false,
    })?;
    Ok((prepared, exists))
}

#[derive(Debug)]
pub(crate) struct WindowRequest {
    pub operation: WindowOperation,
    pub id: Option<String>,
    pub title: Option<String>,
    pub x: Option<i32>,
    pub y: Option<i32>,
    pub width: Option<u32>,
    pub height: Option<u32>,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum WindowOperation {
    Focus,
    Minimize,
    Maximize,
    Move,
    Resize,
    Close,
}

#[derive(Debug, Clone, Copy)]
pub(crate) enum SwipeDirection {
    Up,
    Down,
    Left,
    Right,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum WireAction {
    Size,
    Position,
    FailsafeEnable,
    FailsafeDisable,
    FailsafeStatus,
    FailsafeReset,

    #[serde(rename = "move", alias = "mouse_move")]
    Move {
        x: i32,
        y: i32,
        #[serde(default)]
        duration: Option<u64>,
        #[serde(default)]
        tween: Option<String>,
    },
    #[serde(rename = "move_to", alias = "mouse_move_to")]
    MoveTo {
        x: i32,
        y: i32,
        #[serde(default)]
        duration: Option<u64>,
        #[serde(default)]
        tween: Option<String>,
    },
    #[serde(rename = "click", alias = "mouse_click")]
    Click {
        #[serde(default)]
        x: Option<i32>,
        #[serde(default)]
        y: Option<i32>,
        #[serde(default)]
        button: Option<String>,
        #[serde(default)]
        target: Option<crate::target::ElementTarget>,
    },
    #[serde(rename = "double_click", alias = "mouse_double_click")]
    DoubleClick {
        #[serde(default)]
        x: Option<i32>,
        #[serde(default)]
        y: Option<i32>,
        #[serde(default)]
        button: Option<String>,
    },
    LongClick {
        #[serde(default)]
        x: Option<i32>,
        #[serde(default)]
        y: Option<i32>,
        #[serde(default)]
        button: Option<String>,
        #[serde(default)]
        duration: Option<u64>,
    },
    MouseDown {
        #[serde(default)]
        button: Option<String>,
    },
    MouseUp {
        #[serde(default)]
        button: Option<String>,
    },
    #[serde(rename = "scroll", alias = "mouse_scroll")]
    Scroll {
        delta: i8,
    },
    #[serde(rename = "drag", alias = "mouse_drag")]
    Drag {
        x: i32,
        y: i32,
        #[serde(default)]
        button: Option<String>,
        #[serde(default)]
        duration: Option<u64>,
        #[serde(default)]
        tween: Option<String>,
    },
    #[serde(rename = "drag_to", alias = "mouse_drag_to")]
    DragTo {
        x: i32,
        y: i32,
        #[serde(default)]
        button: Option<String>,
        #[serde(default)]
        duration: Option<u64>,
        #[serde(default)]
        tween: Option<String>,
    },
    Swipe {
        x1: i32,
        y1: i32,
        x2: i32,
        y2: i32,
        #[serde(default)]
        duration: Option<u64>,
    },
    SwipeUp,
    SwipeDown,
    SwipeLeft,
    SwipeRight,

    Type {
        text: String,
        #[serde(default)]
        interval: Option<u64>,
        #[serde(default)]
        target: Option<crate::target::ElementTarget>,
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

    ScreenshotRegion {
        x: i32,
        y: i32,
        width: u32,
        height: u32,
    },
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
    FindImage {
        template: String,
        #[serde(default)]
        threshold: Option<f64>,
        #[serde(default)]
        region: Option<ImageRegion>,
        #[serde(default)]
        display: Option<String>,
        #[serde(default)]
        scales: Option<Vec<f64>>,
        #[serde(default)]
        mask: Option<String>,
        #[serde(default)]
        max_matches: Option<usize>,
        #[serde(default)]
        nms_threshold: Option<f64>,
        #[serde(default)]
        diagnostics: bool,
    },
    WaitFor {
        condition: crate::condition::WireCondition,
        #[serde(default)]
        timeout_ms: Option<u64>,
        #[serde(default)]
        poll_interval_ms: Option<u64>,
        #[serde(default)]
        diagnostics: bool,
    },
    WaitForImage {
        template: String,
        #[serde(default)]
        threshold: Option<f64>,
        #[serde(default)]
        region: Option<ImageRegion>,
        #[serde(default)]
        display: Option<String>,
        #[serde(default)]
        scales: Option<Vec<f64>>,
        #[serde(default)]
        mask: Option<String>,
        #[serde(default)]
        max_matches: Option<usize>,
        #[serde(default)]
        nms_threshold: Option<f64>,
        #[serde(default)]
        timeout_ms: Option<u64>,
        #[serde(default)]
        poll_interval_ms: Option<u64>,
        #[serde(default)]
        diagnostics: bool,
    },
    WaitForWindow {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        timeout_ms: Option<u64>,
        #[serde(default)]
        poll_interval_ms: Option<u64>,
        #[serde(default)]
        diagnostics: bool,
    },
    WaitForElement {
        #[serde(default)]
        role: Option<String>,
        #[serde(default)]
        title: Option<String>,
        #[serde(default)]
        timeout_ms: Option<u64>,
        #[serde(default)]
        poll_interval_ms: Option<u64>,
        #[serde(default)]
        diagnostics: bool,
    },
    Validate {
        request: serde_json::Value,
    },
    Capabilities,
    Preflight {
        request: serde_json::Value,
    },
    Observe {
        #[serde(default)]
        scope: Option<crate::engine::ObservationScope>,
    },
    Act {
        action_id: String,
        request: serde_json::Value,
        #[serde(default)]
        preconditions: Option<crate::engine::ActPreconditions>,
        #[serde(default)]
        verify: Option<crate::engine::ActVerificationOptions>,
    },
    Cancel {
        action_id: String,
    },
    DisplayList,
    Screenshot {
        #[serde(default)]
        display: Option<String>,
    },
    WindowList,
    WindowFocus {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        title: Option<String>,
    },
    WindowMinimize {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        title: Option<String>,
    },
    WindowMaximize {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        title: Option<String>,
    },
    WindowMove {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        title: Option<String>,
        x: i32,
        y: i32,
    },
    WindowResize {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        title: Option<String>,
        width: u32,
        height: u32,
    },
    WindowClose {
        #[serde(default)]
        id: Option<String>,
        #[serde(default)]
        title: Option<String>,
    },
}

pub(crate) fn parse(json: &str) -> std::result::Result<NormalizedAction, Box<AgentResult>> {
    let value: serde_json::Value = serde_json::from_str(json).map_err(|error| {
        Box::new(AgentResult::err(
            AgentErrorCode::InvalidJson,
            error.to_string(),
        ))
    })?;
    parse_value(value)
}

pub(crate) fn parse_value(
    value: serde_json::Value,
) -> std::result::Result<NormalizedAction, Box<AgentResult>> {
    let object = value.as_object().ok_or_else(|| {
        Box::new(AgentResult::err(
            AgentErrorCode::InvalidParams,
            "Agent action must be a JSON object",
        ))
    })?;
    let action = object
        .get("action")
        .and_then(serde_json::Value::as_str)
        .ok_or_else(|| {
            Box::new(AgentResult::err(
                AgentErrorCode::InvalidParams,
                "Field 'action' must be a string",
            ))
        })?;

    let Some(allowed_fields) = allowed_fields(action) else {
        return Err(Box::new(AgentResult::err(
            AgentErrorCode::UnsupportedAction,
            format!("Unsupported action: {action}"),
        )));
    };
    if let Some(field) = object
        .keys()
        .find(|field| field.as_str() != "action" && !allowed_fields.contains(&field.as_str()))
    {
        return Err(Box::new(AgentResult::err(
            AgentErrorCode::InvalidParams,
            format!("Unknown field '{field}' for action '{action}'"),
        )));
    }

    let wire: WireAction = serde_json::from_value(value).map_err(|error| {
        Box::new(AgentResult::err(
            AgentErrorCode::InvalidParams,
            error.to_string(),
        ))
    })?;
    normalize(wire).map_err(|error| Box::new(AgentResult::from_error(error)))
}

fn allowed_fields(action: &str) -> Option<&'static [&'static str]> {
    Some(match action {
        "size" | "position" | "failsafe_enable" | "failsafe_disable" | "failsafe_status"
        | "failsafe_reset" | "swipe_up" | "swipe_down" | "swipe_left" | "swipe_right"
        | "display_list" | "window_list" | "capabilities" => &[],
        "screenshot" => &["display"],
        "move" | "mouse_move" | "move_to" | "mouse_move_to" => &["x", "y", "duration", "tween"],
        "click" | "mouse_click" => &["x", "y", "button", "target"],
        "double_click" | "mouse_double_click" => &["x", "y", "button"],
        "long_click" => &["x", "y", "button", "duration"],
        "mouse_down" | "mouse_up" => &["button"],
        "scroll" | "mouse_scroll" => &["delta"],
        "drag" | "mouse_drag" | "drag_to" | "mouse_drag_to" => {
            &["x", "y", "button", "duration", "tween"]
        }
        "swipe" => &["x1", "y1", "x2", "y2", "duration"],
        "type" => &["text", "interval", "target"],
        "key_press" | "key_down" | "key_up" => &["key"],
        "key_combo" => &["modifiers", "key"],
        "gamepad_press" | "gamepad_release" => &["button"],
        "gamepad_left_stick" | "gamepad_right_stick" => &["x", "y"],
        "gamepad_triggers" => &["left", "right"],
        "screenshot_region" => &["x", "y", "width", "height"],
        "get_ui_tree" => &["depth", "app"],
        "find_ui_element" => &["role", "title"],
        "find_image" => &[
            "template",
            "threshold",
            "region",
            "display",
            "scales",
            "mask",
            "max_matches",
            "nms_threshold",
            "diagnostics",
        ],
        "wait_for" => &["condition", "timeout_ms", "poll_interval_ms", "diagnostics"],
        "wait_for_image" => &[
            "template",
            "threshold",
            "region",
            "display",
            "scales",
            "mask",
            "max_matches",
            "nms_threshold",
            "timeout_ms",
            "poll_interval_ms",
            "diagnostics",
        ],
        "wait_for_window" => &[
            "id",
            "title",
            "timeout_ms",
            "poll_interval_ms",
            "diagnostics",
        ],
        "wait_for_element" => &[
            "role",
            "title",
            "timeout_ms",
            "poll_interval_ms",
            "diagnostics",
        ],
        "validate" | "preflight" => &["request"],
        "observe" => &["scope"],
        "act" => &["action_id", "request", "preconditions", "verify"],
        "cancel" => &["action_id"],
        "window_focus" | "window_minimize" | "window_maximize" | "window_close" => &["id", "title"],
        "window_move" => &["id", "title", "x", "y"],
        "window_resize" => &["id", "title", "width", "height"],
        _ => return None,
    })
}

fn normalize(action: WireAction) -> Result<NormalizedAction> {
    use NormalizedAction as Normalized;
    use WireAction as Wire;

    Ok(match action {
        Wire::Size => Normalized::Action(AgentAction::Size),
        Wire::Position => Normalized::Action(AgentAction::Position),
        Wire::FailsafeEnable => Normalized::Action(AgentAction::FailsafeEnable),
        Wire::FailsafeDisable => Normalized::Action(AgentAction::FailsafeDisable),
        Wire::FailsafeStatus => Normalized::Action(AgentAction::FailsafeStatus),
        Wire::FailsafeReset => Normalized::Action(AgentAction::FailsafeReset),
        Wire::Move {
            x,
            y,
            duration,
            tween,
        } => Normalized::Action(AgentAction::MouseMove {
            x,
            y,
            duration,
            tween,
        }),
        Wire::MoveTo {
            x,
            y,
            duration,
            tween,
        } => Normalized::Action(AgentAction::MouseMoveTo {
            x,
            y,
            duration,
            tween,
        }),
        Wire::Click {
            x,
            y,
            button,
            target,
        } => {
            if let Some(target) = target {
                if x.is_some() || y.is_some() {
                    return Err(Error::InvalidAction(
                        "Field 'target' is mutually exclusive with 'x' and 'y'".into(),
                    ));
                }
                Normalized::TargetedClick { target, button }
            } else {
                Normalized::Click {
                    x,
                    y,
                    button,
                    double: false,
                }
            }
        }
        Wire::DoubleClick { x, y, button } => Normalized::Click {
            x,
            y,
            button,
            double: true,
        },
        Wire::LongClick {
            x,
            y,
            button,
            duration,
        } => Normalized::LongClick {
            x,
            y,
            button,
            duration,
        },
        Wire::MouseDown { button } => Normalized::Action(AgentAction::MouseDown { button }),
        Wire::MouseUp { button } => Normalized::Action(AgentAction::MouseUp { button }),
        Wire::Scroll { delta } => Normalized::Action(AgentAction::MouseScroll { delta }),
        Wire::Drag {
            x,
            y,
            button,
            duration,
            tween,
        } => Normalized::Action(AgentAction::MouseDrag {
            x,
            y,
            button,
            duration,
            tween,
        }),
        Wire::DragTo {
            x,
            y,
            button,
            duration,
            tween,
        } => Normalized::Action(AgentAction::MouseDragTo {
            x,
            y,
            button,
            duration,
            tween,
        }),
        Wire::Swipe {
            x1,
            y1,
            x2,
            y2,
            duration,
        } => Normalized::Swipe {
            x1,
            y1,
            x2,
            y2,
            duration,
        },
        Wire::SwipeUp => Normalized::SwipeDirection(SwipeDirection::Up),
        Wire::SwipeDown => Normalized::SwipeDirection(SwipeDirection::Down),
        Wire::SwipeLeft => Normalized::SwipeDirection(SwipeDirection::Left),
        Wire::SwipeRight => Normalized::SwipeDirection(SwipeDirection::Right),
        Wire::Type {
            text,
            interval,
            target,
        } => match target {
            Some(target) => Normalized::TargetedType {
                target,
                text,
                interval,
            },
            None => Normalized::Action(AgentAction::Type { text, interval }),
        },
        Wire::KeyPress { key } => Normalized::Action(AgentAction::KeyPress { key }),
        Wire::KeyDown { key } => Normalized::Action(AgentAction::KeyDown { key }),
        Wire::KeyUp { key } => Normalized::Action(AgentAction::KeyUp { key }),
        Wire::KeyCombo { modifiers, key } => {
            Normalized::Action(AgentAction::KeyCombo { modifiers, key })
        }
        Wire::GamepadPress { button } => Normalized::Action(AgentAction::GamepadPress { button }),
        Wire::GamepadRelease { button } => {
            Normalized::Action(AgentAction::GamepadRelease { button })
        }
        Wire::GamepadLeftStick { x, y } => {
            Normalized::Action(AgentAction::GamepadLeftStick { x, y })
        }
        Wire::GamepadRightStick { x, y } => {
            Normalized::Action(AgentAction::GamepadRightStick { x, y })
        }
        Wire::GamepadTriggers { left, right } => {
            Normalized::Action(AgentAction::GamepadTriggers { left, right })
        }
        Wire::Screenshot { display } => Normalized::Screenshot { display },
        Wire::DisplayList => Normalized::DisplayList,
        Wire::ScreenshotRegion {
            x,
            y,
            width,
            height,
        } => Normalized::Action(AgentAction::ScreenshotRegion {
            x,
            y,
            width,
            height,
        }),
        Wire::GetUiTree { depth, app } => Normalized::Action(AgentAction::GetUiTree { depth, app }),
        Wire::FindUiElement { role, title } => {
            Normalized::Action(AgentAction::FindUiElement { role, title })
        }
        Wire::FindImage {
            template,
            threshold,
            region,
            display,
            scales,
            mask,
            max_matches,
            nms_threshold,
            diagnostics,
        } => Normalized::FindImage(prepare_find_image(FindImageRequest {
            template,
            threshold,
            region,
            display,
            scales,
            mask,
            max_matches,
            nms_threshold,
            diagnostics,
        })?),
        Wire::WaitFor {
            condition,
            timeout_ms,
            poll_interval_ms,
            diagnostics,
        } => Normalized::WaitFor {
            condition: crate::condition::Condition::from_wire(condition)?,
            wait: WaitOptions::new(timeout_ms, poll_interval_ms, diagnostics)?,
        },
        Wire::WaitForImage {
            template,
            threshold,
            region,
            display,
            scales,
            mask,
            max_matches,
            nms_threshold,
            timeout_ms,
            poll_interval_ms,
            diagnostics,
        } => Normalized::WaitForImage {
            image: prepare_find_image(FindImageRequest {
                template,
                threshold,
                region,
                display,
                scales,
                mask,
                max_matches,
                nms_threshold,
                diagnostics: false,
            })?,
            wait: WaitOptions::new(timeout_ms, poll_interval_ms, diagnostics)?,
        },
        Wire::WaitForWindow {
            id,
            title,
            timeout_ms,
            poll_interval_ms,
            diagnostics,
        } => Normalized::WaitForWindow {
            target: crate::window::WindowTarget::new(id, title)?,
            wait: WaitOptions::new(timeout_ms, poll_interval_ms, diagnostics)?,
        },
        Wire::WaitForElement {
            role,
            title,
            timeout_ms,
            poll_interval_ms,
            diagnostics,
        } => Normalized::WaitForElement {
            role,
            title,
            wait: WaitOptions::new(timeout_ms, poll_interval_ms, diagnostics)?,
        },
        Wire::Validate { request } => Normalized::Validate(request),
        Wire::Capabilities => Normalized::Capabilities,
        Wire::Preflight { request } => Normalized::Preflight(request),
        Wire::Observe { scope } => Normalized::Observe(scope.unwrap_or_default()),
        Wire::Act {
            action_id,
            request,
            preconditions,
            verify,
        } => {
            let request = parse_value(request).map_err(|result| {
                Error::InvalidAction(
                    result
                        .message
                        .clone()
                        .unwrap_or_else(|| "Invalid act request".into()),
                )
            })?;
            let verify = verify
                .map(|verify| -> Result<ActVerification> {
                    match verify {
                        crate::engine::ActVerificationOptions::Window(options) => {
                            options.validate()?;
                            Ok(ActVerification::Window(options))
                        }
                        crate::engine::ActVerificationOptions::Condition(options) => {
                            options.validate()?;
                            let wait = options.wait_options();
                            Ok(ActVerification::Condition {
                                condition: crate::condition::Condition::from_wire(
                                    options.condition,
                                )?,
                                wait,
                            })
                        }
                    }
                })
                .transpose()?;
            Normalized::Act(ActRequest {
                action_id,
                request: Box::new(request),
                preconditions,
                verify,
            })
        }
        Wire::Cancel { action_id } => Normalized::Cancel { action_id },
        Wire::WindowList => Normalized::WindowList,
        Wire::WindowFocus { id, title } => window_request(WindowOperation::Focus, id, title),
        Wire::WindowMinimize { id, title } => window_request(WindowOperation::Minimize, id, title),
        Wire::WindowMaximize { id, title } => window_request(WindowOperation::Maximize, id, title),
        Wire::WindowMove { id, title, x, y } => Normalized::Window(WindowRequest {
            operation: WindowOperation::Move,
            id,
            title,
            x: Some(x),
            y: Some(y),
            width: None,
            height: None,
        }),
        Wire::WindowResize {
            id,
            title,
            width,
            height,
        } => Normalized::Window(WindowRequest {
            operation: WindowOperation::Resize,
            id,
            title,
            x: None,
            y: None,
            width: Some(width),
            height: Some(height),
        }),
        Wire::WindowClose { id, title } => window_request(WindowOperation::Close, id, title),
    })
}

fn window_request(
    operation: WindowOperation,
    id: Option<String>,
    title: Option<String>,
) -> NormalizedAction {
    NormalizedAction::Window(WindowRequest {
        operation,
        id,
        title,
        x: None,
        y: None,
        width: None,
        height: None,
    })
}
