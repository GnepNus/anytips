use std::{fs, path::Path};

use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use curve25519_dalek::montgomery::MontgomeryPoint;
use rand::Rng;
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::{
    error::{Result, SyncError},
    util::atomic_write,
};

const IDENTITY_VERSION: u32 = 1;
const META_FILE: &str = "device.identity.json";
const SECRET_FILE: &str = "device.secret";

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct IdentityMetadata {
    version: u32,
    device_id: String,
    name: String,
    public_key: String,
}

/// Stable device identity backed by an X25519 static key pair.
///
/// On Windows the private key is stored in a file encrypted with user-scoped
/// DPAPI (`CryptProtectData`, UI disabled). The public metadata is non-secret.
pub struct DeviceIdentity {
    device_id: String,
    name: String,
    private_key: Zeroizing<[u8; 32]>,
    public_key: [u8; 32],
}

impl DeviceIdentity {
    pub fn load_or_create(root: &Path, requested_name: &str) -> Result<Self> {
        fs::create_dir_all(root)?;
        let meta_path = root.join(META_FILE);
        let secret_path = root.join(SECRET_FILE);

        match (meta_path.exists(), secret_path.exists()) {
            (true, true) => load_existing(&meta_path, &secret_path),
            (false, false) => create_new(root, requested_name),
            _ => Err(SyncError::InvalidIdentity(
                "identity metadata and protected secret must exist together",
            )),
        }
    }

    /// Constructs an in-memory identity from supplied secret bytes.
    ///
    /// This is useful for deterministic tests and in-memory transports. Normal
    /// applications should call [`load_or_create`](Self::load_or_create).
    pub fn from_secret_bytes(device_id: &str, name: &str, secret: [u8; 32]) -> Result<Self> {
        if device_id.trim().is_empty() || name.trim().is_empty() {
            return Err(SyncError::InvalidIdentity(
                "device id and name must not be empty",
            ));
        }
        let public_key = derive_public_key(&secret);
        Ok(Self {
            device_id: device_id.to_owned(),
            name: name.trim().to_owned(),
            private_key: Zeroizing::new(secret),
            public_key,
        })
    }

    pub fn device_id(&self) -> &str {
        &self.device_id
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    pub fn public_key(&self) -> [u8; 32] {
        self.public_key
    }

    pub fn public_key_base64(&self) -> String {
        BASE64.encode(self.public_key)
    }

    /// Persists a new display name without changing the device key or id.
    pub fn rename(&mut self, root: &Path, requested_name: &str) -> Result<()> {
        let name = sanitize_name(requested_name);
        fs::create_dir_all(root)?;
        let meta = IdentityMetadata {
            version: IDENTITY_VERSION,
            device_id: self.device_id.clone(),
            name: name.clone(),
            public_key: BASE64.encode(self.public_key),
        };
        let meta_bytes = serde_json::to_vec_pretty(&meta)?;
        atomic_write(&root.join(META_FILE), &meta_bytes)?;
        self.name = name;
        Ok(())
    }

    pub(crate) fn private_key(&self) -> &[u8; 32] {
        &self.private_key
    }
}

impl std::fmt::Debug for DeviceIdentity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DeviceIdentity")
            .field("device_id", &self.device_id)
            .field("name", &self.name)
            .field("public_key", &self.public_key_base64())
            .field("private_key", &"[REDACTED]")
            .finish()
    }
}

fn create_new(root: &Path, requested_name: &str) -> Result<DeviceIdentity> {
    let mut secret = Zeroizing::new([0_u8; 32]);
    rand::rng().fill(secret.as_mut());
    let public_key = derive_public_key(&secret);
    let name = sanitize_name(requested_name);
    let device_id = Uuid::new_v4().to_string();

    let meta = IdentityMetadata {
        version: IDENTITY_VERSION,
        device_id: device_id.clone(),
        name: name.clone(),
        public_key: BASE64.encode(public_key),
    };
    let meta_bytes = serde_json::to_vec_pretty(&meta)?;
    let protected = protect_secret(&secret[..])?;

    atomic_write(&root.join(META_FILE), &meta_bytes)?;
    atomic_write(&root.join(SECRET_FILE), &protected)?;

    Ok(DeviceIdentity {
        device_id,
        name,
        private_key: secret,
        public_key,
    })
}

fn load_existing(meta_path: &Path, secret_path: &Path) -> Result<DeviceIdentity> {
    let meta: IdentityMetadata = serde_json::from_slice(&fs::read(meta_path)?)?;
    if meta.version != IDENTITY_VERSION || Uuid::parse_str(&meta.device_id).is_err() {
        return Err(SyncError::InvalidIdentity("unsupported identity metadata"));
    }
    let expected_public = BASE64
        .decode(meta.public_key.as_bytes())
        .map_err(|_| SyncError::InvalidIdentity("invalid public key encoding"))?;
    if expected_public.len() != 32 {
        return Err(SyncError::InvalidIdentity("invalid public key length"));
    }

    let protected = fs::read(secret_path)?;
    let unprotected = unprotect_secret(&protected)?;
    if unprotected.len() != 32 {
        return Err(SyncError::InvalidIdentity("invalid private key length"));
    }
    let mut private_key = Zeroizing::new([0_u8; 32]);
    private_key.copy_from_slice(&unprotected);
    let public_key = derive_public_key(&private_key);
    if !bool::from(subtle::ConstantTimeEq::ct_eq(
        public_key.as_slice(),
        expected_public.as_slice(),
    )) {
        return Err(SyncError::InvalidIdentity(
            "protected private key does not match public metadata",
        ));
    }

    Ok(DeviceIdentity {
        device_id: meta.device_id,
        name: meta.name,
        private_key,
        public_key,
    })
}

