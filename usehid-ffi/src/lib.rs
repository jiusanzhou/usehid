//! Versioned C ABI for the useHID Agent v1 JSON contract.
//!
//! Every exported function catches Rust panics. Returned strings belong to the
//! caller and must be released with [`usehid_agent_string_free`]. C callers
//! must synchronize close with execution; higher-level bindings may provide
//! stronger close semantics.

use std::alloc::{alloc, Layout};
use std::ffi::{c_char, CStr, CString};
use std::io::{self, Write};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::ptr;
use std::sync::Mutex;

use usehid::AgentHID;

/// Current C ABI version. Agent JSON compatibility is versioned separately.
pub const USEHID_AGENT_ABI_VERSION: u32 = 1;

/// Opaque agent passed across the C boundary.
pub struct UsehidAgent {
    inner: Mutex<AgentHID>,
}

/// Returns the C ABI version.
#[no_mangle]
pub extern "C" fn usehid_agent_abi_version() -> u32 {
    USEHID_AGENT_ABI_VERSION
}

/// Creates an agent, returning null if construction fails.
#[no_mangle]
pub extern "C" fn usehid_agent_create() -> *mut UsehidAgent {
    catch_unwind(|| {
        let agent = AgentHID::new();
        let layout = Layout::new::<UsehidAgent>();
        // SAFETY: layout is non-zero and valid for UsehidAgent. A null result
        // is reported to C instead of invoking the global OOM abort handler.
        let handle = unsafe { alloc(layout) }.cast::<UsehidAgent>();
        if handle.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: handle points to a suitably aligned, writable allocation of
        // exactly the required size. It is initialized exactly once.
        unsafe {
            handle.write(UsehidAgent {
                inner: Mutex::new(agent),
            })
        };
        handle
    })
    .unwrap_or(ptr::null_mut())
}

#[derive(serde::Serialize)]
struct ErrorResponse<'a> {
    success: bool,
    error: &'a str,
    message: &'a str,
}

#[derive(Default)]
struct ResponseBuffer(Vec<u8>);

impl Write for ResponseBuffer {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        self.0.try_reserve(buffer.len()).map_err(|_| {
            io::Error::new(io::ErrorKind::OutOfMemory, "response allocation failed")
        })?;
        self.0.extend_from_slice(buffer);
        Ok(buffer.len())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn response_json<T: serde::Serialize>(response: &T) -> *mut c_char {
    let mut buffer = ResponseBuffer::default();
    if serde_json::to_writer(&mut buffer, response).is_err() || buffer.0.try_reserve(1).is_err() {
        return ptr::null_mut();
    }
    buffer.0.push(0);
    match CString::from_vec_with_nul(buffer.0) {
        Ok(response) => response.into_raw(),
        Err(_) => ptr::null_mut(),
    }
}

fn error_json(code: &str, message: &str) -> *mut c_char {
    response_json(&ErrorResponse {
        success: false,
        error: code,
        message,
    })
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct CancelRequest<'a> {
    action: &'a str,
    action_id: &'a str,
}

fn cancel_action_id(request: &str) -> Option<&str> {
    let request = serde_json::from_str::<CancelRequest<'_>>(request).ok()?;
    (request.action == "cancel").then_some(request.action_id)
}

fn execute_json(agent: *mut UsehidAgent, json: *const c_char) -> *mut c_char {
    if agent.is_null() {
        return ptr::null_mut();
    }
    if json.is_null() {
        return error_json("invalid_json", "JSON request pointer is null");
    }

    // SAFETY: The C contract requires a valid NUL-terminated request string.
    // The handle contract requires the caller to keep the allocation alive.
    let request = match unsafe { CStr::from_ptr(json) }.to_str() {
        Ok(request) => request,
        Err(_) => return error_json("invalid_json", "JSON request is not valid UTF-8"),
    };

    // SAFETY: Non-null handles come from usehid_agent_create and remain alive
    // for this call under the documented C lifetime contract.
    let agent = unsafe { &*agent };
    if let Some(action_id) = cancel_action_id(request) {
        return response_json(&AgentHID::cancel_action(action_id));
    }

    let mut agent = match agent.inner.lock() {
        Ok(agent) => agent,
        Err(poisoned) => poisoned.into_inner(),
    };
    let result = agent.execute_json(request);
    response_json(&result)
}

/// Executes an Agent v1 JSON request. See the public C header for ownership.
///
/// # Safety
/// `agent` must be null or a live handle, `json` must be null or a valid
/// NUL-terminated string, and the handle must remain alive for this call.
#[no_mangle]
pub unsafe extern "C" fn usehid_agent_execute_json(
    agent: *mut UsehidAgent,
    json: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| execute_json(agent, json))).unwrap_or(ptr::null_mut())
}

/// Frees a string returned by this library. Null is accepted.
///
/// # Safety
/// A non-null pointer must have been returned by this library, must still be
/// live, and must not be freed again.
#[no_mangle]
pub unsafe extern "C" fn usehid_agent_string_free(string: *mut c_char) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !string.is_null() {
            // SAFETY: The C contract requires a live pointer returned by this
            // library which has not previously been freed.
            drop(unsafe { CString::from_raw(string) });
        }
    }));
}

