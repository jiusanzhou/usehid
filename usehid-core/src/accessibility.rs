//! Accessibility UI tree retrieval
//!
//! Cross-platform access to the OS accessibility API to retrieve UI element trees.

use crate::error::{Error, Result};
use serde::{Deserialize, Serialize};

/// A UI element from the accessibility tree.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UIElement {
    pub role: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub native_role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub enabled: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub focused: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bounds: Option<Bounds>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub children: Vec<UIElement>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub actions: Option<Vec<String>>,
}

/// Bounding rectangle for a UI element.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Bounds {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Get the UI tree from the focused window (or a specific app).
///
/// `depth` limits traversal depth (None = unlimited).
/// `app` targets a specific application by name (None = focused app).
pub fn get_ui_tree(depth: Option<u32>, app: Option<&str>) -> Result<UIElement> {
    platform::get_ui_tree(depth, app)
}

const DEFAULT_OBSERVED_DEPTH: u32 = 3;
const DEFAULT_OBSERVED_MAX_ELEMENTS: usize = 200;

#[derive(Debug, Clone)]
struct UITreeOptions {
    depth: u32,
    max_elements: usize,
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    app: Option<String>,
}

impl UITreeOptions {
    fn validate(&self) -> Result<()> {
        if !(1..=8).contains(&self.depth) {
            return Err(Error::InvalidAction(format!(
                "UI tree depth must be between 1 and 8, got {}",
                self.depth
            )));
        }
        if !(1..=1000).contains(&self.max_elements) {
            return Err(Error::InvalidAction(format!(
                "UI tree max_elements must be between 1 and 1000, got {}",
                self.max_elements
            )));
        }
        Ok(())
    }
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
#[derive(Debug)]
struct TraversalState {
    max_elements: usize,
    element_count: usize,
    truncated: bool,
}

#[cfg(any(target_os = "macos", target_os = "windows", test))]
impl TraversalState {
    fn new(max_elements: usize) -> Self {
        Self {
            max_elements,
            element_count: 0,
            truncated: false,
        }
    }
}

/// Build a preorder UI tree without materializing nodes outside either budget.
#[cfg(any(target_os = "macos", target_os = "windows", test))]
fn build_bounded_tree<N, R, C>(
    node: &N,
    current_depth: u32,
    max_depth: u32,
    state: &mut TraversalState,
    read: &mut R,
    children: &mut C,
) -> Result<UIElement>
where
    R: FnMut(&N) -> Result<UIElement>,
    C: FnMut(&N, &UIElement) -> Result<Vec<N>>,
{
    debug_assert!(state.element_count < state.max_elements);

    let mut element = read(node)?;
    element.children.clear();
    state.element_count += 1;

    // Inspect immediate children even at a limit so truncation describes nodes
    // that actually exist rather than merely reporting that a limit was reached.
    let child_nodes = children(node, &element)?;
    if current_depth >= max_depth {
        state.truncated |= !child_nodes.is_empty();
        return Ok(element);
    }

    for child in child_nodes {
        if state.element_count >= state.max_elements {
            state.truncated = true;
            break;
        }
        element.children.push(build_bounded_tree(
            &child,
            current_depth + 1,
            max_depth,
            state,
            read,
            children,
        )?);
    }

    Ok(element)
}

/// Get a bounded UI tree and whether depth or the node budget omitted elements.
///
/// `None` selects a depth of 3 and a 200-element budget. Depth uses the same
/// convention as [`get_ui_tree`]: the root is at depth 0.
pub(crate) fn get_ui_tree_observed(
    depth: Option<u32>,
    max_elements: Option<usize>,
    app: Option<String>,
) -> Result<(UIElement, bool)> {
    let options = UITreeOptions {
        depth: depth.unwrap_or(DEFAULT_OBSERVED_DEPTH),
        max_elements: max_elements.unwrap_or(DEFAULT_OBSERVED_MAX_ELEMENTS),
        app,
    };
    options.validate()?;
    platform::get_ui_tree_observed(options)
}

/// Resolve a fresh bounded tree below one explicit native window.
#[allow(dead_code)]
pub(crate) fn get_ui_tree_for_target(
    window_id: &str,
    depth: u32,
    max_elements: usize,
) -> Result<(UIElement, bool)> {
    let options = UITreeOptions {
        depth,
        max_elements,
        app: None,
    };
    options.validate()?;
    platform::get_ui_tree_for_target(window_id, options)
}

#[cfg(target_os = "macos")]
pub(crate) fn check_permission() -> Result<()> {
    platform::check_permission()
}

/// Find UI elements matching the given role and/or title.
pub fn find_ui_element(role: Option<&str>, title: Option<&str>) -> Result<Vec<UIElement>> {
    let tree = platform::get_ui_tree(None, None)?;
    let mut results = Vec::new();
    find_matching(&tree, role, title, &mut results);
    Ok(results)
}

fn find_matching(
    element: &UIElement,
    role: Option<&str>,
    title: Option<&str>,
    results: &mut Vec<UIElement>,
) {
    let role_match = role.is_none_or(|r| element.role.eq_ignore_ascii_case(r));
    let title_match =
        title.is_none_or(|t| element.title.as_deref().is_some_and(|et| et.contains(t)));

    if role_match && title_match {
        // Return a copy without children to keep results flat
        results.push(UIElement {
            role: element.role.clone(),
            native_role: element.native_role.clone(),
            window_id: element.window_id.clone(),
            title: element.title.clone(),
            value: element.value.clone(),
            description: element.description.clone(),
            enabled: element.enabled,
            focused: element.focused,
            bounds: element.bounds.clone(),
            children: Vec::new(),
            actions: element.actions.clone(),
        });
    }

    for child in &element.children {
        find_matching(child, role, title, results);
    }
}

// =============================================================================
// macOS: Accessibility API (AX)
// =============================================================================
#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use std::ffi::c_void;
    use std::ptr;

