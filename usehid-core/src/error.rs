//! Error types for useHID

use thiserror::Error;

#[derive(Error, Debug)]
pub enum Error {
    #[error("Device not created")]
    DeviceNotCreated,

    #[error("Device already exists")]
    DeviceAlreadyExists,

    #[error("Failed to create device: {0}")]
    CreateFailed(String),

    #[error("Failed to send report: {0}")]
    SendFailed(String),

    #[error("Platform not supported: {0}")]
    PlatformNotSupported(String),

    #[error("Invalid key: {0}")]
    InvalidKey(String),

    #[error("Unsupported character: {0:?}")]
    UnsupportedCharacter(char),

    #[error("Invalid action: {0}")]
    InvalidAction(String),

    #[error("Query failed: {0}")]
    QueryFailed(String),

    #[error("Move failed: {0}")]
    MoveFailed(String),

    #[error("Failsafe triggered: {0}")]
    FailsafeTriggered(String),

    #[error("Screenshot failed: {0}")]
    ScreenshotFailed(String),

    #[error("Accessibility failed: {0}")]
    AccessibilityFailed(String),

    #[error("Permission denied: {0}")]
    PermissionDenied(String),

    #[error("Target not found: {0}")]
    TargetNotFound(String),

    #[error("Target is stale: {0}")]
    TargetStale(String),

    #[error("Action cancelled: {0}")]
    Cancelled(String),

    #[error("Agent is busy: {0}")]
    Busy(String),

    #[error("Verification failed: {0}")]
    VerificationFailed(String),

    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),

    #[error("JSON error: {0}")]
    Json(#[from] serde_json::Error),
}

impl From<crate::failsafe::FailsafeError> for Error {
    fn from(error: crate::failsafe::FailsafeError) -> Self {
        Self::FailsafeTriggered(error.to_string())
    }
}

pub type Result<T> = std::result::Result<T, Error>;
