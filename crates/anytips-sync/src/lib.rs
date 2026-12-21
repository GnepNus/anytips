//! LAN transport primitives for AnyTips.
//!
//! This crate deliberately contains no vault or record logic. It provides:
//! * device identities protected by Windows DPAPI,
//! * one-time pairing codes,
//! * mutually authenticated Noise XX channels,
//! * bounded framed transport,
//! * a persistent public-key peer registry,
//! * mDNS advertisement and discovery.

mod channel;
mod discovery;
mod error;
mod identity;
mod pairing;
mod registry;
mod util;

pub use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
pub use channel::{
    ChannelConfig, DEFAULT_HANDSHAKE_TIMEOUT, DEFAULT_IO_TIMEOUT, DEFAULT_MAX_FRAME_SIZE,
    SecureChannel,
};
pub use discovery::{
    DiscoveredPeer, MdnsBrowser, MdnsPublisher, PROTOCOL_VERSION, SERVICE_TYPE, bind_listener,
    primary_local_ipv4, txt_preview,
};
pub use error::{Result, SyncError};
pub use identity::DeviceIdentity;
pub use pairing::{DEFAULT_PAIRING_TTL, PAIRING_CODE_LENGTH, PairingCode};
pub use registry::{PeerRecord, PeerRegistry};

/// Helper used by redacted debug implementations.
pub fn to_base64(bytes: &[u8]) -> String {
    BASE64.encode(bytes)
}

/// Encodes a 32-byte public key as canonical base64.
pub fn encode_public_key(public_key: &[u8; 32]) -> String {
    BASE64.encode(public_key)
}

/// Decodes a base64 public key, rejecting anything other than 32 bytes.
pub fn decode_public_key(encoded: &str) -> Result<[u8; 32]> {
    let decoded = BASE64
        .decode(encoded.trim().as_bytes())
        .map_err(|_| SyncError::InvalidIdentity("invalid base64 public key"))?;
    decoded
        .try_into()
        .map_err(|_| SyncError::InvalidIdentity("public key must be exactly 32 bytes"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_key_base64_round_trips_only_32_byte_keys() {
        let key = [0xAB_u8; 32];
        let encoded = encode_public_key(&key);
        assert_eq!(decode_public_key(&encoded).unwrap(), key);
        assert!(decode_public_key("not-base64!").is_err());
        assert!(decode_public_key(&BASE64.encode([1_u8; 16])).is_err());
    }
}