    // AX types
    type AXUIElementRef = *mut c_void;
    type AXError = i32;
    type CFTypeRef = *const c_void;
    type CFStringRef = *const c_void;
    type CFAllocatorRef = *const c_void;
    type CFArrayRef = *const c_void;
    type CFIndex = isize;

    #[allow(non_camel_case_types)]
    type pid_t = i32;

    const AX_ERROR_SUCCESS: AXError = 0;
    const AX_ERROR_INVALID_UI_ELEMENT: AXError = -25202;
    const AX_ERROR_ATTRIBUTE_UNSUPPORTED: AXError = -25205;
    const AX_ERROR_NOT_IMPLEMENTED: AXError = -25208;
    const AX_ERROR_API_DISABLED: AXError = -25211;
    const AX_ERROR_NO_VALUE: AXError = -25212;

    #[link(name = "ApplicationServices", kind = "framework")]
    extern "C" {
        fn AXIsProcessTrusted() -> bool;
        fn AXUIElementCreateApplication(pid: pid_t) -> AXUIElementRef;
        fn AXUIElementCopyAttributeValue(
            element: AXUIElementRef,
            attribute: CFStringRef,
            value: *mut CFTypeRef,
        ) -> AXError;
        fn AXUIElementCopyActionNames(element: AXUIElementRef, names: *mut CFArrayRef) -> AXError;
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFRelease(cf: CFTypeRef);
        fn CFRetain(cf: CFTypeRef) -> CFTypeRef;
        fn CFStringCreateWithCString(
            alloc: CFAllocatorRef,
            c_str: *const i8,
            encoding: u32,
        ) -> CFStringRef;
        fn CFStringGetCStringPtr(string: CFStringRef, encoding: u32) -> *const u8;
        fn CFStringGetCString(
            string: CFStringRef,
            buffer: *mut u8,
            buffer_size: CFIndex,
            encoding: u32,
        ) -> bool;
        fn CFGetTypeID(cf: CFTypeRef) -> u64;
        fn CFStringGetTypeID() -> u64;
        fn CFBooleanGetTypeID() -> u64;
        fn CFBooleanGetValue(boolean: CFTypeRef) -> bool;
        fn CFArrayGetTypeID() -> u64;
        fn CFArrayGetCount(array: CFArrayRef) -> CFIndex;
        fn CFArrayGetValueAtIndex(array: CFArrayRef, idx: CFIndex) -> CFTypeRef;

        static kCFAllocatorDefault: CFAllocatorRef;
    }

    #[repr(C)]
    #[derive(Debug, Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Debug, Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    // AXValue types
    type AXValueRef = *mut c_void;
    type AXValueType = u32;
    const AX_VALUE_TYPE_CG_POINT: AXValueType = 1;
    const AX_VALUE_TYPE_CG_SIZE: AXValueType = 2;

    extern "C" {
        fn AXValueGetValue(
            value: AXValueRef,
            value_type: AXValueType,
            value_ptr: *mut c_void,
        ) -> bool;
    }

    const K_CF_STRING_ENCODING_UTF8: u32 = 0x08000100;

    fn cfstr(s: &str) -> CFStringRef {
        unsafe {
            let mut buf = s.as_bytes().to_vec();
            buf.push(0);
            CFStringCreateWithCString(
                kCFAllocatorDefault,
                buf.as_ptr() as *const i8,
                K_CF_STRING_ENCODING_UTF8,
            )
        }
    }

    fn cfstring_to_string(cf: CFStringRef) -> Option<String> {
        if cf.is_null() {
            return None;
        }
        unsafe {
            let ptr = CFStringGetCStringPtr(cf, K_CF_STRING_ENCODING_UTF8);
            if !ptr.is_null() {
                let cstr = std::ffi::CStr::from_ptr(ptr as *const i8);
                return Some(cstr.to_string_lossy().into_owned());
            }
            // Fallback: use CFStringGetCString
            let mut buf = [0u8; 1024];
            if CFStringGetCString(
                cf,
                buf.as_mut_ptr(),
                buf.len() as CFIndex,
                K_CF_STRING_ENCODING_UTF8,
            ) {
                let cstr = std::ffi::CStr::from_ptr(buf.as_ptr() as *const i8);
                Some(cstr.to_string_lossy().into_owned())
            } else {
                None
            }
        }
    }

    fn get_ax_string_attr(element: AXUIElementRef, attr: &str) -> Option<String> {
        unsafe {
            let key = cfstr(attr);
            let mut value: CFTypeRef = ptr::null();
            let err = AXUIElementCopyAttributeValue(element, key, &mut value);
            CFRelease(key as CFTypeRef);
            if err != AX_ERROR_SUCCESS || value.is_null() {
                return None;
            }
            if CFGetTypeID(value) == CFStringGetTypeID() {
                let result = cfstring_to_string(value as CFStringRef);
                CFRelease(value);
                result
            } else {
                CFRelease(value);
                None
            }
        }
    }

