use super::{WindowBounds, WindowInfo, WindowTarget};
use crate::error::{Error, Result};
use std::ffi::{c_char, c_void};

type CFTypeRef = *const c_void;
type CFArrayRef = *const c_void;
type CFDictionaryRef = *const c_void;
type CFStringRef = *const c_void;
type AXUIElementRef = *mut c_void;
type AXValueRef = *const c_void;

#[repr(C)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(value: CFTypeRef);
    fn CFRetain(value: CFTypeRef) -> CFTypeRef;
    fn CFArrayGetCount(array: CFArrayRef) -> isize;
    fn CFArrayGetValueAtIndex(array: CFArrayRef, index: isize) -> CFTypeRef;
    fn CFDictionaryGetValue(dict: CFDictionaryRef, key: CFTypeRef) -> CFTypeRef;
    fn CFStringCreateWithCString(
        allocator: CFTypeRef,
        value: *const c_char,
        encoding: u32,
    ) -> CFStringRef;
    fn CFStringGetCString(value: CFStringRef, buffer: *mut u8, size: isize, encoding: u32) -> bool;
    fn CFNumberGetValue(number: CFTypeRef, kind: isize, value: *mut c_void) -> bool;
    static kCFBooleanTrue: CFTypeRef;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGWindowListCopyWindowInfo(option: u32, relative_to_window: u32) -> CFArrayRef;
    fn CGRectMakeWithDictionaryRepresentation(dict: CFDictionaryRef, rect: *mut CGRect) -> bool;
    static kCGWindowNumber: CFStringRef;
    static kCGWindowOwnerPID: CFStringRef;
    static kCGWindowOwnerName: CFStringRef;
    static kCGWindowName: CFStringRef;
    static kCGWindowBounds: CFStringRef;
    static kCGWindowLayer: CFStringRef;
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXUIElementCreateApplication(pid: i32) -> AXUIElementRef;
    fn AXUIElementCopyAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: *mut CFTypeRef,
    ) -> i32;
    fn AXUIElementSetAttributeValue(
        element: AXUIElementRef,
        attribute: CFStringRef,
        value: CFTypeRef,
    ) -> i32;
    fn AXUIElementPerformAction(element: AXUIElementRef, action: CFStringRef) -> i32;
    fn AXValueCreate(kind: u32, value: *const c_void) -> AXValueRef;
    fn _AXUIElementGetWindow(element: AXUIElementRef, window_id: *mut u32) -> i32;
}

const UTF8: u32 = 0x0800_0100;
const SINT32: isize = 3;
const ON_SCREEN_EXCLUDING_DESKTOP: u32 = 1 | 16;
const AX_VALUE_POINT: u32 = 1;
const AX_VALUE_SIZE: u32 = 2;

struct OwnedCF(CFTypeRef);

impl OwnedCF {
    fn new(value: CFTypeRef) -> Result<Self> {
        if value.is_null() {
            Err(Error::AccessibilityFailed(
                "Window API returned a null CoreFoundation object".into(),
            ))
        } else {
            Ok(Self(value))
        }
    }

    fn retained(value: CFTypeRef) -> Result<Self> {
        if value.is_null() {
            return Err(Error::AccessibilityFailed(
                "Window API returned a null CoreFoundation object".into(),
            ));
        }
        unsafe { CFRetain(value) };
        Ok(Self(value))
    }
}

impl Drop for OwnedCF {
    fn drop(&mut self) {
        unsafe { CFRelease(self.0) }
    }
}

#[derive(Debug)]
struct RawWindow {
    info: WindowInfo,
    pid: i32,
}

struct AxWindow {
    app: OwnedCF,
    window: OwnedCF,
}

fn cf_string(value: &str) -> Result<OwnedCF> {
    let value = std::ffi::CString::new(value)
        .map_err(|_| Error::AccessibilityFailed("Invalid attribute name".into()))?;
    OwnedCF::new(unsafe { CFStringCreateWithCString(std::ptr::null(), value.as_ptr(), UTF8) })
}

fn dictionary_value(dict: CFDictionaryRef, key: CFStringRef) -> CFTypeRef {
    unsafe { CFDictionaryGetValue(dict, key as CFTypeRef) }
}

