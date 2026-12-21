use std::io;

use thiserror::Error;

pub type Result<T> = std::result::Result<T, SyncError>;

#[derive(Debug, Error)]
pub enum SyncError {
    #[error("I/O error: {0}")]
    Io(#[from] io::Error),

    #[error("serialization error: {0}")]
    Json(#[from] serde_json::Error),

    #[error("invalid pairing code format")]
    InvalidPairingCode,

    #[error("pairing code has expired")]
    PairingCodeExpired,

    #[error("secure channel authentication failed")]
    AuthenticationFailed,

    #[error("remote device does not match the expected public key")]
    UntrustedPeer,

    #[error("secure channel protocol error")]
    Protocol,

    #[error("frame is empty")]
    EmptyFrame,

    #[error("frame exceeds the configured limit of {limit} bytes")]
    FrameTooLarge { limit: usize },

    #[error("peer {0} has been revoked")]
    PeerRevoked(String),

    #[error("peer {0} was not found")]
    PeerNotFound(String),

    #[error("invalid identity material: {0}")]
    InvalidIdentity(&'static str),

    #[error("Windows data protection failed: {0}")]
    DataProtection(&'static str),

    #[error("invalid input: {0}")]
    InvalidInput(String),

    #[error("mDNS error: {0}")]
    Mdns(String),
}

impl From<snow::Error> for SyncError {
    fn from(_: snow::Error) -> Self {
        // Snow's errors intentionally do not expose key material. Collapse them
        // into a single message so authentication failures stay indistinguishable.
        Self::AuthenticationFailed
    }
}
