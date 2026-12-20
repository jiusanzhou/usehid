//! Windows desktop window management using Win32 APIs.

use std::ffi::c_void;

use super::{WindowBounds, WindowInfo, WindowTarget};
use crate::error::{Error, Result};
use crate::windows_dpi::with_dpi_awareness;
use windows::core::PWSTR;
use windows::Win32::Foundation::{CloseHandle, BOOL, HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromWindow, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST,
};
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetWindowRect, GetWindowTextLengthW, GetWindowTextW, GetWindowThreadProcessId,
    IsIconic, IsWindow, IsWindowVisible, PostMessageW, SetForegroundWindow, SetWindowPos,
    ShowWindow, ShowWindowAsync, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SW_MAXIMIZE,
    SW_MINIMIZE, SW_RESTORE, WM_CLOSE,
};

pub fn list_windows() -> Result<Vec<WindowInfo>> {
    with_dpi_awareness(list_windows_inner)
}

fn list_windows_inner() -> Result<Vec<WindowInfo>> {
    let mut windows = Vec::new();
    unsafe {
        EnumWindows(
            Some(enum_windows_callback),
            LPARAM(&mut windows as *mut Vec<WindowInfo> as isize),
        )
        .map_err(|error| Error::QueryFailed(format!("EnumWindows failed: {error}")))?;
    }
    Ok(windows)
}

pub fn focus_window(target: &WindowTarget) -> Result<()> {
    with_dpi_awareness(|| focus_window_inner(target))
}

fn focus_window_inner(target: &WindowTarget) -> Result<()> {
    let hwnd = resolve_window(target)?;
    unsafe {
        // Restoring every window would also unmaximize it, so only restore icons.
        if IsIconic(hwnd).as_bool() {
            let _ = ShowWindow(hwnd, SW_RESTORE);
        }
        if !SetForegroundWindow(hwnd).as_bool() {
            return Err(Error::InvalidAction(format!(
                "SetForegroundWindow failed for window {}",
                window_id(hwnd)
            )));
        }
    }
    Ok(())
}

pub fn minimize_window(target: &WindowTarget) -> Result<()> {
    with_dpi_awareness(|| minimize_window_inner(target))
}

fn minimize_window_inner(target: &WindowTarget) -> Result<()> {
    let hwnd = resolve_window(target)?;
    unsafe {
        ShowWindowAsync(hwnd, SW_MINIMIZE)
            .ok()
            .map_err(|error| Error::InvalidAction(format!("Failed to minimize window: {error}")))?;
    }
    Ok(())
}

pub fn maximize_window(target: &WindowTarget) -> Result<()> {
    with_dpi_awareness(|| maximize_window_inner(target))
}

fn maximize_window_inner(target: &WindowTarget) -> Result<()> {
    let hwnd = resolve_window(target)?;
    unsafe {
        ShowWindowAsync(hwnd, SW_MAXIMIZE)
            .ok()
            .map_err(|error| Error::InvalidAction(format!("Failed to maximize window: {error}")))?;
    }
    Ok(())
}

pub fn move_window(target: &WindowTarget, x: i32, y: i32) -> Result<()> {
    with_dpi_awareness(|| move_window_inner(target, x, y))
}

fn move_window_inner(target: &WindowTarget, x: i32, y: i32) -> Result<()> {
    let hwnd = resolve_window(target)?;
    unsafe {
        SetWindowPos(
            hwnd,
            HWND(std::ptr::null_mut()),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .map_err(|error| {
            Error::InvalidAction(format!(
                "SetWindowPos failed while moving window {}: {error}",
                window_id(hwnd)
            ))
        })
    }
}

pub fn resize_window(target: &WindowTarget, width: u32, height: u32) -> Result<()> {
    with_dpi_awareness(|| resize_window_inner(target, width, height))
}

fn resize_window_inner(target: &WindowTarget, width: u32, height: u32) -> Result<()> {
    let hwnd = resolve_window(target)?;
    let width = i32::try_from(width).map_err(|_| {
        Error::InvalidAction("Window width exceeds the Win32 supported range".into())
    })?;
    let height = i32::try_from(height).map_err(|_| {
        Error::InvalidAction("Window height exceeds the Win32 supported range".into())
    })?;

    unsafe {
        SetWindowPos(
            hwnd,
            HWND(std::ptr::null_mut()),
            0,
            0,
            width,
            height,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        )
        .map_err(|error| {
            Error::InvalidAction(format!(
                "SetWindowPos failed while resizing window {}: {error}",
                window_id(hwnd)
            ))
        })
    }
}

pub fn close_window(target: &WindowTarget) -> Result<()> {
    with_dpi_awareness(|| close_window_inner(target))
}

fn close_window_inner(target: &WindowTarget) -> Result<()> {
    let hwnd = resolve_window(target)?;
    unsafe {
        PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0)).map_err(|error| {
            Error::InvalidAction(format!(
                "PostMessage(WM_CLOSE) failed for window {}: {error}",
                window_id(hwnd)
            ))
        })
    }
}