fn sanitize_name(input: &str) -> String {
    let trimmed = input.trim();
    let chosen = if trimmed.is_empty() {
        "未命名设备"
    } else {
        trimmed
    };
    chosen.chars().take(64).collect()
}

fn derive_public_key(secret: &[u8; 32]) -> [u8; 32] {
    MontgomeryPoint::mul_base_clamped(*secret).to_bytes()
}

const DPAPI_ENTROPY: &[u8] = b"AnyTips device identity v1";

#[cfg(windows)]
fn protect_secret(plaintext: &[u8]) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData},
    };

    let input = blob_from_slice(plaintext);
    let entropy = blob_from_slice(DPAPI_ENTROPY);
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };

    // SAFETY: All pointers refer to live buffers for the duration of the call.
    // The output buffer is owned by LocalAlloc and freed with LocalFree below.
    let succeeded = unsafe {
        CryptProtectData(
            &input,
            null(),
            &entropy,
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if succeeded == 0 {
        return Err(SyncError::DataProtection("CryptProtectData"));
    }

    // SAFETY: DPAPI returned a non-null allocation of `cbData` bytes.
    let protected =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    // SAFETY: Output allocation came from the DPAPI allocator used with LocalFree.
    unsafe {
        LocalFree(output.pbData as _);
    }
    Ok(protected)
}

#[cfg(windows)]
fn unprotect_secret(protected: &[u8]) -> Result<Vec<u8>> {
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::{
        Foundation::LocalFree,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptUnprotectData,
        },
    };

    let input = blob_from_slice(protected);
    let entropy = blob_from_slice(DPAPI_ENTROPY);
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: null_mut(),
    };
    let mut description = null_mut();

    // SAFETY: All pointers refer to live buffers for the duration of the call.
    // DPAPI allocates both output and optional description; both are released.
    let succeeded = unsafe {
        CryptUnprotectData(
            &input,
            &mut description,
            &entropy,
            null(),
            null(),
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut output,
        )
    };
    if succeeded == 0 {
        return Err(SyncError::DataProtection("CryptUnprotectData"));
    }

    // SAFETY: DPAPI returned a non-null allocation of `cbData` bytes.
    let plaintext =
        unsafe { std::slice::from_raw_parts(output.pbData, output.cbData as usize) }.to_vec();
    // SAFETY: Both allocations came from the DPAPI allocator used with LocalFree.
    unsafe {
        LocalFree(output.pbData as _);
        if !description.is_null() {
            LocalFree(description as _);
        }
    }
    Ok(plaintext)
}

#[cfg(windows)]
fn blob_from_slice(bytes: &[u8]) -> windows_sys::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB {
    windows_sys::Win32::Security::Cryptography::CRYPT_INTEGER_BLOB {
        cbData: bytes.len() as u32,
        pbData: bytes.as_ptr() as *mut u8,
    }
}

#[cfg(not(windows))]
fn protect_secret(plaintext: &[u8]) -> Result<Vec<u8>> {
    Ok(plaintext.to_vec())
}

#[cfg(not(windows))]
fn unprotect_secret(protected: &[u8]) -> Result<Vec<u8>> {
    Ok(protected.to_vec())
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    #[test]
    fn load_or_create_persists_the_same_identity() {
        let directory = tempdir().unwrap();
        let first = DeviceIdentity::load_or_create(directory.path(), "测试主机").unwrap();
        let second = DeviceIdentity::load_or_create(directory.path(), "ignored").unwrap();

        assert_eq!(first.device_id(), second.device_id());
        assert_eq!(first.name(), "测试主机");
        assert_eq!(first.public_key(), second.public_key());
        assert_eq!(first.private_key(), second.private_key());
    }

    #[test]
    fn secret_file_does_not_contain_raw_private_key_on_windows() {
        let directory = tempdir().unwrap();
        let identity = DeviceIdentity::load_or_create(directory.path(), "host").unwrap();
        let stored = fs::read(directory.path().join(SECRET_FILE)).unwrap();
        assert_ne!(stored.as_slice(), identity.private_key().as_slice());
        #[cfg(windows)]
        assert!(stored.len() > identity.private_key().len());
    }

    #[test]
    fn partial_identity_files_are_rejected() {
        let directory = tempdir().unwrap();
        fs::write(directory.path().join(META_FILE), b"{}").unwrap();
        assert!(DeviceIdentity::load_or_create(directory.path(), "host").is_err());
    }

    #[test]
    fn debug_output_redacts_private_key() {
        let identity = DeviceIdentity::from_secret_bytes("device-a", "A", [7_u8; 32]).unwrap();
        let debug = format!("{identity:?}");
        assert!(debug.contains("REDACTED"));
        assert!(!debug.contains(&format!("{:?}", [7_u8; 32])));
    }

    #[test]
    fn rename_preserves_keys_and_survives_reload() {
        let directory = tempdir().unwrap();
        let mut identity = DeviceIdentity::load_or_create(directory.path(), "old name").unwrap();
        let old_id = identity.device_id().to_string();
        let old_key = identity.public_key();
        identity.rename(directory.path(), "  新设备名  ").unwrap();

        let reloaded = DeviceIdentity::load_or_create(directory.path(), "ignored").unwrap();
        assert_eq!(reloaded.device_id(), old_id);
        assert_eq!(reloaded.public_key(), old_key);
        assert_eq!(reloaded.name(), "新设备名");
    }
}
