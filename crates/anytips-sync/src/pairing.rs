use std::{
    fmt,
    time::{Duration, SystemTime},
};

use rand::Rng;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use zeroize::Zeroizing;

use crate::error::{Result, SyncError};

pub const DEFAULT_PAIRING_TTL: Duration = Duration::from_secs(300);
pub const PAIRING_CODE_LENGTH: usize = 8;
const ALPHABET: &[u8] = b"23456789ABCDEFGHJKLMNPQRSTUVWXYZ";
const PSK_DOMAIN: &[u8] = b"anytips pairing psk v1\0";

/// A one-time, eight-character pairing code with an absolute expiry.
///
/// The code is deliberately excluded from `Debug` output. Verification is
/// constant-time after normalization, and expired codes can never derive a PSK.
pub struct PairingCode {
    value: Zeroizing<String>,
    expires_at: SystemTime,
}

impl PairingCode {
    pub fn generate(ttl: Duration) -> Self {
        let mut rng = rand::rng();
        let value = (0..PAIRING_CODE_LENGTH)
            .map(|_| ALPHABET[rng.random_range(0..ALPHABET.len())] as char)
            .collect::<String>();
        Self {
            value: Zeroizing::new(value),
            expires_at: SystemTime::now() + ttl,
        }
    }

    pub fn from_manual(input: &str, ttl: Duration) -> Result<Self> {
        let normalized = normalize_code(input).ok_or(SyncError::InvalidPairingCode)?;
        Ok(Self {
            value: Zeroizing::new(normalized),
            expires_at: SystemTime::now() + ttl,
        })
    }

    pub fn value(&self) -> &str {
        &self.value
    }

    pub fn expires_at(&self) -> SystemTime {
        self.expires_at
    }

    pub fn is_expired(&self) -> bool {
        SystemTime::now() >= self.expires_at
    }

    pub fn remaining(&self) -> Duration {
        self.expires_at
            .duration_since(SystemTime::now())
            .unwrap_or(Duration::ZERO)
    }

    pub fn verify(&self, candidate: &str) -> bool {
        if self.is_expired() {
            return false;
        }
        let Some(candidate) = normalize_code(candidate) else {
            return false;
        };
        let left = self.value.as_bytes();
        let right = candidate.as_bytes();
        left.len() == right.len() && bool::from(left.ct_eq(right))
    }

    pub fn derive_psk(&self) -> Result<Zeroizing<[u8; 32]>> {
        if self.is_expired() {
            return Err(SyncError::PairingCodeExpired);
        }
        let mut hasher = Sha256::new();
        hasher.update(PSK_DOMAIN);
        hasher.update(self.value.as_bytes());
        let digest = hasher.finalize();
        let mut psk = Zeroizing::new([0_u8; 32]);
        psk.copy_from_slice(&digest);
        Ok(psk)
    }
}

impl fmt::Debug for PairingCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("PairingCode")
            .field("value", &"[REDACTED]")
            .field("expires_at", &self.expires_at)
            .finish()
    }
}

fn normalize_code(input: &str) -> Option<String> {
    let normalized = input
        .chars()
        .filter(|character| !character.is_ascii_whitespace() && *character != '-')
        .flat_map(char::to_uppercase)
        .collect::<String>();
    if normalized.len() != PAIRING_CODE_LENGTH {
        return None;
    }
    if !normalized.bytes().all(|byte| ALPHABET.contains(&byte)) {
        return None;
    }
    Some(normalized)
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn generated_codes_have_required_shape_and_variety() {
        let mut seen = HashSet::new();
        for _ in 0..128 {
            let code = PairingCode::generate(DEFAULT_PAIRING_TTL);
            assert_eq!(code.value().len(), PAIRING_CODE_LENGTH);
            assert!(code.value().bytes().all(|byte| ALPHABET.contains(&byte)));
            seen.insert(code.value().to_owned());
        }
        assert!(seen.len() >= 120, "pairing codes unexpectedly repeated");
    }

    #[test]
    fn verification_normalizes_separators_and_case() {
        let code = PairingCode::from_manual("abcd-efgh", DEFAULT_PAIRING_TTL).unwrap();
        assert_eq!(code.value(), "ABCDEFGH");
        assert!(code.verify("ABCD EFGH"));
        assert!(code.verify("abcdefgh"));
        assert!(!code.verify("ABCDEFGJ"));
        assert!(!code.verify("short"));
    }

    #[test]
    fn ambiguous_characters_are_rejected() {
        assert!(PairingCode::from_manual("ABCDEFGI", DEFAULT_PAIRING_TTL).is_err());
        assert!(PairingCode::from_manual("ABCDEFG0", DEFAULT_PAIRING_TTL).is_err());
        assert!(PairingCode::from_manual("ABCDEFG1", DEFAULT_PAIRING_TTL).is_err());
        assert!(PairingCode::from_manual("ABCDEFGO", DEFAULT_PAIRING_TTL).is_err());
    }

    #[test]
    fn expired_code_never_verifies_or_derives_a_key() {
        let code = PairingCode::generate(Duration::ZERO);
        assert!(code.is_expired());
        assert!(!code.verify(code.value()));
        assert!(matches!(
            code.derive_psk(),
            Err(SyncError::PairingCodeExpired)
        ));
    }

    #[test]
    fn debug_output_never_contains_the_code() {
        let code = PairingCode::generate(DEFAULT_PAIRING_TTL);
        let debug = format!("{code:?}");
        assert!(!debug.contains(code.value()));
        assert!(debug.contains("REDACTED"));
    }
}
