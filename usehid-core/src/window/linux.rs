//! X11/XWayland window enumeration and management.

use super::{WindowBounds, WindowInfo, WindowTarget};
use crate::error::{Error, Result};
use std::collections::HashSet;
use std::ffi::CStr;
use std::os::raw::{c_char, c_int, c_long, c_uchar, c_ulong, c_void};
use std::ptr;
use std::slice;
use x11::xlib;

struct XDisplay(*mut xlib::Display);

impl XDisplay {
    fn open() -> Result<Self> {
        // A null name asks Xlib to use DISPLAY. The returned display is owned by
        // this guard and is closed exactly once on drop.
        let display = unsafe { xlib::XOpenDisplay(ptr::null()) };
        if display.is_null() {
            Err(Error::QueryFailed(
                "Failed to open the X11 display; ensure DISPLAY is set".into(),
            ))
        } else {
            Ok(Self(display))
        }
    }

    fn root(&self) -> xlib::Window {
        // The display remains open for the guard's entire lifetime.
        unsafe { xlib::XDefaultRootWindow(self.0) }
    }

    fn screen(&self) -> c_int {
        // The display remains open for the guard's entire lifetime.
        unsafe { xlib::XDefaultScreen(self.0) }
    }

    fn flush(&self) {
        // Flush queued requests without waiting for replies or desktop state.
        unsafe {
            xlib::XFlush(self.0);
        }
    }
}

impl Drop for XDisplay {
    fn drop(&mut self) {
        // XOpenDisplay transferred ownership of this connection to the guard.
        unsafe {
            xlib::XCloseDisplay(self.0);
        }
    }
}

struct XFreePtr<T>(*mut T);

impl<T> XFreePtr<T> {
    fn new(pointer: *mut T) -> Self {
        Self(pointer)
    }
}

impl<T> Drop for XFreePtr<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // Xlib allocated this buffer and requires XFree rather than free.
            unsafe {
                xlib::XFree(self.0.cast::<c_void>());
            }
        }
    }
}

struct Property {
    data: XFreePtr<c_uchar>,
    format: c_int,
    items: usize,
    bytes_after: c_ulong,
}

impl Property {
    fn bytes(&self) -> Option<&[u8]> {
        if self.format != 8 || (self.items != 0 && self.data.0.is_null()) {
            return None;
        }
        if self.items == 0 {
            return Some(&[]);
        }
        // XGetWindowProperty returns exactly `items` bytes for format 8 and
        // retains ownership until this guard is dropped.
        Some(unsafe { slice::from_raw_parts(self.data.0, self.items) })
    }

    fn longs(&self) -> Option<&[c_long]> {
        if self.format != 32 || (self.items != 0 && self.data.0.is_null()) {
            return None;
        }
        if self.items == 0 {
            return Some(&[]);
        }
        // Xlib represents format-32 properties as an aligned array of c_long,
        // including on 64-bit hosts, and returns exactly `items` elements.
        Some(unsafe { slice::from_raw_parts(self.data.0.cast::<c_long>(), self.items) })
    }
}

fn raw_property(
    display: &XDisplay,
    window: xlib::Window,
    name: xlib::Atom,
    property_type: xlib::Atom,
    long_length: c_long,
) -> Result<Option<Property>> {
    let mut actual_type = 0;
    let mut actual_format = 0;
    let mut items = 0;
    let mut bytes_after = 0;
    let mut data = ptr::null_mut();

    // The returned buffer belongs to Xlib. It is guarded immediately so every
    // early return releases it, including type mismatches and conversion errors.
    let status = unsafe {
        xlib::XGetWindowProperty(
            display.0,
            window,
            name,
            0,
            long_length,
            0,
            property_type,
            &mut actual_type,
            &mut actual_format,
            &mut items,
            &mut bytes_after,
            &mut data,
        )
    };
    let data = XFreePtr::new(data);

    if status != xlib::Success as c_int {
        return Err(Error::QueryFailed(format!(
            "XGetWindowProperty failed with status {status}"
        )));
    }
    if actual_type == 0 {
        return Ok(None);
    }

    let items = usize::try_from(items)
        .map_err(|_| Error::QueryFailed("X11 property is too large for this platform".into()))?;
    Ok(Some(Property {
        data,
        format: actual_format,
        items,
        bytes_after,
    }))
}