    fn get_ax_bool_attr(element: AXUIElementRef, attr: &str) -> Option<bool> {
        unsafe {
            let key = cfstr(attr);
            let mut value: CFTypeRef = ptr::null();
            let err = AXUIElementCopyAttributeValue(element, key, &mut value);
            CFRelease(key as CFTypeRef);
            if err != AX_ERROR_SUCCESS || value.is_null() {
                return None;
            }
            let result =
                (CFGetTypeID(value) == CFBooleanGetTypeID()).then(|| CFBooleanGetValue(value));
            CFRelease(value);
            result
        }
    }

    fn get_ax_bounds(element: AXUIElementRef) -> Option<Bounds> {
        unsafe {
            // Get position
            let pos_key = cfstr("AXPosition");
            let mut pos_value: CFTypeRef = ptr::null();
            let err = AXUIElementCopyAttributeValue(element, pos_key, &mut pos_value);
            CFRelease(pos_key as CFTypeRef);
            if err != AX_ERROR_SUCCESS || pos_value.is_null() {
                return None;
            }

            let mut point = CGPoint { x: 0.0, y: 0.0 };
            let ok = AXValueGetValue(
                pos_value as AXValueRef,
                AX_VALUE_TYPE_CG_POINT,
                &mut point as *mut CGPoint as *mut c_void,
            );
            CFRelease(pos_value);
            if !ok {
                return None;
            }

            // Get size
            let size_key = cfstr("AXSize");
            let mut size_value: CFTypeRef = ptr::null();
            let err = AXUIElementCopyAttributeValue(element, size_key, &mut size_value);
            CFRelease(size_key as CFTypeRef);
            if err != AX_ERROR_SUCCESS || size_value.is_null() {
                return None;
            }

            let mut size = CGSize {
                width: 0.0,
                height: 0.0,
            };
            let ok = AXValueGetValue(
                size_value as AXValueRef,
                AX_VALUE_TYPE_CG_SIZE,
                &mut size as *mut CGSize as *mut c_void,
            );
            CFRelease(size_value);
            if !ok {
                return None;
            }

            Some(Bounds {
                x: point.x,
                y: point.y,
                width: size.width,
                height: size.height,
            })
        }
    }

    fn get_ax_actions(element: AXUIElementRef) -> Option<Vec<String>> {
        unsafe {
            let mut names: CFArrayRef = ptr::null();
            let err = AXUIElementCopyActionNames(element, &mut names);
            if err != AX_ERROR_SUCCESS || names.is_null() {
                return None;
            }
            let count = CFArrayGetCount(names);
            if count == 0 {
                CFRelease(names as CFTypeRef);
                return None;
            }
            let mut result = Vec::new();
            for i in 0..count {
                let val = CFArrayGetValueAtIndex(names, i);
                if !val.is_null() {
                    if let Some(s) = cfstring_to_string(val as CFStringRef) {
                        result.push(s);
                    }
                }
            }
            CFRelease(names as CFTypeRef);
            if result.is_empty() {
                None
            } else {
                Some(result)
            }
        }
    }

    fn ax_children_are_missing(code: AXError) -> bool {
        matches!(
            code,
            AX_ERROR_ATTRIBUTE_UNSUPPORTED | AX_ERROR_NOT_IMPLEMENTED | AX_ERROR_NO_VALUE
        )
    }

    fn try_get_ax_children(
        element: AXUIElementRef,
        allow_missing: bool,
    ) -> Result<Vec<RetainedAXUIElement>> {
        unsafe {
            let key = cfstr("AXChildren");
            let mut value: CFTypeRef = ptr::null();
            let err = AXUIElementCopyAttributeValue(element, key, &mut value);
            CFRelease(key as CFTypeRef);
            if err != AX_ERROR_SUCCESS || value.is_null() {
                if !value.is_null() {
                    CFRelease(value);
                }
                return if err == AX_ERROR_SUCCESS || (allow_missing && ax_children_are_missing(err))
                {
                    Ok(Vec::new())
                } else {
                    Err(ax_error("Read children", err))
                };
            }
            if CFGetTypeID(value) != CFArrayGetTypeID() {
                CFRelease(value);
                return Err(Error::AccessibilityFailed(
                    "AXChildren did not return a CFArray".into(),
                ));
            }
            let count = CFArrayGetCount(value as CFArrayRef);
            let mut children = Vec::new();
            for index in 0..count {
                let child = CFArrayGetValueAtIndex(value as CFArrayRef, index);
                if !child.is_null() {
                    CFRetain(child);
                    children.push(RetainedAXUIElement(child as AXUIElementRef));
                }
            }
            // Each child now owns a retain, so the copied array can be released.
            CFRelease(value);
            Ok(children)
        }
    }

    fn get_ax_children(element: AXUIElementRef) -> Vec<RetainedAXUIElement> {
        try_get_ax_children(element, false).unwrap_or_default()
    }

    struct RetainedAXUIElement(AXUIElementRef);

    impl Drop for RetainedAXUIElement {
        fn drop(&mut self) {
            unsafe { CFRelease(self.0 as CFTypeRef) }
        }
    }

    fn read_ax_element(element: AXUIElementRef) -> UIElement {
        let native_role =
            get_ax_string_attr(element, "AXRole").unwrap_or_else(|| "unknown".to_string());
        UIElement {
            role: native_role.clone(),
            native_role: Some(native_role),
            window_id: None,
            title: get_ax_string_attr(element, "AXTitle"),
            value: get_ax_string_attr(element, "AXValue"),
            description: get_ax_string_attr(element, "AXDescription"),
            enabled: get_ax_bool_attr(element, "AXEnabled"),
            focused: get_ax_bool_attr(element, "AXFocused"),
            bounds: get_ax_bounds(element),
            children: Vec::new(),
            actions: get_ax_actions(element),
        }
    }

