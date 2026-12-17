//! Synchronous napi-rs bindings for the Agent v1 JSON API.

use napi::{Error, Result};
use napi_derive::napi;
use usehid::AgentHID as CoreAgentHID;

/// A synchronous Agent v1 JSON client.
///
/// Calls execute on Node's event-loop thread. Actions that type, animate, or
/// otherwise wait can block that thread until they finish.
#[napi(js_name = "AgentHID")]
pub struct AgentHid {
    inner: Option<CoreAgentHID>,
}

#[napi]
impl AgentHid {
    #[napi(constructor)]
    pub fn new() -> Self {
        Self {
            inner: Some(CoreAgentHID::new()),
        }
    }

    /// Execute one Agent v1 JSON request and return its JSON response.
    #[napi(js_name = "executeJson")]
    pub fn execute_json(&mut self, json: String) -> Result<String> {
        let inner = self.inner.as_mut().ok_or_else(closed_error)?;
        let result = inner.execute_json(&json);
        serde_json::to_string(&result).map_err(|error| {
            Error::from_reason(format!("Failed to serialize Agent result: {error}"))
        })
    }

    /// Release native resources. This operation is idempotent.
    #[napi]
    pub fn close(&mut self) {
        self.inner.take();
    }
}

impl Default for AgentHid {
    fn default() -> Self {
        Self::new()
    }
}

fn closed_error() -> Error {
    Error::from_reason("AgentHID is closed; create a new instance before calling executeJson")
}