fn property(
    display: &XDisplay,
    window: xlib::Window,
    name: xlib::Atom,
    property_type: xlib::Atom,
) -> Result<Option<Property>> {
    // First determine the complete size. A zero-length read still returns the
    // property type, format, and byte count without truncating long strings.
    let Some(size) = raw_property(display, window, name, property_type, 0)? else {
        return Ok(None);
    };
    if size.bytes_after == 0 {
        return Ok(Some(size));
    }

    let long_length = size
        .bytes_after
        .checked_add(3)
        .ok_or_else(|| Error::QueryFailed("X11 property size overflow".into()))?
        / 4;
    let long_length = c_long::try_from(long_length)
        .map_err(|_| Error::QueryFailed("X11 property is too large".into()))?;
    raw_property(display, window, name, property_type, long_length)
}

fn atom(display: &XDisplay, name: &CStr, only_if_exists: bool) -> xlib::Atom {
    // The CString outlives this synchronous request; XInternAtom copies the name.
    unsafe { xlib::XInternAtom(display.0, name.as_ptr(), only_if_exists as c_int) }
}

fn required_atom(display: &XDisplay, name: &CStr) -> Result<xlib::Atom> {
    let atom = atom(display, name, false);
    if atom == 0 {
        Err(Error::QueryFailed(format!(
            "Failed to intern X11 atom {:?}",
            name.to_string_lossy()
        )))
    } else {
        Ok(atom)
    }
}

fn query_tree(display: &XDisplay, window: xlib::Window) -> Result<Vec<xlib::Window>> {
    let mut root = 0;
    let mut parent = 0;
    let mut children = ptr::null_mut();
    let mut count = 0;

    // XQueryTree allocates the child array. Guard it before checking the return
    // status so the array is released on all paths.
    let status = unsafe {
        xlib::XQueryTree(
            display.0,
            window,
            &mut root,
            &mut parent,
            &mut children,
            &mut count,
        )
    };
    let children = XFreePtr::new(children);
    if status == 0 {
        return Err(Error::QueryFailed("XQueryTree failed".into()));
    }
    if count == 0 {
        return Ok(Vec::new());
    }
    if children.0.is_null() {
        return Err(Error::QueryFailed(
            "XQueryTree returned a null child array".into(),
        ));
    }

    let count = usize::try_from(count)
        .map_err(|_| Error::QueryFailed("Too many X11 child windows".into()))?;
    // XQueryTree returned `count` initialized Window entries in this array.
    Ok(unsafe { slice::from_raw_parts(children.0, count) }.to_vec())
}

fn window_ids(display: &XDisplay) -> Result<Vec<xlib::Window>> {
    let client_list = atom(display, c"_NET_CLIENT_LIST", true);
    if client_list != 0 {
        if let Some(property) = property(display, display.root(), client_list, xlib::XA_WINDOW)? {
            if let Some(windows) = property.longs() {
                // Format-32 values are wire-format XIDs. Convert through u32 so
                // the bits remain correct on both 32-bit and 64-bit c_long.
                return Ok(windows
                    .iter()
                    .map(|&window| (window as u32) as xlib::Window)
                    .filter(|&window| window != 0)
                    .collect());
            }
        }
    }

    // Minimal window managers may not expose _NET_CLIENT_LIST.
    query_tree(display, display.root())
}

fn string_property(
    display: &XDisplay,
    window: xlib::Window,
    name: xlib::Atom,
    property_type: xlib::Atom,
) -> Result<Option<String>> {
    let Some(property) = property(display, window, name, property_type)? else {
        return Ok(None);
    };
    let Some(bytes) = property.bytes() else {
        return Ok(None);
    };
    Ok(Some(
        String::from_utf8_lossy(bytes)
            .trim_end_matches('\0')
            .to_owned(),
    ))
}

fn window_title(display: &XDisplay, window: xlib::Window) -> Result<String> {
    let net_wm_name = atom(display, c"_NET_WM_NAME", true);
    let utf8_string = atom(display, c"UTF8_STRING", true);
    if net_wm_name != 0 && utf8_string != 0 {
        if let Some(title) = string_property(display, window, net_wm_name, utf8_string)? {
            return Ok(title);
        }
    }

    let mut title: *mut c_char = ptr::null_mut();
    // XFetchName allocates a NUL-terminated legacy WM_NAME string. XFreePtr
    // handles cleanup after CStr has copied it into an owned Rust String.
    let status = unsafe { xlib::XFetchName(display.0, window, &mut title) };
    let title = XFreePtr::new(title);
    if status == 0 || title.0.is_null() {
        return Ok(String::new());
    }
    // The pointer is non-null and XFetchName guarantees NUL termination.
    Ok(unsafe { CStr::from_ptr(title.0) }
        .to_string_lossy()
        .into_owned())
}