    fn build_tree(
        element: AXUIElementRef,
        current_depth: u32,
        max_depth: Option<u32>,
    ) -> UIElement {
        let mut result = read_ax_element(element);
        if max_depth.is_none_or(|d| current_depth < d) {
            result.children = get_ax_children(element)
                .into_iter()
                .map(|child| build_tree(child.0, current_depth + 1, max_depth))
                .collect();
        }
        result
    }

    /// Parse PID from lsappinfo output like: "pid"=822
    fn parse_lsappinfo_pid(output: &str) -> Option<pid_t> {
        for line in output.lines() {
            let line = line.trim();
            // Match pattern: "pid"=NNN or "pid" = NNN
            if line.contains("pid") {
                // Extract digits after '='
                if let Some(eq_pos) = line.find('=') {
                    let after_eq = line[eq_pos + 1..].trim();
                    if let Ok(pid) = after_eq.parse::<pid_t>() {
                        return Some(pid);
                    }
                }
            }
        }
        None
    }

    fn get_focused_app_pid() -> Result<pid_t> {
        // Use lsappinfo to get the frontmost app PID (no Accessibility permission needed)
        let front_output = std::process::Command::new("lsappinfo")
            .arg("front")
            .output()
            .map_err(|e| Error::AccessibilityFailed(format!("lsappinfo front failed: {}", e)))?;

        let asn = String::from_utf8_lossy(&front_output.stdout)
            .trim()
            .to_string();
        if asn.is_empty() {
            return Err(Error::AccessibilityFailed(
                "No frontmost application found".into(),
            ));
        }

        let info_output = std::process::Command::new("lsappinfo")
            .args(["info", "-only", "pid", &asn])
            .output()
            .map_err(|e| Error::AccessibilityFailed(format!("lsappinfo info failed: {}", e)))?;

        let info_str = String::from_utf8_lossy(&info_output.stdout);
        // Parse output like: "pid"=12345
        if let Some(pid) = parse_lsappinfo_pid(&info_str) {
            return Ok(pid);
        }

        // Fallback: try osascript (may require Accessibility permission)
        let output = std::process::Command::new("osascript")
            .args(["-e", "tell application \"System Events\" to unix id of first process whose frontmost is true"])
            .output()
            .map_err(|e| Error::AccessibilityFailed(format!("osascript failed: {}", e)))?;

        let pid_str = String::from_utf8_lossy(&output.stdout).trim().to_string();
        pid_str.parse::<pid_t>().map_err(|e| {
            Error::AccessibilityFailed(format!("Failed to parse PID '{}': {}", pid_str, e))
        })
    }

    fn get_app_pid_by_name(name: &str) -> Result<pid_t> {
        // Try lsappinfo first (no permission needed)
        let output = std::process::Command::new("lsappinfo")
            .args(["info", "-only", "pid", name])
            .output()
            .map_err(|e| Error::AccessibilityFailed(format!("lsappinfo failed: {}", e)))?;

        let info_str = String::from_utf8_lossy(&output.stdout);
        // Parse output like: "pid"=822
        if let Some(pid) = parse_lsappinfo_pid(&info_str) {
            return Ok(pid);
        }

        Err(Error::AccessibilityFailed(format!(
            "App '{}' not found or not running",
            name
        )))
    }

    pub(super) fn check_permission() -> Result<()> {
        if unsafe { AXIsProcessTrusted() } {
            Ok(())
        } else {
            Err(Error::PermissionDenied(
                "Accessibility permission is not granted".into(),
            ))
        }
    }

    fn ax_error(operation: &str, code: AXError) -> Error {
        if code == AX_ERROR_API_DISABLED {
            Error::PermissionDenied(format!(
                "{operation} failed because the Accessibility API is disabled"
            ))
        } else if code == AX_ERROR_INVALID_UI_ELEMENT {
            Error::TargetStale(format!(
                "{operation} failed because the native element is no longer valid"
            ))
        } else {
            Error::AccessibilityFailed(format!("{operation} failed with AX error {code}"))
        }
    }

    fn with_focused_window<T>(
        app: Option<&str>,
        build: impl FnOnce(RetainedAXUIElement) -> T,
    ) -> Result<T> {
        check_permission()?;

        let pid = match app {
            Some(name) => get_app_pid_by_name(name)?,
            None => get_focused_app_pid()?,
        };

        unsafe {
            let app_element = AXUIElementCreateApplication(pid);
            if app_element.is_null() {
                return Err(Error::AccessibilityFailed(
                    "Failed to create AXUIElement for app".into(),
                ));
            }

            // Get the focused window of the app
            let key = cfstr("AXFocusedWindow");
            let mut window: CFTypeRef = ptr::null();
            let err = AXUIElementCopyAttributeValue(app_element, key, &mut window);
            CFRelease(key as CFTypeRef);

            if err != AX_ERROR_SUCCESS {
                if !window.is_null() {
                    CFRelease(window);
                }
                CFRelease(app_element as CFTypeRef);
                return Err(ax_error("Read focused window", err));
            }
            if window.is_null() {
                CFRelease(app_element as CFTypeRef);
                return Err(Error::AccessibilityFailed(
                    "Read focused window returned a null AXUIElement".into(),
                ));
            }

            let result = build(RetainedAXUIElement(window as AXUIElementRef));
            CFRelease(app_element as CFTypeRef);
            Ok(result)
        }
    }

