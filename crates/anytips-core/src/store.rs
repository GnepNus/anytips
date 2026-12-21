use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use base64::Engine;
use base64::engine::general_purpose::STANDARD as B64;
use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::crypto::{
    KEY_LEN, KdfParams, NONCE_LEN, SALT_LEN, derive_db_key, derive_kek, open, random_bytes, seal,
};
use crate::error::{CoreError, CoreResult};

pub(crate) const META_FILE: &str = "vault.meta.json";
pub(crate) const DB_FILE: &str = "vault.db";
pub(crate) const DEVICE_FILE: &str = "device.json";
pub(crate) const SNAPSHOT_BLOB: &str = "automerge.snapshot";
const SNAPSHOT_MAGIC: &[u8; 5] = b"ATSP1";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct VaultMetadata {
    pub version: u32,
    pub vault_id: String,
    pub epoch: u64,
    pub kdf: KdfParams,
    pub kdf_salt: String,
    pub key_nonce: String,
    pub wrapped_key: String,
    pub created_at: u64,
    pub updated_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct DeviceIdentity {
    pub device_id: String,
    pub device_name: String,
}

pub(crate) fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or(0)
}

fn decode_array<const N: usize>(encoded: &str, field: &str) -> CoreResult<[u8; N]> {
    let decoded = B64.decode(encoded).map_err(|_| CoreError::InvalidData)?;
    decoded
        .try_into()
        .map_err(|_| CoreError::InvalidInput(format!("{field} 长度无效")))
}

pub(crate) fn load_or_create_device(root: &Path) -> CoreResult<DeviceIdentity> {
    let path = root.join(DEVICE_FILE);
    if path.exists() {
        let bytes = fs::read(&path)?;
        return Ok(serde_json::from_slice(&bytes)?);
    }
    let identity = DeviceIdentity {
        device_id: format!("dev-{}", Uuid::new_v4().simple()),
        device_name: default_device_name(),
    };
    atomic_write_json(&path, &identity)?;
    Ok(identity)
}

pub(crate) fn save_device(root: &Path, identity: &DeviceIdentity) -> CoreResult<()> {
    atomic_write_json(&root.join(DEVICE_FILE), identity)
}

fn default_device_name() -> String {
    std::env::var("COMPUTERNAME")
        .or_else(|_| std::env::var("HOSTNAME"))
        .ok()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| "我的电脑".to_string())
}

pub(crate) fn load_metadata(root: &Path) -> CoreResult<Option<VaultMetadata>> {
    let path = root.join(META_FILE);
    if !path.exists() {
        return Ok(None);
    }
    let bytes = fs::read(&path)?;
    Ok(Some(serde_json::from_slice(&bytes)?))
}

pub(crate) fn create_metadata(
    password: &str,
    vault_key: &[u8; KEY_LEN],
    vault_id: &str,
    epoch: u64,
    created_at: u64,
    kdf: KdfParams,
) -> CoreResult<VaultMetadata> {
    let salt = random_bytes::<SALT_LEN>()?;
    let kek = derive_kek(password, &salt, &kdf)?;
    let aad = key_aad(vault_id, epoch);
    let sealed = seal(&kek, vault_key, aad.as_bytes())?;
    Ok(VaultMetadata {
        version: 1,
        vault_id: vault_id.to_string(),
        epoch,
        kdf,
        kdf_salt: B64.encode(salt),
        key_nonce: B64.encode(sealed.nonce),
        wrapped_key: B64.encode(sealed.ciphertext),
        created_at,
        updated_at: created_at,
    })
}

pub(crate) fn save_metadata(root: &Path, metadata: &VaultMetadata) -> CoreResult<()> {
    atomic_write_json(&root.join(META_FILE), metadata)
}

pub(crate) fn unwrap_vault_key(
    metadata: &VaultMetadata,
    password: &str,
) -> CoreResult<Zeroizing<[u8; KEY_LEN]>> {
    let salt = decode_array::<SALT_LEN>(&metadata.kdf_salt, "KDF salt")?;
    let nonce = decode_array::<NONCE_LEN>(&metadata.key_nonce, "密钥 nonce")?;
    let ciphertext = B64
        .decode(&metadata.wrapped_key)
        .map_err(|_| CoreError::InvalidData)?;
    let kek = derive_kek(password, &salt, &metadata.kdf)?;
    let aad = key_aad(&metadata.vault_id, metadata.epoch);
    let plaintext =
        open(&kek, &nonce, &ciphertext, aad.as_bytes()).map_err(|_| CoreError::InvalidPassword)?;
    let key: [u8; KEY_LEN] = plaintext.try_into().map_err(|_| CoreError::InvalidData)?;
    Ok(Zeroizing::new(key))
}

fn key_aad(vault_id: &str, epoch: u64) -> String {
    format!("anytips:vault-key:{vault_id}:{epoch}")
}

pub(crate) fn open_database(path: &Path, vault_key: &[u8; KEY_LEN]) -> CoreResult<Connection> {
    let db_key = derive_db_key(vault_key)?;
    let conn = Connection::open(path)?;
    apply_cipher_key(&conn, &db_key)?;
    // Force SQLCipher to validate the key before running any other DDL.
    let _: i64 = conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))?;
    conn.execute_batch(
        "PRAGMA secure_delete = ON;
         PRAGMA journal_mode = DELETE;
         CREATE TABLE IF NOT EXISTS vault_blobs (
             name TEXT PRIMARY KEY NOT NULL,
             data BLOB NOT NULL,
             updated_at INTEGER NOT NULL
         );",
    )?;
    Ok(conn)
}

