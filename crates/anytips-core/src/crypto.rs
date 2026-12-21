use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, Payload};
use chacha20poly1305::{ChaCha20Poly1305, KeyInit, Nonce};
use hkdf::Hkdf;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use zeroize::Zeroizing;

use crate::error::{CoreError, CoreResult};

pub const KEY_LEN: usize = 32;
pub const NONCE_LEN: usize = 12;
pub const SALT_LEN: usize = 16;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct KdfParams {
    pub memory_kib: u32,
    pub iterations: u32,
    pub parallelism: u32,
}

impl Default for KdfParams {
    fn default() -> Self {
        #[cfg(test)]
        {
            return Self {
                memory_kib: 4 * 1024,
                iterations: 1,
                parallelism: 1,
            };
        }
        #[cfg(not(test))]
        Self {
            memory_kib: 64 * 1024,
            iterations: 3,
            parallelism: 1,
        }
    }
}

pub fn random_bytes<const N: usize>() -> CoreResult<[u8; N]> {
    let mut bytes = [0u8; N];
    getrandom::fill(&mut bytes).map_err(|err| CoreError::Crypto(err.to_string()))?;
    Ok(bytes)
}

pub fn derive_kek(
    password: &str,
    salt: &[u8],
    params: &KdfParams,
) -> CoreResult<Zeroizing<[u8; KEY_LEN]>> {
    let argon = Argon2::new(
        Algorithm::Argon2id,
        Version::V0x13,
        Params::new(
            params.memory_kib,
            params.iterations,
            params.parallelism,
            Some(KEY_LEN),
        )
        .map_err(|err| CoreError::Crypto(err.to_string()))?,
    );
    let mut output = Zeroizing::new([0u8; KEY_LEN]);
    argon
        .hash_password_into(password.as_bytes(), salt, output.as_mut())
        .map_err(|err| CoreError::Crypto(err.to_string()))?;
    Ok(output)
}

#[derive(Debug, Clone)]
pub struct SealedBytes {
    pub nonce: [u8; NONCE_LEN],
    pub ciphertext: Vec<u8>,
}

pub fn seal(key: &[u8; KEY_LEN], plaintext: &[u8], aad: &[u8]) -> CoreResult<SealedBytes> {
    let cipher =
        ChaCha20Poly1305::new_from_slice(key).map_err(|err| CoreError::Crypto(err.to_string()))?;
    let nonce_bytes = random_bytes::<NONCE_LEN>()?;
    let nonce = Nonce::from_slice(&nonce_bytes);
    let ciphertext = cipher
        .encrypt(
            nonce,
            Payload {
                msg: plaintext,
                aad,
            },
        )
        .map_err(|_| CoreError::Crypto("无法加密数据".to_string()))?;
    Ok(SealedBytes {
        nonce: nonce_bytes,
        ciphertext,
    })
}

pub fn open(
    key: &[u8; KEY_LEN],
    nonce: &[u8; NONCE_LEN],
    ciphertext: &[u8],
    aad: &[u8],
) -> CoreResult<Vec<u8>> {
    let cipher =
        ChaCha20Poly1305::new_from_slice(key).map_err(|err| CoreError::Crypto(err.to_string()))?;
    cipher
        .decrypt(
            Nonce::from_slice(nonce),
            Payload {
                msg: ciphertext,
                aad,
            },
        )
        .map_err(|_| CoreError::InvalidPassword)
}

pub fn derive_db_key(vault_key: &[u8; KEY_LEN]) -> CoreResult<Zeroizing<[u8; KEY_LEN]>> {
    let hkdf = Hkdf::<Sha256>::new(Some(b"anytips-sqlcipher-v1"), vault_key);
    let mut output = Zeroizing::new([0u8; KEY_LEN]);
    hkdf.expand(b"sqlcipher-database-key", output.as_mut())
        .map_err(|err| CoreError::Crypto(err.to_string()))?;
    Ok(output)
}

pub fn derive_snapshot_key(vault_key: &[u8; KEY_LEN]) -> CoreResult<Zeroizing<[u8; KEY_LEN]>> {
    let hkdf = Hkdf::<Sha256>::new(Some(b"anytips-sync-v1"), vault_key);
    let mut output = Zeroizing::new([0u8; KEY_LEN]);
    hkdf.expand(b"encrypted-snapshot-key", output.as_mut())
        .map_err(|err| CoreError::Crypto(err.to_string()))?;
    Ok(output)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn seal_open_roundtrip_and_aad_binding() {
        let key = random_bytes::<KEY_LEN>().unwrap();
        let sealed = seal(&key, b"secret payload", b"vault-a").unwrap();
        assert_eq!(
            open(&key, &sealed.nonce, &sealed.ciphertext, b"vault-a").unwrap(),
            b"secret payload"
        );
        assert!(open(&key, &sealed.nonce, &sealed.ciphertext, b"vault-b").is_err());
        let mut wrong = key;
        wrong[0] ^= 1;
        assert!(open(&wrong, &sealed.nonce, &sealed.ciphertext, b"vault-a").is_err());
    }

    #[test]
    fn argon2_is_deterministic_for_same_inputs() {
        let salt = [7u8; SALT_LEN];
        let params = KdfParams {
            memory_kib: 1024,
            iterations: 1,
            parallelism: 1,
        };
        let a = derive_kek("correct horse battery", &salt, &params).unwrap();
        let b = derive_kek("correct horse battery", &salt, &params).unwrap();
        let c = derive_kek("different password", &salt, &params).unwrap();
        assert_eq!(*a, *b);
        assert_ne!(*a, *c);
    }
}