fn window_app(display: &XDisplay, window: xlib::Window) -> String {
    let mut hint = xlib::XClassHint {
        res_name: ptr::null_mut(),
        res_class: ptr::null_mut(),
    };
    // XGetClassHint allocates both strings independently. Guard both pointers
    // before inspecting them so partial results are also cleaned up correctly.
    let status = unsafe { xlib::XGetClassHint(display.0, window, &mut hint) };
    let name = XFreePtr::new(hint.res_name);
    let class = XFreePtr::new(hint.res_class);
    if status == 0 {
        return String::new();
    }

    let class_name = if class.0.is_null() {
        None
    } else {
        // XClassHint strings are NUL-terminated when returned by Xlib.
        Some(unsafe { CStr::from_ptr(class.0) }.to_string_lossy())
    };
    let resource_name = if name.0.is_null() {
        None
    } else {
        // XClassHint strings are NUL-terminated when returned by Xlib.
        Some(unsafe { CStr::from_ptr(name.0) }.to_string_lossy())
    };

    class_name
        .filter(|value| !value.is_empty())
        .or(resource_name)
        .unwrap_or_default()
        .into_owned()
}

fn window_bounds(display: &XDisplay, window: xlib::Window) -> Result<WindowBounds> {
    let mut root = 0;
    let mut x = 0;
    let mut y = 0;
    let mut width = 0;
    let mut height = 0;
    let mut border_width = 0;
    let mut depth = 0;

    // All output pointers refer to initialized local values. XGetGeometry does
    // not retain them or allocate memory.
    if unsafe {
        xlib::XGetGeometry(
            display.0,
            window,
            &mut root,
            &mut x,
            &mut y,
            &mut width,
            &mut height,
            &mut border_width,
            &mut depth,
        )
    } == 0
    {
        return Err(Error::QueryFailed(format!(
            "XGetGeometry failed for window {window}"
        )));
    }

    let mut root_x = 0;
    let mut root_y = 0;
    let mut child = 0;
    // Translate the client origin into root coordinates; this also handles
    // windows reparented into a window-manager frame.
    if unsafe {
        xlib::XTranslateCoordinates(
            display.0,
            window,
            root,
            0,
            0,
            &mut root_x,
            &mut root_y,
            &mut child,
        )
    } != 0
    {
        x = root_x;
        y = root_y;
    }

    Ok(WindowBounds {
        x,
        y,
        width,
        height,
    })
}

fn list_windows_on(display: &XDisplay) -> Result<Vec<WindowInfo>> {
    let mut seen = HashSet::new();
    let mut windows = Vec::new();
    for id in window_ids(display)? {
        if !seen.insert(id) {
            continue;
        }
        // A client can disappear between enumeration and metadata queries.
        let Ok(bounds) = window_bounds(display, id) else {
            continue;
        };
        windows.push(WindowInfo {
            id: id.to_string(),
            title: window_title(display, id)?,
            app: window_app(display, id),
            bounds,
            display_id: crate::screen::display_for_rect(bounds)
                .ok()
                .flatten()
                .map(|display| display.id),
        });
    }
    Ok(windows)
}

fn resolve_target(display: &XDisplay, target: &WindowTarget) -> Result<xlib::Window> {
    match (&target.id, &target.title) {
        (Some(id), None) => {
            if id.is_empty() {
                return Err(Error::InvalidAction("Window ID cannot be empty".into()));
            }
            let window = id.parse::<xlib::Window>().map_err(|_| {
                Error::InvalidAction(format!(
                    "Invalid X11 window ID '{id}'; expected an unsigned decimal XID"
                ))
            })?;
            if window == 0 {
                return Err(Error::InvalidAction(
                    "X11 window ID 0 is not a valid window".into(),
                ));
            }
            Ok(window)
        }
        (None, Some(title)) => {
            if title.is_empty() {
                return Err(Error::InvalidAction("Window title cannot be empty".into()));
            }
            let matches: Vec<_> = list_windows_on(display)?
                .into_iter()
                .filter(|window| &window.title == title)
                .collect();
            match matches.as_slice() {
                [window] => window.id.parse::<xlib::Window>().map_err(|_| {
                    Error::QueryFailed(format!("Invalid enumerated X11 window ID '{}'", window.id))
                }),
                [] => Err(Error::QueryFailed(format!(
                    "No X11 window has the exact title '{title}'"
                ))),
                _ => Err(Error::InvalidAction(format!(
                    "Window title '{title}' matches multiple windows; use an ID instead"
                ))),
            }
        }
        _ => Err(Error::InvalidAction(
            "Provide exactly one of 'id' or 'title' for a window action".into(),
        )),
    }
}