fn apply_cipher_key(conn: &Connection, db_key: &[u8; KEY_LEN]) -> CoreResult<()> {
    let key_hex = hex::encode(db_key);
    conn.execute_batch(&format!("PRAGMA key = \"x'{key_hex}'\";"))?;
    Ok(())
}

pub(crate) fn rekey_database(conn: &Connection, new_vault_key: &[u8; KEY_LEN]) -> CoreResult<()> {
    let new_db_key = derive_db_key(new_vault_key)?;
    let new_hex = hex::encode(new_db_key.as_ref());
    conn.execute_batch(&format!("PRAGMA rekey = \"x'{new_hex}'\";"))?;
    Ok(())
}

pub(crate) fn read_snapshot(conn: &Connection) -> CoreResult<Option<Vec<u8>>> {
    let data = conn
        .query_row(
            "SELECT data FROM vault_blobs WHERE name = ?1",
            params![SNAPSHOT_BLOB],
            |row| row.get::<_, Vec<u8>>(0),
        )
        .optional()?;
    Ok(data)
}

pub(crate) fn persist_snapshot(conn: &mut Connection, snapshot: &[u8]) -> CoreResult<()> {
    let tx = conn.transaction()?;
    tx.execute(
        "INSERT INTO vault_blobs(name, data, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(name) DO UPDATE SET data = excluded.data, updated_at = excluded.updated_at",
        params![SNAPSHOT_BLOB, snapshot, now_millis() as i64],
    )?;
    tx.commit()?;
    Ok(())
}

pub(crate) fn seal_snapshot(
    snapshot: &[u8],
    vault_key: &[u8; KEY_LEN],
    vault_id: &str,
    epoch: u64,
) -> CoreResult<Vec<u8>> {
    let snapshot_key = crate::crypto::derive_snapshot_key(vault_key)?;
    let aad = format!("anytips:snapshot:{vault_id}:{epoch}");
    let sealed = seal(&snapshot_key, snapshot, aad.as_bytes())?;
    let mut output = Vec::with_capacity(SNAPSHOT_MAGIC.len() + NONCE_LEN + sealed.ciphertext.len());
    output.extend_from_slice(SNAPSHOT_MAGIC);
    output.extend_from_slice(&sealed.nonce);
    output.extend_from_slice(&sealed.ciphertext);
    Ok(output)
}

pub(crate) fn open_snapshot(
    envelope: &[u8],
    vault_key: &[u8; KEY_LEN],
    vault_id: &str,
    epoch: u64,
) -> CoreResult<Vec<u8>> {
    if envelope.len() <= SNAPSHOT_MAGIC.len() + NONCE_LEN
        || &envelope[..SNAPSHOT_MAGIC.len()] != SNAPSHOT_MAGIC
    {
        return Err(CoreError::Sync("不支持的同步数据格式".to_string()));
    }
    let nonce_offset = SNAPSHOT_MAGIC.len();
    let nonce: [u8; NONCE_LEN] = envelope[nonce_offset..nonce_offset + NONCE_LEN]
        .try_into()
        .map_err(|_| CoreError::InvalidData)?;
    let ciphertext = &envelope[nonce_offset + NONCE_LEN..];
    let snapshot_key = crate::crypto::derive_snapshot_key(vault_key)?;
    let aad = format!("anytips:snapshot:{vault_id}:{epoch}");
    open(&snapshot_key, &nonce, ciphertext, aad.as_bytes()).map_err(|_| CoreError::VaultMismatch)
}

fn atomic_write_json<T: Serialize>(path: &Path, value: &T) -> CoreResult<()> {
    let bytes = serde_json::to_vec_pretty(value)?;
    atomic_write(path, &bytes)
}

fn atomic_write(path: &Path, bytes: &[u8]) -> CoreResult<()> {
    let parent = path
        .parent()
        .ok_or_else(|| CoreError::InvalidInput("目标路径没有父目录".into()))?;
    fs::create_dir_all(parent)?;
    let tmp = parent.join(format!(
        ".{}.tmp-{}",
        path.file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("file"),
        Uuid::new_v4().simple()
    ));
    {
        let mut file = fs::File::create(&tmp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
    }
    if path.exists() {
        let backup = parent.join(format!(
            ".{}.bak-{}",
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("file"),
            Uuid::new_v4().simple()
        ));
        fs::rename(path, &backup)?;
        match fs::rename(&tmp, path) {
            Ok(()) => {
                let _ = fs::remove_file(backup);
            }
            Err(err) => {
                let _ = fs::rename(&backup, path);
                let _ = fs::remove_file(&tmp);
                return Err(err.into());
            }
        }
    } else {
        fs::rename(&tmp, path)?;
    }
    Ok(())
}

pub(crate) fn db_path(root: &Path) -> PathBuf {
    root.join(DB_FILE)
}

pub(crate) fn install_vault_files(
    root: &Path,
    metadata: &VaultMetadata,
    db_bytes: &[u8],
) -> CoreResult<()> {
    fs::create_dir_all(root)?;
    let db_target = root.join(DB_FILE);
    atomic_write(&db_target, db_bytes)?;
    if let Err(error) = atomic_write_json(&root.join(META_FILE), metadata) {
        let _ = fs::remove_file(&db_target);
        return Err(error);
    }
    Ok(())
}
