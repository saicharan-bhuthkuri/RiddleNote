use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyncError {
    InvalidPath(String),
    Unauthorized(String),
    CorruptData(String),
    Io(String),
    Crypto(String),
    NotFound(String),
    Conflict(String),
    Cancelled,
}

impl fmt::Display for SyncError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            SyncError::InvalidPath(m) => write!(f, "invalid path: {m}"),
            SyncError::Unauthorized(m) => write!(f, "unauthorized: {m}"),
            SyncError::CorruptData(m) => write!(f, "corrupt data: {m}"),
            SyncError::Io(m) => write!(f, "io error: {m}"),
            SyncError::Crypto(m) => write!(f, "crypto error: {m}"),
            SyncError::NotFound(m) => write!(f, "not found: {m}"),
            SyncError::Conflict(m) => write!(f, "conflict: {m}"),
            SyncError::Cancelled => write!(f, "operation cancelled"),
        }
    }
}

impl std::error::Error for SyncError {}

impl From<std::io::Error> for SyncError {
    fn from(e: std::io::Error) -> Self {
        SyncError::Io(e.to_string())
    }
}

impl From<serde_json::Error> for SyncError {
    fn from(e: serde_json::Error) -> Self {
        SyncError::CorruptData(e.to_string())
    }
}

impl From<SyncError> for String {
    fn from(e: SyncError) -> Self {
        e.to_string()
    }
}

pub type SyncResult<T> = Result<T, SyncError>;