fn send_client_message(
    display: &XDisplay,
    destination: xlib::Window,
    window: xlib::Window,
    message_type: xlib::Atom,
    values: [c_long; 5],
    event_mask: c_long,
) -> Result<()> {
    let mut data = xlib::ClientMessageData::default();
    data.as_longs_mut().copy_from_slice(&values);
    let mut event = xlib::XEvent {
        client_message: xlib::XClientMessageEvent {
            type_: xlib::ClientMessage,
            serial: 0,
            send_event: 0,
            display: display.0,
            window,
            message_type,
            format: 32,
            data,
        },
    };

    // XSendEvent copies the initialized event synchronously. The event union is
    // stack-owned and requires no Xlib cleanup.
    let status = unsafe { xlib::XSendEvent(display.0, destination, 0, event_mask, &mut event) };
    if status == 0 {
        Err(Error::QueryFailed(format!(
            "XSendEvent failed for X11 window {window}"
        )))
    } else {
        display.flush();
        Ok(())
    }
}

pub fn list_windows() -> Result<Vec<WindowInfo>> {
    list_windows_on(&XDisplay::open()?)
}

pub fn focus_window(target: &WindowTarget) -> Result<()> {
    let display = XDisplay::open()?;
    let window = resolve_target(&display, target)?;
    let active_window = required_atom(&display, c"_NET_ACTIVE_WINDOW")?;
    send_client_message(
        &display,
        display.root(),
        window,
        active_window,
        [2, xlib::CurrentTime as c_long, 0, 0, 0],
        xlib::SubstructureRedirectMask | xlib::SubstructureNotifyMask,
    )?;

    // These requests also support minimal window managers that do not handle
    // _NET_ACTIVE_WINDOW. The EWMH request above handles unminimizing clients.
    unsafe {
        xlib::XRaiseWindow(display.0, window);
        xlib::XSetInputFocus(display.0, window, xlib::RevertToParent, xlib::CurrentTime);
    }
    display.flush();
    Ok(())
}

pub fn minimize_window(target: &WindowTarget) -> Result<()> {
    let display = XDisplay::open()?;
    let window = resolve_target(&display, target)?;
    // XIconifyWindow queues an ICCCM iconification request for this screen.
    let status = unsafe { xlib::XIconifyWindow(display.0, window, display.screen()) };
    if status == 0 {
        return Err(Error::QueryFailed(format!(
            "XIconifyWindow failed for X11 window {window}"
        )));
    }
    display.flush();
    Ok(())
}

pub fn maximize_window(target: &WindowTarget) -> Result<()> {
    let display = XDisplay::open()?;
    let window = resolve_target(&display, target)?;
    let wm_state = required_atom(&display, c"_NET_WM_STATE")?;
    let horizontal = required_atom(&display, c"_NET_WM_STATE_MAXIMIZED_HORZ")?;
    let vertical = required_atom(&display, c"_NET_WM_STATE_MAXIMIZED_VERT")?;
    // Action 1 adds both maximization states; source 2 identifies a pager/tool.
    send_client_message(
        &display,
        display.root(),
        window,
        wm_state,
        [1, horizontal as c_long, vertical as c_long, 2, 0],
        xlib::SubstructureRedirectMask | xlib::SubstructureNotifyMask,
    )
}

pub fn move_window(target: &WindowTarget, x: i32, y: i32) -> Result<()> {
    let display = XDisplay::open()?;
    let window = resolve_target(&display, target)?;
    // Configure requests use root coordinates when redirected by a WM. For an
    // unmanaged window they use its parent coordinates, as defined by Xlib.
    let status = unsafe { xlib::XMoveWindow(display.0, window, x, y) };
    if status == 0 {
        return Err(Error::QueryFailed(format!(
            "XMoveWindow failed for X11 window {window}"
        )));
    }
    display.flush();
    Ok(())
}

pub fn resize_window(target: &WindowTarget, width: u32, height: u32) -> Result<()> {
    let display = XDisplay::open()?;
    let window = resolve_target(&display, target)?;
    // u32 matches Xlib's c_uint dimensions; the shared API rejects zero sizes.
    let status = unsafe { xlib::XResizeWindow(display.0, window, width, height) };
    if status == 0 {
        return Err(Error::QueryFailed(format!(
            "XResizeWindow failed for X11 window {window}"
        )));
    }
    display.flush();
    Ok(())
}

pub fn close_window(target: &WindowTarget) -> Result<()> {
    let display = XDisplay::open()?;
    let window = resolve_target(&display, target)?;
    let protocols = required_atom(&display, c"WM_PROTOCOLS")?;
    let delete_window = required_atom(&display, c"WM_DELETE_WINDOW")?;
    // Ask the client to close gracefully instead of destroying its XID, which
    // would discard the window without giving the application a chance to save.
    send_client_message(
        &display,
        window,
        window,
        protocols,
        [
            delete_window as c_long,
            xlib::CurrentTime as c_long,
            0,
            0,
            0,
        ],
        0,
    )
}