    pub fn get_ui_tree(depth: Option<u32>, app: Option<&str>) -> Result<UIElement> {
        with_focused_window(app, |window| build_tree(window.0, 0, depth))
    }

    pub fn get_ui_tree_observed(options: UITreeOptions) -> Result<(UIElement, bool)> {
        let mut state = TraversalState::new(options.max_elements);
        let tree = with_focused_window(options.app.as_deref(), |window| {
            build_bounded_tree(
                &window,
                0,
                options.depth,
                &mut state,
                &mut |element| Ok(read_ax_element(element.0)),
                // Preserve observation's tolerant behavior; only scoped targets
                // require complete, error-propagating child reads.
                &mut |element, _| Ok(get_ax_children(element.0)),
            )
        })??;
        Ok((tree, state.truncated))
    }

    #[allow(dead_code)]
    fn build_scoped_tree(
        element: &RetainedAXUIElement,
        depth: u32,
        max_depth: u32,
        state: &mut TraversalState,
        window_id: &str,
    ) -> Result<UIElement> {
        debug_assert!(state.element_count < state.max_elements);
        let mut result = read_ax_element(element.0);
        if result.native_role.as_deref() == Some("unknown") {
            return Err(Error::TargetStale(
                "Could not read the native role of an AX element".into(),
            ));
        }
        result.window_id = Some(window_id.into());
        result.children.clear();
        state.element_count += 1;

        // Chrome nests its WebArea below anonymous layout-only AXGroups. They
        // remain observable and consume the raw element budget, but add no
        // semantic level to the bounded target resolver.
        let transparent = result.native_role.as_deref() == Some("AXGroup")
            && result.title.as_deref().is_none_or(str::is_empty)
            && result.value.as_deref().is_none_or(str::is_empty)
            && result.description.as_deref().is_none_or(str::is_empty)
            && result.actions.as_ref().is_none_or(Vec::is_empty);
        let children = try_get_ax_children(element.0, true)?;
        if depth >= max_depth && !transparent {
            state.truncated |= !children.is_empty();
            return Ok(result);
        }
        let child_depth = depth + u32::from(!transparent);
        for child in children {
            if state.element_count >= state.max_elements {
                state.truncated = true;
                break;
            }
            result.children.push(build_scoped_tree(
                &child,
                child_depth,
                max_depth,
                state,
                window_id,
            )?);
        }
        Ok(result)
    }

    pub fn get_ui_tree_for_target(
        window_id: &str,
        options: UITreeOptions,
    ) -> Result<(UIElement, bool)> {
        check_permission()?;
        let target = crate::window::WindowTarget::new(Some(window_id.into()), None)?;
        let mut state = TraversalState::new(options.max_elements);
        let tree = crate::window::with_ax_window(&target, |window| {
            let root =
                unsafe { RetainedAXUIElement(CFRetain(window as CFTypeRef) as AXUIElementRef) };
            build_scoped_tree(&root, 0, options.depth, &mut state, window_id)
        })??;
        Ok((tree, state.truncated))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn api_disabled_maps_to_permission_denied() {
            assert!(matches!(
                ax_error("Read focused window", AX_ERROR_API_DISABLED),
                Error::PermissionDenied(_)
            ));
        }

        #[test]
        fn missing_children_are_distinct_from_invalid_elements() {
            assert!(ax_children_are_missing(AX_ERROR_ATTRIBUTE_UNSUPPORTED));
            assert!(ax_children_are_missing(AX_ERROR_NOT_IMPLEMENTED));
            assert!(ax_children_are_missing(AX_ERROR_NO_VALUE));
            assert!(!ax_children_are_missing(AX_ERROR_INVALID_UI_ELEMENT));
            assert!(matches!(
                ax_error("Read children", AX_ERROR_INVALID_UI_ELEMENT),
                Error::TargetStale(_)
            ));
        }

        #[test]
        fn other_ax_errors_remain_accessibility_failures() {
            assert!(matches!(
                ax_error("Read focused window", -25200),
                Error::AccessibilityFailed(_)
            ));
        }
    }
}

