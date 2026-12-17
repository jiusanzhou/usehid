use super::*;
use crate::screen::{display_by_id, display_for_rect, primary_display};
use std::ffi::c_void;
use std::ptr;

type CGImageRef = *mut c_void;
type CFDataRef = *mut c_void;
type CFMutableDataRef = *mut c_void;
type CFStringRef = *const c_void;
type CGImageDestinationRef = *mut c_void;
type CFTypeRef = *const c_void;
type CFAllocatorRef = *const c_void;
type CFIndex = isize;

#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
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

const K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY: u32 = 1;
const K_CG_NULL_WINDOW_ID: u32 = 0;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGWindowListCreateImage(
        screenBounds: CGRect,
        listOption: u32,
        windowID: u32,
        imageOption: u32,
    ) -> CGImageRef;
    fn CGDisplayCreateImage(display: u32) -> CGImageRef;
    fn CGPreflightScreenCaptureAccess() -> bool;
}

#[link(name = "ImageIO", kind = "framework")]
extern "C" {
    fn CGImageDestinationCreateWithData(
        data: CFMutableDataRef,
        type_: CFStringRef,
        count: usize,
        options: CFTypeRef,
    ) -> CGImageDestinationRef;
    fn CGImageDestinationAddImage(
        dest: CGImageDestinationRef,
        image: CGImageRef,
        properties: CFTypeRef,
    );
    fn CGImageDestinationFinalize(dest: CGImageDestinationRef) -> bool;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFDataCreateMutable(allocator: CFAllocatorRef, capacity: CFIndex) -> CFMutableDataRef;
    fn CFDataGetBytePtr(data: CFDataRef) -> *const u8;
    fn CFDataGetLength(data: CFDataRef) -> CFIndex;
    fn CFRelease(cf: CFTypeRef);
    static kCFAllocatorDefault: CFAllocatorRef;
    fn CFStringCreateWithCString(
        alloc: CFAllocatorRef,
        c_str: *const i8,
        encoding: u32,
    ) -> CFStringRef;
}

const K_CF_STRING_ENCODING_UTF8: u32 = 0x08000100;

fn png_uti_string() -> CFStringRef {
    unsafe {
        CFStringCreateWithCString(
            kCFAllocatorDefault,
            c"public.png".as_ptr(),
            K_CF_STRING_ENCODING_UTF8,
        )
    }
}

fn cg_image_to_png(image: CGImageRef) -> Result<Vec<u8>> {
    unsafe {
        if image.is_null() {
            return Err(Error::ScreenshotFailed(
                "CoreGraphics returned a null image".into(),
            ));
        }
        let data = CFDataCreateMutable(kCFAllocatorDefault, 0);
        if data.is_null() {
            CGRelease(image);
            return Err(Error::ScreenshotFailed(
                "Failed to create CFMutableData".into(),
            ));
        }
        let png_type = png_uti_string();
        if png_type.is_null() {
            CFRelease(data as CFTypeRef);
            CGRelease(image);
            return Err(Error::ScreenshotFailed(
                "Failed to create PNG UTI string".into(),
            ));
        }
        let dest = CGImageDestinationCreateWithData(data, png_type, 1, ptr::null());
        CFRelease(png_type as CFTypeRef);
        if dest.is_null() {
            CFRelease(data as CFTypeRef);
            CGRelease(image);
            return Err(Error::ScreenshotFailed(
                "Failed to create image destination".into(),
            ));
        }
        CGImageDestinationAddImage(dest, image, ptr::null());
        let ok = CGImageDestinationFinalize(dest);
        CFRelease(dest as CFTypeRef);
        CGRelease(image);
        if !ok {
            CFRelease(data as CFTypeRef);
            return Err(Error::ScreenshotFailed("Failed to finalize PNG".into()));
        }
        let ptr = CFDataGetBytePtr(data as CFDataRef);
        let len = CFDataGetLength(data as CFDataRef);
        if len < 0 || (len > 0 && ptr.is_null()) {
            CFRelease(data as CFTypeRef);
            return Err(Error::ScreenshotFailed(
                "ImageIO returned invalid PNG data".into(),
            ));
        }
        let bytes = std::slice::from_raw_parts(ptr, len as usize).to_vec();
        CFRelease(data as CFTypeRef);
        Ok(bytes)
    }
}

#[allow(non_snake_case)]
unsafe fn CGRelease(image: CGImageRef) {
    if !image.is_null() {
        CFRelease(image as CFTypeRef);
    }
}

pub(super) fn check_permission() -> Result<()> {
    if unsafe { CGPreflightScreenCaptureAccess() } {
        Ok(())
    } else {
        Err(Error::PermissionDenied(
            "Screen recording permission is not granted".into(),
        ))
    }
}

pub fn capture_screen(display: Option<&str>) -> Result<Capture> {
    check_permission()?;

    let display = match display {
        Some(id) => display_by_id(id)?,
        None => primary_display()?,
    };
    let id = display
        .id
        .parse::<u32>()
        .map_err(|_| Error::QueryFailed("Invalid macOS display ID".into()))?;
    let png = unsafe { cg_image_to_png(CGDisplayCreateImage(id))? };
    from_png(png, display.bounds, Some(display.id))
}

pub fn capture_region(x: i32, y: i32, width: u32, height: u32) -> Result<Capture> {
    check_permission()?;

    let bounds = LogicalRect {
        x,
        y,
        width,
        height,
    };
    let rect = CGRect {
        origin: CGPoint {
            x: x as f64,
            y: y as f64,
        },
        size: CGSize {
            width: width as f64,
            height: height as f64,
        },
    };
    let image = unsafe {
        CGWindowListCreateImage(
            rect,
            K_CG_WINDOW_LIST_OPTION_ON_SCREEN_ONLY,
            K_CG_NULL_WINDOW_ID,
            0,
        )
    };
    let png = cg_image_to_png(image)?;
    let display_id = display_for_rect(bounds)?.map(|display| display.id);
    from_png(png, bounds, display_id)
}
