use super::*;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGGetActiveDisplayList(
        max_displays: u32,
        active_displays: *mut u32,
        display_count: *mut u32,
    ) -> i32;
    fn CGDisplayIsMain(display: u32) -> u32;
    fn CGDisplayBounds(display: u32) -> CGRect;
    fn CGEventCreate(source: *const std::ffi::c_void) -> *mut std::ffi::c_void;
    fn CGEventGetLocation(event: *mut std::ffi::c_void) -> CGPoint;
    fn CGWarpMouseCursorPosition(point: CGPoint) -> i32;
    fn CGAssociateMouseAndMouseCursorPosition(connected: bool) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFRelease(cf: *const std::ffi::c_void);
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Default)]
pub struct CGPoint {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct CGSize {
    width: f64,
    height: f64,
}

#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub(crate) struct CGRect {
    pub origin: CGPoint,
    pub size: CGSize,
}

fn display_info(display: u32) -> Result<DisplayInfo> {
    let bounds = unsafe { CGDisplayBounds(display) };
    if !bounds.origin.x.is_finite()
        || !bounds.origin.y.is_finite()
        || !bounds.size.width.is_finite()
        || !bounds.size.height.is_finite()
        || bounds.size.width <= 0.0
        || bounds.size.height <= 0.0
        || bounds.size.width > f64::from(u32::MAX)
        || bounds.size.height > f64::from(u32::MAX)
        || bounds.origin.x < f64::from(i32::MIN)
        || bounds.origin.x > f64::from(i32::MAX)
        || bounds.origin.y < f64::from(i32::MIN)
        || bounds.origin.y > f64::from(i32::MAX)
    {
        return Err(Error::QueryFailed(format!(
            "Invalid bounds for display {display}"
        )));
    }
    Ok(DisplayInfo {
        id: display.to_string(),
        bounds: LogicalRect {
            x: bounds.origin.x.round() as i32,
            y: bounds.origin.y.round() as i32,
            width: bounds.size.width.round() as u32,
            height: bounds.size.height.round() as u32,
        },
        primary: unsafe { CGDisplayIsMain(display) != 0 },
    })
}

pub fn list_displays() -> Result<Vec<DisplayInfo>> {
    unsafe {
        let mut count = 0_u32;
        let error = CGGetActiveDisplayList(0, std::ptr::null_mut(), &mut count);
        if error != 0 || count == 0 || count > 1024 {
            return Err(Error::QueryFailed(format!(
                "CGGetActiveDisplayList failed or returned invalid count {count}: {error}"
            )));
        }
        let mut ids = vec![0_u32; count as usize];
        let error = CGGetActiveDisplayList(count, ids.as_mut_ptr(), &mut count);
        if error != 0 {
            return Err(Error::QueryFailed(format!(
                "CGGetActiveDisplayList failed: {error}"
            )));
        }
        ids.truncate(count as usize);
        let mut displays = Vec::with_capacity(ids.len());
        for id in ids {
            displays.push(display_info(id)?);
        }
        Ok(displays)
    }
}

pub fn get_screen_size() -> Result<ScreenSize> {
    let display = primary_display()?;
    Ok(ScreenSize {
        width: display.bounds.width,
        height: display.bounds.height,
    })
}

pub fn get_mouse_position() -> Result<Position> {
    unsafe {
        let event = CGEventCreate(std::ptr::null());
        if event.is_null() {
            return Err(Error::QueryFailed("Failed to create CGEvent".into()));
        }
        let pos = CGEventGetLocation(event);
        CFRelease(event as *const std::ffi::c_void);
        Ok(Position {
            x: pos.x as i32,
            y: pos.y as i32,
        })
    }
}

pub fn move_mouse_to(x: i32, y: i32) -> Result<()> {
    unsafe {
        let point = CGPoint {
            x: x as f64,
            y: y as f64,
        };
        let result = CGWarpMouseCursorPosition(point);
        if result != 0 {
            return Err(Error::MoveFailed(format!(
                "CGWarpMouseCursorPosition failed: {}",
                result
            )));
        }
        CGAssociateMouseAndMouseCursorPosition(true);
        Ok(())
    }
}