unsafe extern "system" fn enum_windows_callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let windows = &mut *(lparam.0 as *mut Vec<WindowInfo>);
    if let Some(info) = window_info(hwnd) {
        windows.push(info);
    }
    BOOL(1)
}

unsafe fn window_info(hwnd: HWND) -> Option<WindowInfo> {
    if !IsWindowVisible(hwnd).as_bool() {
        return None;
    }

    let title = window_title(hwnd)?;
    let mut rect = RECT::default();
    GetWindowRect(hwnd, &mut rect).ok()?;
    let width = u32::try_from(rect.right.checked_sub(rect.left)?).ok()?;
    let height = u32::try_from(rect.bottom.checked_sub(rect.top)?).ok()?;

    Some(WindowInfo {
        id: window_id(hwnd),
        title,
        app: process_executable(hwnd).unwrap_or_default(),
        bounds: WindowBounds {
            x: rect.left,
            y: rect.top,
            width,
            height,
        },
        display_id: window_display_id(hwnd),
    })
}

unsafe fn window_display_id(hwnd: HWND) -> Option<String> {
    let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
    if monitor.is_invalid() {
        return None;
    }

    let mut info = MONITORINFOEXW::default();
    info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
    if !GetMonitorInfoW(monitor, &mut info.monitorInfo).as_bool() {
        return None;
    }
    let device_end = info
        .szDevice
        .iter()
        .position(|character| *character == 0)
        .unwrap_or(info.szDevice.len());
    let id = String::from_utf16_lossy(&info.szDevice[..device_end]);
    (!id.is_empty()).then_some(id)
}

unsafe fn window_title(hwnd: HWND) -> Option<String> {
    let length = GetWindowTextLengthW(hwnd);
    if length <= 0 {
        return None;
    }

    let mut buffer = vec![0u16; length as usize + 1];
    let copied = GetWindowTextW(hwnd, &mut buffer);
    if copied <= 0 {
        return None;
    }
    Some(String::from_utf16_lossy(&buffer[..copied as usize]))
}

unsafe fn process_executable(hwnd: HWND) -> Option<String> {
    let mut process_id = 0u32;
    if GetWindowThreadProcessId(hwnd, Some(&mut process_id as *mut u32)) == 0 || process_id == 0 {
        return None;
    }

    let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process_id).ok()?;
    let mut buffer = vec![0u16; 32_768];
    let mut length = buffer.len() as u32;
    let query_result = QueryFullProcessImageNameW(
        process,
        PROCESS_NAME_WIN32,
        PWSTR(buffer.as_mut_ptr()),
        &mut length,
    );
    let _ = CloseHandle(process);
    query_result.ok()?;

    let path = String::from_utf16_lossy(&buffer[..length as usize]);
    Some(
        path.rsplit(['\\', '/'])
            .next()
            .filter(|name| !name.is_empty())
            .unwrap_or(&path)
            .to_owned(),
    )
}

pub(super) fn resolve_window(target: &WindowTarget) -> Result<HWND> {
    let hwnd = match (&target.id, &target.title) {
        (Some(id), None) => {
            let raw = id.parse::<usize>().map_err(|_| {
                Error::InvalidAction(format!(
                    "Invalid Windows window ID '{id}'; expected an HWND decimal string"
                ))
            })?;
            if raw == 0 {
                return Err(Error::InvalidAction(
                    "Windows window ID cannot be zero".into(),
                ));
            }
            HWND(raw as *mut c_void)
        }
        (None, Some(title)) => resolve_window_title(title)?,
        _ => {
            return Err(Error::InvalidAction(
                "Provide exactly one of 'id' or 'title' for a window action".into(),
            ))
        }
    };

    unsafe {
        if !IsWindow(hwnd).as_bool() {
            return Err(Error::InvalidAction(format!(
                "Window no longer exists: {}",
                window_id(hwnd)
            )));
        }
    }
    Ok(hwnd)
}

fn resolve_window_title(title: &str) -> Result<HWND> {
    let mut state = TitleSearch {
        title: title.to_owned(),
        matches: Vec::new(),
    };
    unsafe {
        EnumWindows(
            Some(find_window_title_callback),
            LPARAM(&mut state as *mut TitleSearch as isize),
        )
        .map_err(|error| Error::QueryFailed(format!("EnumWindows failed: {error}")))?;
    }

    match state.matches.len() {
        0 => Err(Error::InvalidAction(format!(
            "No visible window has the exact title '{title}'"
        ))),
        1 => Ok(state.matches[0]),
        count => Err(Error::InvalidAction(format!(
            "Window title '{title}' is ambiguous: {count} visible windows match; use a window ID"
        ))),
    }
}

struct TitleSearch {
    title: String,
    matches: Vec<HWND>,
}

unsafe extern "system" fn find_window_title_callback(hwnd: HWND, lparam: LPARAM) -> BOOL {
    let search = &mut *(lparam.0 as *mut TitleSearch);
    if IsWindowVisible(hwnd).as_bool() {
        if let Some(title) = window_title(hwnd) {
            if title == search.title {
                search.matches.push(hwnd);
            }
        }
    }
    BOOL(1)
}

fn window_id(hwnd: HWND) -> String {
    (hwnd.0 as usize).to_string()
}