/// Destroys an agent. Null is accepted; C callers must not close twice.
///
/// # Safety
/// A non-null pointer must be a live handle returned by this library. It must
/// be closed exactly once, with no concurrent operations on the same handle.
#[no_mangle]
pub unsafe extern "C" fn usehid_agent_close(agent: *mut UsehidAgent) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !agent.is_null() {
            // SAFETY: The C contract requires one close per live handle and no
            // concurrent operations on that handle.
            drop(unsafe { Box::from_raw(agent) });
        }
    }));
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CString;
    use std::sync::mpsc::{self, RecvTimeoutError};
    use std::thread;
    use std::time::Duration;

    fn take_response(response: *mut c_char) -> String {
        assert!(!response.is_null());
        // SAFETY: response is a live string returned by this crate. Copy it
        // into an owned Rust string before releasing the FFI allocation.
        let value = unsafe { CStr::from_ptr(response) }
            .to_str()
            .unwrap()
            .to_owned();
        unsafe { usehid_agent_string_free(response) };
        value
    }

    #[test]
    fn abi_is_versioned() {
        assert_eq!(usehid_agent_abi_version(), 1);
    }

    #[test]
    fn null_arguments_are_safe() {
        assert!(unsafe { usehid_agent_execute_json(ptr::null_mut(), ptr::null()) }.is_null());
        unsafe {
            usehid_agent_string_free(ptr::null_mut());
            usehid_agent_close(ptr::null_mut());
        }

        let agent = usehid_agent_create();
        assert!(!agent.is_null());
        let response = take_response(unsafe { usehid_agent_execute_json(agent, ptr::null()) });
        let response: serde_json::Value = serde_json::from_str(&response).unwrap();
        assert_eq!(response["error"], "invalid_json");
        unsafe { usehid_agent_close(agent) };
    }

    #[test]
    fn invalid_utf8_is_an_agent_error() {
        let agent = usehid_agent_create();
        let request = [0xff, 0x00];
        let response =
            take_response(unsafe { usehid_agent_execute_json(agent, request.as_ptr().cast()) });
        assert!(response.contains("invalid_json"));
        unsafe { usehid_agent_close(agent) };
    }

    #[test]
    fn executes_the_core_contract() {
        let agent = usehid_agent_create();
        let request = CString::new(r#"{"action":"failsafe_status"}"#).unwrap();
        let response = take_response(unsafe { usehid_agent_execute_json(agent, request.as_ptr()) });
        let result: serde_json::Value = serde_json::from_str(&response).unwrap();
        assert_eq!(result["success"], true);
        unsafe { usehid_agent_close(agent) };
    }

    #[test]
    fn strict_cancel_bypasses_the_locked_agent() {
        let agent = usehid_agent_create();
        assert!(!agent.is_null());
        let agent_ref = unsafe { &*agent };
        let guard = agent_ref.inner.lock().unwrap();
        let (response_tx, response_rx) = mpsc::channel();

        thread::scope(|scope| {
            scope.spawn(|| {
                let request =
                    CString::new(r#"{"action":"cancel","action_id":"ffi-locked-cancel"}"#).unwrap();
                let response = take_response(unsafe {
                    usehid_agent_execute_json(
                        agent_ref as *const UsehidAgent as *mut UsehidAgent,
                        request.as_ptr(),
                    )
                });
                response_tx.send(response).unwrap();
            });

            let response = response_rx.recv_timeout(Duration::from_secs(1));
            drop(guard);
            let response =
                response.expect("cancel should complete without waiting for the agent mutex");
            let result: serde_json::Value = serde_json::from_str(&response).unwrap();
            assert_eq!(result["success"], true);
            assert_eq!(result["cancel"]["action_id"], "ffi-locked-cancel");
            assert_eq!(result["cancel"]["status"], "not_active");
        });

        unsafe { usehid_agent_close(agent) };
    }

    #[test]
    fn non_cancel_waits_for_the_locked_agent() {
        let agent = usehid_agent_create();
        assert!(!agent.is_null());
        let agent_ref = unsafe { &*agent };
        let guard = agent_ref.inner.lock().unwrap();
        let (started_tx, started_rx) = mpsc::channel();
        let (response_tx, response_rx) = mpsc::channel();

        thread::scope(|scope| {
            scope.spawn(|| {
                started_tx.send(()).unwrap();
                let request = CString::new(r#"{"action":"failsafe_status"}"#).unwrap();
                let response = take_response(unsafe {
                    usehid_agent_execute_json(
                        agent_ref as *const UsehidAgent as *mut UsehidAgent,
                        request.as_ptr(),
                    )
                });
                response_tx.send(response).unwrap();
            });

            started_rx.recv_timeout(Duration::from_secs(1)).unwrap();
            assert_eq!(
                response_rx.recv_timeout(Duration::from_millis(50)),
                Err(RecvTimeoutError::Timeout),
                "non-cancel request completed while the agent mutex was locked"
            );

            drop(guard);
            let response = response_rx
                .recv_timeout(Duration::from_secs(1))
                .expect("non-cancel request should run after the agent mutex is released");
            let result: serde_json::Value = serde_json::from_str(&response).unwrap();
            assert_eq!(result["success"], true);
        });

        unsafe { usehid_agent_close(agent) };
    }

    #[test]
    fn malformed_cancel_requests_keep_strict_core_validation() {
        let agent = usehid_agent_create();
        assert!(!agent.is_null());

        for request in [
            r#"{"action":"cancel"}"#,
            r#"{"action":"cancel","action_id":42}"#,
            r#"{"action":"cancel","action_id":"ffi-cancel","unknown":true}"#,
        ] {
            let request = CString::new(request).unwrap();
            let response =
                take_response(unsafe { usehid_agent_execute_json(agent, request.as_ptr()) });
            let result: serde_json::Value = serde_json::from_str(&response).unwrap();
            assert_eq!(result["success"], false);
            assert_eq!(result["error"], "invalid_params");
        }

        unsafe { usehid_agent_close(agent) };
    }
}