// =============================================================================
// Linux: command-based approach using xdotool + xprop
// =============================================================================
#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::process::Command;

    pub fn get_ui_tree(depth: Option<u32>, app: Option<&str>) -> Result<UIElement> {
        // Get the focused window ID
        let window_id = if let Some(app_name) = app {
            // Find window by app name
            let output = Command::new("xdotool")
                .args(["search", "--name", app_name])
                .output()
                .map_err(|e| Error::AccessibilityFailed(format!("xdotool search failed: {}", e)))?;
            let stdout = String::from_utf8_lossy(&output.stdout);
            stdout
                .lines()
                .next()
                .ok_or_else(|| {
                    Error::AccessibilityFailed(format!("No window found for '{}'", app_name))
                })?
                .trim()
                .to_string()
        } else {
            let output = Command::new("xdotool")
                .args(["getactivewindow"])
                .output()
                .map_err(|e| {
                    Error::AccessibilityFailed(format!("xdotool getactivewindow failed: {}", e))
                })?;
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };

        if window_id.is_empty() {
            return Err(Error::AccessibilityFailed("No active window found".into()));
        }

        // Get window info
        let name_output = Command::new("xdotool")
            .args(["getwindowname", &window_id])
            .output()
            .map_err(|e| {
                Error::AccessibilityFailed(format!("xdotool getwindowname failed: {}", e))
            })?;
        let window_name = String::from_utf8_lossy(&name_output.stdout)
            .trim()
            .to_string();

        // Get window geometry
        let geom_output = Command::new("xdotool")
            .args(["getwindowgeometry", "--shell", &window_id])
            .output()
            .map_err(|e| {
                Error::AccessibilityFailed(format!("xdotool getwindowgeometry failed: {}", e))
            })?;
        let geom_str = String::from_utf8_lossy(&geom_output.stdout);

        let mut x = 0.0f64;
        let mut y = 0.0f64;
        let mut width = 0.0f64;
        let mut height = 0.0f64;
        for line in geom_str.lines() {
            if let Some(val) = line.strip_prefix("X=") {
                x = val.parse().unwrap_or(0.0);
            } else if let Some(val) = line.strip_prefix("Y=") {
                y = val.parse().unwrap_or(0.0);
            } else if let Some(val) = line.strip_prefix("WIDTH=") {
                width = val.parse().unwrap_or(0.0);
            } else if let Some(val) = line.strip_prefix("HEIGHT=") {
                height = val.parse().unwrap_or(0.0);
            }
        }

        let _ = depth; // Linux command-based approach doesn't support depth traversal

        Ok(UIElement {
            role: "window".to_string(),
            native_role: Some("window".to_string()),
            window_id: Some(window_id.clone()),
            title: if window_name.is_empty() {
                None
            } else {
                Some(window_name)
            },
            value: None,
            description: None,
            enabled: None,
            focused: None,
            bounds: Some(Bounds {
                x,
                y,
                width,
                height,
            }),
            children: Vec::new(),
            actions: None,
        })
    }

    pub fn get_ui_tree_observed(_options: UITreeOptions) -> Result<(UIElement, bool)> {
        Err(Error::PlatformNotSupported(
            "bounded accessibility UI tree observation on Linux".into(),
        ))
    }

    #[allow(dead_code)]
    pub fn get_ui_tree_for_target(
        _window_id: &str,
        _options: UITreeOptions,
    ) -> Result<(UIElement, bool)> {
        Err(Error::PlatformNotSupported(
            "semantic element targets on Linux require an AT-SPI backend".into(),
        ))
    }
}

// =============================================================================
// Windows: UI Automation API
// =============================================================================
#[cfg(target_os = "windows")]
mod platform {
    use super::*;

    use windows::core::{Interface, VARIANT};
    use windows::Win32::System::Com::*;
    use windows::Win32::UI::Accessibility::*;

    pub fn get_ui_tree(depth: Option<u32>, app: Option<&str>) -> Result<UIElement> {
        crate::windows_dpi::with_dpi_awareness(|| unsafe {
            // Initialize COM
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .map_err(|e| Error::AccessibilityFailed(format!("COM init failed: {}", e)))?;

            let result = get_ui_tree_inner(depth, app);
            CoUninitialize();
            result
        })
    }

    unsafe fn get_ui_tree_inner(depth: Option<u32>, app: Option<&str>) -> Result<UIElement> {
        let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)
            .map_err(|e| {
                Error::AccessibilityFailed(format!("Failed to create IUIAutomation: {}", e))
            })?;

        let root = if let Some(app_name) = app {
            // Find element by app name
            let desktop = automation
                .GetRootElement()
                .map_err(|e| Error::AccessibilityFailed(format!("GetRootElement failed: {}", e)))?;

            let condition = automation
                .CreatePropertyCondition(UIA_NamePropertyId, &VARIANT::from(app_name))
                .map_err(|e| {
                    Error::AccessibilityFailed(format!("CreatePropertyCondition failed: {}", e))
                })?;

            desktop
                .FindFirst(TreeScope_Children, &condition)
                .map_err(|e| {
                    Error::AccessibilityFailed(format!("App '{}' not found: {}", app_name, e))
                })?
        } else {
            // Get focused element and walk up to its window
            let focused = automation.GetFocusedElement().map_err(|e| {
                Error::AccessibilityFailed(format!("GetFocusedElement failed: {}", e))
            })?;

            let walker = automation
                .CreateTreeWalker(&automation.RawViewCondition().unwrap())
                .map_err(|e| {
                    Error::AccessibilityFailed(format!("CreateTreeWalker failed: {}", e))
                })?;

            // Walk up to find the window
            let mut current = focused;
            loop {
                let control_type = current.CurrentControlType().unwrap_or_default();
                if control_type == UIA_WindowControlTypeId {
                    break;
                }
                match walker.GetParentElement(&current) {
                    Ok(parent) => current = parent,
                    Err(_) => break,
                }
            }
            current
        };