fn number(value: CFTypeRef) -> Option<i32> {
    let mut output = 0_i32;
    let ok = unsafe { CFNumberGetValue(value, SINT32, &mut output as *mut i32 as *mut c_void) };
    ok.then_some(output)
}

fn string(value: CFTypeRef) -> String {
    if value.is_null() {
        return String::new();
    }
    let mut buffer = vec![0_u8; 2048];
    let ok = unsafe {
        CFStringGetCString(
            value as CFStringRef,
            buffer.as_mut_ptr(),
            buffer.len() as isize,
            UTF8,
        )
    };
    if !ok {
        return String::new();
    }
    unsafe { std::ffi::CStr::from_ptr(buffer.as_ptr() as *const c_char) }
        .to_string_lossy()
        .into_owned()
}

fn raw_windows() -> Result<Vec<RawWindow>> {
    let displays = crate::screen::displays().ok();
    unsafe {
        let array = OwnedCF::new(CGWindowListCopyWindowInfo(ON_SCREEN_EXCLUDING_DESKTOP, 0))?;
        let mut windows = Vec::new();
        for index in 0..CFArrayGetCount(array.0) {
            let dict = CFArrayGetValueAtIndex(array.0, index) as CFDictionaryRef;
            if dict.is_null() || number(dictionary_value(dict, kCGWindowLayer)) != Some(0) {
                continue;
            }
            let Some(id) = number(dictionary_value(dict, kCGWindowNumber)) else {
                continue;
            };
            let Some(pid) = number(dictionary_value(dict, kCGWindowOwnerPID)) else {
                continue;
            };
            let bounds_dict = dictionary_value(dict, kCGWindowBounds) as CFDictionaryRef;
            let mut rect = CGRect {
                origin: CGPoint { x: 0.0, y: 0.0 },
                size: CGSize {
                    width: 0.0,
                    height: 0.0,
                },
            };
            if bounds_dict.is_null()
                || !CGRectMakeWithDictionaryRepresentation(bounds_dict, &mut rect)
                || rect.size.width <= 0.0
                || rect.size.height <= 0.0
            {
                continue;
            }
            let bounds = WindowBounds {
                x: rect.origin.x.round() as i32,
                y: rect.origin.y.round() as i32,
                width: rect.size.width.round().max(1.0) as u32,
                height: rect.size.height.round().max(1.0) as u32,
            };
            let display_id = displays
                .as_deref()
                .and_then(|displays| crate::screen::associate_display(displays, bounds))
                .map(|display| display.id);
            windows.push(RawWindow {
                info: WindowInfo {
                    id: (id as u32).to_string(),
                    title: string(dictionary_value(dict, kCGWindowName)),
                    app: string(dictionary_value(dict, kCGWindowOwnerName)),
                    bounds,
                    display_id,
                },
                pid,
            });
        }
        Ok(windows)
    }
}

fn ax_result(code: i32, operation: &str) -> Result<()> {
    if code == 0 {
        Ok(())
    } else {
        Err(Error::AccessibilityFailed(format!(
            "{operation} failed with AX error {code}"
        )))
    }
}

fn attribute(element: AXUIElementRef, name: &str) -> Result<OwnedCF> {
    let name = cf_string(name)?;
    let mut value = std::ptr::null();
    ax_result(
        unsafe { AXUIElementCopyAttributeValue(element, name.0, &mut value) },
        "Read window attribute",
    )?;
    OwnedCF::new(value)
}

fn set_attribute(element: AXUIElementRef, name: &str, value: CFTypeRef) -> Result<()> {
    let name = cf_string(name)?;
    ax_result(
        unsafe { AXUIElementSetAttributeValue(element, name.0, value) },
        "Set window attribute",
    )
}

fn perform_action(element: AXUIElementRef, name: &str) -> Result<()> {
    let name = cf_string(name)?;
    ax_result(
        unsafe { AXUIElementPerformAction(element, name.0) },
        "Perform window action",
    )
}

