use thiserror::Error;

/// Failures that can be surfaced by the local configuration and planning APIs.
#[derive(Debug, Error)]
pub enum ControlError {
    #[error("{0}")]
    InvalidConfig(String),
    #[error("The settings have changed since they were read")]
    ConfigOutdated,
    #[error("{0}")]
    Notification(String),
    #[error("{0}")]
    InvalidProfile(String),
    #[error("Profile does not exist")]
    ProfileNotFound,
    #[error("{0}")]
    Storage(String),
    #[error("Game catalog is not loaded")]
    CatalogUnavailable,
    #[error("An automatic session owns this capture")]
    SessionConflict,
    #[error("No capture device is connected")]
    DeviceUnavailable,
    #[error("Device transition in progress")]
    DeviceBusy,
    #[error("{0}")]
    InvalidRequest(String),
    /// A stable code of its own.
    #[error("{0}")]
    Update(&'static str),
    #[error("{0}")]
    Internal(String),
}