        build_tree_win(&automation, &root, 0, depth)
    }

    fn native_control_type_name(control_type: UIA_CONTROLTYPE_ID) -> String {
        let name = if control_type == UIA_ButtonControlTypeId {
            "Button"
        } else if control_type == UIA_EditControlTypeId {
            "Edit"
        } else if control_type == UIA_WindowControlTypeId {
            "Window"
        } else if control_type == UIA_TextControlTypeId {
            "Text"
        } else if control_type == UIA_DocumentControlTypeId {
            "Document"
        } else {
            return format!("UIA_CONTROLTYPE_ID({})", control_type.0);
        };
        name.into()
    }

    unsafe fn read_win_element(element: &IUIAutomationElement, strict: bool) -> Result<UIElement> {
        let native_role = match element.CurrentControlType() {
            Ok(control_type) => native_control_type_name(control_type),
            Err(error) if strict => {
                return Err(Error::TargetStale(format!(
                    "Could not read UIA control type: {error}"
                )))
            }
            Err(_) => "unknown".into(),
        };
        let role = element
            .CurrentLocalizedControlType()
            .map(|s| s.to_string())
            .unwrap_or_else(|_| "unknown".to_string());
        let title = element
            .CurrentName()
            .ok()
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty());
        let value = element
            .GetCurrentPropertyValue(UIA_ValueValuePropertyId)
            .ok()
            .and_then(|v| {
                let s = v.to_string();
                if s.is_empty() {
                    None
                } else {
                    Some(s)
                }
            });
        let description = element
            .CurrentHelpText()
            .ok()
            .map(|s| s.to_string())
            .filter(|s| !s.is_empty());
        let bounds = element.CurrentBoundingRectangle().ok().map(|r| Bounds {
            x: r.left as f64,
            y: r.top as f64,
            width: (r.right - r.left) as f64,
            height: (r.bottom - r.top) as f64,
        });
        Ok(UIElement {
            role,
            native_role: Some(native_role),
            window_id: None,
            title,
            value,
            description,
            enabled: element.CurrentIsEnabled().ok().map(|value| value.as_bool()),
            focused: element
                .CurrentHasKeyboardFocus()
                .ok()
                .map(|value| value.as_bool()),
            bounds,
            children: Vec::new(),
            actions: None,
        })
    }

    unsafe fn build_tree_win(
        automation: &IUIAutomation,
        element: &IUIAutomationElement,
        current_depth: u32,
        max_depth: Option<u32>,
    ) -> Result<UIElement> {
        let mut result = read_win_element(element, false)?;
        let children = if max_depth.is_none_or(|d| current_depth < d) {
            let mut kids = Vec::new();
            if let Ok(condition) = automation.CreateTrueCondition() {
                if let Ok(children_array) = element.FindAll(TreeScope_Children, &condition) {
                    let count = children_array.Length().unwrap_or(0);
                    for i in 0..count {
                        if let Ok(child) = children_array.GetElement(i) {
                            if let Ok(child_elem) =
                                build_tree_win(automation, &child, current_depth + 1, max_depth)
                            {
                                kids.push(child_elem);
                            }
                        }
                    }
                }
            }
            kids
        } else {
            Vec::new()
        };
        result.children = children;
        Ok(result)
    }

    fn uia_walk_error(error: windows::core::Error) -> Error {
        let code = error.code().0 as u32;
        if matches!(code, UIA_E_ELEMENTNOTAVAILABLE | UIA_E_ELEMENTNOTENABLED) {
            Error::TargetStale(format!("UIA child element is no longer valid: {error}"))
        } else {
            Error::AccessibilityFailed(format!("UIA child traversal failed: {error}"))
        }
    }

    unsafe fn next_uia_child(
        walker: &IUIAutomationTreeWalker,
        element: &IUIAutomationElement,
        sibling: bool,
    ) -> Result<Option<IUIAutomationElement>> {
        let mut native = std::ptr::null_mut();
        let result = if sibling {
            (Interface::vtable(walker).GetNextSiblingElement)(
                Interface::as_raw(walker),
                Interface::as_raw(element),
                &mut native,
            )
        } else {
            (Interface::vtable(walker).GetFirstChildElement)(
                Interface::as_raw(walker),
                Interface::as_raw(element),
                &mut native,
            )
        };
        // UIA returns a null output pointer for a leaf, but transport and stale
        // element failures must remain visible to the scoped resolver.
        result.ok().map_err(uia_walk_error)?;
        if native.is_null() {
            Ok(None)
        } else {
            Ok(Some(IUIAutomationElement::from_raw(native)))
        }
    }

    #[allow(dead_code)]
    pub fn get_ui_tree_for_target(
        window_id: &str,
        options: UITreeOptions,
    ) -> Result<(UIElement, bool)> {
        crate::windows_dpi::with_dpi_awareness(|| unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED)
                .ok()
                .map_err(|error| Error::AccessibilityFailed(format!("COM init failed: {error}")))?;
            let result = (|| {
                let target = crate::window::WindowTarget::new(Some(window_id.into()), None)?;
                let hwnd = crate::window::resolve_native_window(&target)?;
                let automation: IUIAutomation = CoCreateInstance(&CUIAutomation, None, CLSCTX_ALL)
                    .map_err(|error| {
                        Error::AccessibilityFailed(format!(
                            "Failed to create IUIAutomation: {error}"
                        ))
                    })?;
                let root = automation.ElementFromHandle(hwnd).map_err(|error| {
                    Error::TargetStale(format!(
                        "Could not resolve UIA root for window {window_id}: {error}"
                    ))
                })?;
                let walker = automation
                    .CreateTreeWalker(&automation.RawViewCondition().map_err(|error| {
                        Error::AccessibilityFailed(format!("UIA raw view failed: {error}"))
                    })?)
                    .map_err(|error| {
                        Error::AccessibilityFailed(format!("UIA tree walker failed: {error}"))
                    })?;
                let mut state = TraversalState::new(options.max_elements);
                let tree = build_bounded_tree(
                    &root,
                    0,
                    options.depth,
                    &mut state,
                    &mut |element| {
                        let mut result = read_win_element(element, true)?;
                        result.window_id = Some(window_id.into());
                        Ok(result)
                    },
                    &mut |element, _| {
                        let mut children = Vec::new();
                        let mut child = next_uia_child(&walker, element, false)?;
                        while let Some(native_child) = child {
                            child = next_uia_child(&walker, &native_child, true)?;
                            children.push(native_child);
                        }
                        Ok(children)
                    },
                )?;
                Ok((tree, state.truncated))
            })();
            CoUninitialize();
            result
        })
    }

    pub fn get_ui_tree_observed(_options: UITreeOptions) -> Result<(UIElement, bool)> {
        Err(Error::PlatformNotSupported(
            "bounded accessibility UI tree observation on Windows".into(),
        ))
    }
}

