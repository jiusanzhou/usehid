//! Windows display geometry and pointer positioning using Win32 APIs.

use super::{Position, ScreenSize};
use crate::error::{Error, Result};
use crate::geometry::{DisplayInfo, LogicalRect};
use crate::windows_dpi::with_dpi_awareness;
use windows::Win32::Foundation::{BOOL, LPARAM, POINT, RECT};
use windows::Win32::Graphics::Gdi::{
    EnumDisplayMonitors, GetMonitorInfoW, HDC, HMONITOR, MONITORINFOEXW,
};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, SetCursorPos, MONITORINFOF_PRIMARY};

pub fn get_screen_size() -> Result<ScreenSize> {
    with_dpi_awareness(|| {
        let displays = list_displays_inner()?;
        let display = displays
            .iter()
            .find(|display| display.primary)
            .or_else(|| displays.first())
            .ok_or_else(|| Error::QueryFailed("No active displays were found".into()))?;
        Ok(ScreenSize {
            width: display.bounds.width,
            height: display.bounds.height,
        })
    })
}

pub fn list_displays() -> Result<Vec<DisplayInfo>> {
    with_dpi_awareness(list_displays_inner)
}

fn list_displays_inner() -> Result<Vec<DisplayInfo>> {
    let mut state = MonitorEnumeration {
        displays: Vec::new(),
        error: None,
    };
    let enumerated = unsafe {
        EnumDisplayMonitors(
            HDC::default(),
            None,
            Some(enumerate_monitor),
            LPARAM(&mut state as *mut MonitorEnumeration as isize),
        )
    };
    if let Some(error) = state.error {
        return Err(error);
    }
    if !enumerated.as_bool() {
        return Err(Error::QueryFailed(format!(
            "EnumDisplayMonitors failed: {}",
            windows::core::Error::from_win32()
        )));
    }
    Ok(state.displays)
}

struct MonitorEnumeration {
    displays: Vec<DisplayInfo>,
    error: Option<Error>,
}

unsafe extern "system" fn enumerate_monitor(
    monitor: HMONITOR,
    _dc: HDC,
    _rect: *mut RECT,
    data: LPARAM,
) -> BOOL {
    let state = &mut *(data.0 as *mut MonitorEnumeration);
    match monitor_info(monitor) {
        Ok(display) => state.displays.push(display),
        Err(error) => {
            state.error = Some(error);
            return BOOL(0);
        }
    }
    BOOL(1)
}

fn monitor_info(monitor: HMONITOR) -> Result<DisplayInfo> {
    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    let queried = unsafe { GetMonitorInfoW(monitor, &mut info.monitorInfo) };
    if !queried.as_bool() {
        return Err(Error::QueryFailed(format!(
            "GetMonitorInfoW failed: {}",
            windows::core::Error::from_win32()
        )));
    }

    let device_end = info
        .szDevice
        .iter()
        .position(|character| *character == 0)
        .unwrap_or(info.szDevice.len());
    let id = String::from_utf16_lossy(&info.szDevice[..device_end]);
    if id.is_empty() {
        return Err(Error::QueryFailed(
            "GetMonitorInfoW returned an empty display device name".into(),
        ));
    }

    Ok(DisplayInfo {
        id,
        bounds: logical_rect(info.monitorInfo.rcMonitor)?,
        primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
    })
}

fn logical_rect(rect: RECT) -> Result<LogicalRect> {
    let width = rect
        .right
        .checked_sub(rect.left)
        .and_then(|width| u32::try_from(width).ok())
        .filter(|width| *width > 0)
        .ok_or_else(|| Error::QueryFailed("Display has invalid horizontal bounds".into()))?;
    let height = rect
        .bottom
        .checked_sub(rect.top)
        .and_then(|height| u32::try_from(height).ok())
        .filter(|height| *height > 0)
        .ok_or_else(|| Error::QueryFailed("Display has invalid vertical bounds".into()))?;
    Ok(LogicalRect {
        x: rect.left,
        y: rect.top,
        width,
        height,
    })
}

pub fn get_mouse_position() -> Result<Position> {
    with_dpi_awareness(|| {
        let mut point = POINT::default();
        unsafe {
            GetCursorPos(&mut point)
                .map_err(|error| Error::QueryFailed(format!("GetCursorPos failed: {error}")))?;
        }
        Ok(Position {
            x: point.x,
            y: point.y,
        })
    })
}

pub fn move_mouse_to(x: i32, y: i32) -> Result<()> {
    with_dpi_awareness(|| {
        unsafe {
            SetCursorPos(x, y)
                .map_err(|error| Error::MoveFailed(format!("SetCursorPos failed: {error}")))?;
        }
        Ok(())
    })
}