fn resolve(target: &WindowTarget) -> Result<AxWindow> {
    let mut matches = raw_windows()?
        .into_iter()
        .filter(|window| match (&target.id, &target.title) {
            (Some(id), None) => &window.info.id == id,
            (None, Some(title)) => &window.info.title == title,
            _ => false,
        })
        .collect::<Vec<_>>();
    match matches.len() {
        0 => {
            return Err(Error::InvalidAction("No matching window found".into()));
        }
        1 => {}
        _ => {
            return Err(Error::InvalidAction(
                "Window title is ambiguous; use the native window ID".into(),
            ))
        }
    }
    let raw = matches.pop().unwrap();
    let app = OwnedCF::new(unsafe { AXUIElementCreateApplication(raw.pid) })?;
    let name = cf_string("AXWindows")?;
    let mut array = std::ptr::null();
    ax_result(
        unsafe { AXUIElementCopyAttributeValue(app.0 as AXUIElementRef, name.0, &mut array) },
        "Read application windows",
    )?;
    let array = OwnedCF::new(array)?;
    unsafe {
        for index in 0..CFArrayGetCount(array.0) {
            let element = CFArrayGetValueAtIndex(array.0, index) as AXUIElementRef;
            let mut id = 0_u32;
            if !element.is_null()
                && _AXUIElementGetWindow(element, &mut id) == 0
                && id.to_string() == raw.info.id
            {
                return Ok(AxWindow {
                    app,
                    window: OwnedCF::retained(element)?,
                });
            }
        }
    }
    Err(Error::AccessibilityFailed(
        "The window is not exposed by the Accessibility API; check permissions".into(),
    ))
}

#[allow(dead_code)]
pub(super) fn with_ax_window<T>(
    target: &WindowTarget,
    f: impl FnOnce(*mut c_void) -> T,
) -> Result<T> {
    let window = resolve(target)?;
    Ok(f(window.window.0 as AXUIElementRef))
}

pub fn list_windows() -> Result<Vec<WindowInfo>> {
    Ok(raw_windows()?
        .into_iter()
        .map(|window| window.info)
        .collect())
}

pub fn focus_window(target: &WindowTarget) -> Result<()> {
    let window = resolve(target)?;
    perform_action(window.window.0 as AXUIElementRef, "AXRaise")?;
    set_attribute(window.app.0 as AXUIElementRef, "AXFrontmost", unsafe {
        kCFBooleanTrue
    })
}

pub fn minimize_window(target: &WindowTarget) -> Result<()> {
    let window = resolve(target)?;
    set_attribute(window.window.0 as AXUIElementRef, "AXMinimized", unsafe {
        kCFBooleanTrue
    })
}

pub fn maximize_window(target: &WindowTarget) -> Result<()> {
    let window = resolve(target)?;
    let button = attribute(window.window.0 as AXUIElementRef, "AXZoomButton")?;
    perform_action(button.0 as AXUIElementRef, "AXPress")
}

pub fn move_window(target: &WindowTarget, x: i32, y: i32) -> Result<()> {
    let window = resolve(target)?;
    let point = CGPoint {
        x: f64::from(x),
        y: f64::from(y),
    };
    let value = OwnedCF::new(unsafe {
        AXValueCreate(AX_VALUE_POINT, &point as *const CGPoint as *const c_void)
    })?;
    set_attribute(window.window.0 as AXUIElementRef, "AXPosition", value.0)
}

pub fn resize_window(target: &WindowTarget, width: u32, height: u32) -> Result<()> {
    let window = resolve(target)?;
    let size = CGSize {
        width: f64::from(width),
        height: f64::from(height),
    };
    let value = OwnedCF::new(unsafe {
        AXValueCreate(AX_VALUE_SIZE, &size as *const CGSize as *const c_void)
    })?;
    set_attribute(window.window.0 as AXUIElementRef, "AXSize", value.0)
}

pub fn close_window(target: &WindowTarget) -> Result<()> {
    let window = resolve(target)?;
    let button = attribute(window.window.0 as AXUIElementRef, "AXCloseButton")?;
    perform_action(button.0 as AXUIElementRef, "AXPress")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[link(name = "CoreFoundation", kind = "framework")]
    extern "C" {
        fn CFNumberCreate(allocator: CFTypeRef, kind: isize, value: *const c_void) -> CFTypeRef;
    }

    #[test]
    fn window_numbers_are_read_into_32_bit_storage() {
        let expected = 123_456_i32;
        let value = unsafe {
            // kCFNumberSInt32Type is 3 and matches the 32-bit storage.
            CFNumberCreate(
                std::ptr::null(),
                3,
                &expected as *const i32 as *const c_void,
            )
        };
        let value = OwnedCF::new(value).unwrap();
        assert_eq!(number(value.0), Some(expected));
    }
}