// =============================================================================
// Unsupported platforms
// =============================================================================
#[cfg(not(any(target_os = "macos", target_os = "linux", target_os = "windows")))]
mod platform {
    use super::*;

    pub fn get_ui_tree(_depth: Option<u32>, _app: Option<&str>) -> Result<UIElement> {
        Err(Error::PlatformNotSupported("accessibility".into()))
    }

    pub fn get_ui_tree_observed(_options: UITreeOptions) -> Result<(UIElement, bool)> {
        Err(Error::PlatformNotSupported(
            "bounded accessibility UI tree observation".into(),
        ))
    }

    #[allow(dead_code)]
    pub fn get_ui_tree_for_target(
        _window_id: &str,
        _options: UITreeOptions,
    ) -> Result<(UIElement, bool)> {
        Err(Error::PlatformNotSupported(
            "semantic element targets on this platform".into(),
        ))
    }
}

#[cfg(test)]
mod budget_tests {
    use super::*;

    #[derive(Clone)]
    struct TestNode {
        role: &'static str,
        children: Vec<TestNode>,
    }

    impl TestNode {
        fn new(role: &'static str, children: Vec<TestNode>) -> Self {
            Self { role, children }
        }

        fn leaf(role: &'static str) -> Self {
            Self::new(role, Vec::new())
        }
    }

    fn sample_tree() -> TestNode {
        TestNode::new(
            "root",
            vec![
                TestNode::new("a", vec![TestNode::leaf("a1"), TestNode::leaf("a2")]),
                TestNode::new("b", vec![TestNode::leaf("b1")]),
            ],
        )
    }

    fn observe(root: &TestNode, depth: u32, max_elements: usize) -> (UIElement, usize, bool) {
        let mut state = TraversalState::new(max_elements);
        let tree = build_bounded_tree(
            root,
            0,
            depth,
            &mut state,
            &mut |node| {
                Ok(UIElement {
                    role: node.role.into(),
                    native_role: Some(node.role.into()),
                    window_id: None,
                    title: None,
                    value: None,
                    description: None,
                    enabled: None,
                    focused: None,
                    bounds: None,
                    children: Vec::new(),
                    actions: None,
                })
            },
            &mut |node, _| Ok(node.children.clone()),
        )
        .unwrap();
        (tree, state.element_count, state.truncated)
    }

    fn preorder_roles(tree: &UIElement) -> Vec<&str> {
        let mut roles = vec![tree.role.as_str()];
        for child in &tree.children {
            roles.extend(preorder_roles(child));
        }
        roles
    }

    #[test]
    fn bounded_walker_returns_complete_tree_without_false_truncation() {
        let (tree, count, truncated) = observe(&sample_tree(), 8, 1000);

        assert_eq!(count, 6);
        assert!(!truncated);
        assert_eq!(preorder_roles(&tree), ["root", "a", "a1", "a2", "b", "b1"]);
    }

    #[test]
    fn exact_node_budget_is_not_truncation() {
        let (_, count, truncated) = observe(&sample_tree(), 8, 6);

        assert_eq!(count, 6);
        assert!(!truncated);
    }

    #[test]
    fn node_budget_stops_preorder_traversal_at_real_nodes() {
        let (tree, count, truncated) = observe(&sample_tree(), 8, 3);

        assert_eq!(count, 3);
        assert!(truncated);
        assert_eq!(preorder_roles(&tree), ["root", "a", "a1"]);
    }

    #[test]
    fn depth_budget_only_reports_truncation_for_existing_children() {
        let (tree, count, truncated) = observe(&sample_tree(), 1, 1000);
        assert_eq!(count, 3);
        assert!(truncated);
        assert_eq!(preorder_roles(&tree), ["root", "a", "b"]);

        let leaf = TestNode::leaf("leaf");
        let (_, count, truncated) = observe(&leaf, 0, 1);
        assert_eq!(count, 1);
        assert!(!truncated);
    }

    #[test]
    fn options_validate_depth_and_element_bounds() {
        let valid = UITreeOptions {
            depth: 1,
            max_elements: 1000,
            app: None,
        };
        assert!(valid.validate().is_ok());

        for depth in [0, 9] {
            let options = UITreeOptions {
                depth,
                ..valid.clone()
            };
            assert!(matches!(options.validate(), Err(Error::InvalidAction(_))));
        }
        for max_elements in [0, 1001] {
            let options = UITreeOptions {
                max_elements,
                ..valid.clone()
            };
            assert!(matches!(options.validate(), Err(Error::InvalidAction(_))));
        }
    }

    #[test]
    fn observed_api_rejects_invalid_options_before_platform_access() {
        let result = get_ui_tree_observed(Some(0), None, None);
        assert!(matches!(result, Err(Error::InvalidAction(_))));

        let result = get_ui_tree_observed(None, Some(1001), None);
        assert!(matches!(result, Err(Error::InvalidAction(_))));
    }
}
