use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::PathBuf;

use automerge::transaction::Transactable;
use automerge::{Author, AutoCommit, LoadOptions, ROOT, ReadDoc, ScalarValue, Value};
use rusqlite::Connection;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;
use zeroize::Zeroizing;

use crate::crypto::{KEY_LEN, KdfParams, random_bytes};
use crate::error::{CoreError, CoreResult};
use crate::model::{
    ConflictInfo, ConflictValue, FieldInput, FieldView, ItemDetail, ItemInput, ItemSummary,
    ItemType, SearchHit, StoredField, StoredItem, VaultStatus,
};
use crate::search::search_entries;
use crate::store::{
    self, DeviceIdentity, VaultMetadata, create_metadata, db_path, install_vault_files,
    load_metadata, load_or_create_device, open_database, open_snapshot, persist_snapshot,
    read_snapshot, rekey_database, save_device, save_metadata, seal_snapshot, unwrap_vault_key,
};

const ITEM_PREFIX: &str = "item:";
const SCHEMA_KEY: &str = "_schema";
const VAULT_KEY: &str = "_vault_id";
const SCHEMA_VERSION: i64 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VaultBundle {
    pub meta_json: String,
    pub db: Vec<u8>,
}

pub struct VaultService {
    root: PathBuf,
    metadata: Option<VaultMetadata>,
    device: DeviceIdentity,
    conn: Option<Connection>,
    vault_key: Option<Zeroizing<[u8; KEY_LEN]>>,
    doc: Option<AutoCommit>,
    entries: Vec<(StoredItem, usize)>,
    candidates: HashMap<String, Vec<StoredItem>>,
}

impl VaultService {
    pub fn new(root: PathBuf) -> CoreResult<Self> {
        fs::create_dir_all(&root)?;
        let device = load_or_create_device(&root)?;
        let metadata = load_metadata(&root)?;
        Ok(Self {
            root,
            metadata,
            device,
            conn: None,
            vault_key: None,
            doc: None,
            entries: Vec::new(),
            candidates: HashMap::new(),
        })
    }

    pub fn initialize(
        &mut self,
        master_password: &str,
        device_name: &str,
    ) -> CoreResult<VaultStatus> {
        if self.metadata.is_some() || self.root.join(store::META_FILE).exists() {
            return Err(CoreError::AlreadyInitialized);
        }
        validate_password(master_password)?;
        if !device_name.trim().is_empty() {
            self.device.device_name = device_name.trim().to_string();
            save_device(&self.root, &self.device)?;
        }

        let vault_key = Zeroizing::new(random_bytes::<KEY_LEN>()?);
        let vault_id = format!("vault-{}", Uuid::new_v4().simple());
        let now = store::now_millis();
        let metadata = create_metadata(
            master_password,
            &vault_key,
            &vault_id,
            1,
            now,
            KdfParams::default(),
        )?;

        let mut conn = open_database(&db_path(&self.root), &vault_key)?;
        let mut doc = self.new_document(&vault_id)?;
        let snapshot = doc.save();
        persist_snapshot(&mut conn, &snapshot)?;
        save_metadata(&self.root, &metadata)?;

        self.metadata = Some(metadata);
        self.conn = Some(conn);
        self.vault_key = Some(vault_key);
        self.doc = Some(doc);
        self.refresh_cache()?;
        Ok(self.status())
    }

    pub fn unlock(&mut self, master_password: &str) -> CoreResult<VaultStatus> {
        if self.metadata.is_none() {
            return Err(CoreError::NotInitialized);
        }
        if self.conn.is_some() {
            return Ok(self.status());
        }
        let metadata = self.metadata.clone().ok_or(CoreError::NotInitialized)?;
        let vault_key = unwrap_vault_key(&metadata, master_password)?;
        if !db_path(&self.root).exists() {
            return Err(CoreError::InvalidData);
        }
        let conn = open_database(&db_path(&self.root), &vault_key)?;
        let snapshot = read_snapshot(&conn)?.ok_or(CoreError::InvalidData)?;
        let doc =
            AutoCommit::load_with_options(&snapshot, LoadOptions::new().author(self.author_id()))?;
        verify_document_identity(&doc, &metadata.vault_id)?;

        self.conn = Some(conn);
        self.vault_key = Some(vault_key);
        self.doc = Some(doc);
        self.refresh_cache()?;
        Ok(self.status())
    }

    pub fn lock(&mut self) -> CoreResult<VaultStatus> {
        self.doc = None;
        self.entries.clear();
        self.candidates.clear();
        self.conn = None;
        self.vault_key = None;
        Ok(self.status())
    }

    pub fn status(&self) -> VaultStatus {
        VaultStatus {
            initialized: self.metadata.is_some(),
            unlocked: self.doc.is_some(),
            vault_id: self.metadata.as_ref().map(|meta| meta.vault_id.clone()),
            device_id: self.device.device_id.clone(),
            device_name: self.device.device_name.clone(),
            epoch: self.metadata.as_ref().map(|meta| meta.epoch).unwrap_or(0),
            item_count: self.entries.len(),
        }
    }

    pub fn set_device_name(&mut self, name: &str) -> CoreResult<VaultStatus> {
        let trimmed = name.trim();
        if trimmed.is_empty() {
            return Err(CoreError::InvalidInput("设备名称不能为空".into()));
        }
        self.device.device_name = trimmed.to_string();
        save_device(&self.root, &self.device)?;
        Ok(self.status())
    }

    pub fn device_id(&self) -> &str {
        &self.device.device_id
    }

    pub fn device_name(&self) -> &str {
        &self.device.device_name
    }

    pub fn vault_id(&self) -> Option<&str> {
        self.metadata.as_ref().map(|meta| meta.vault_id.as_str())
    }

    pub fn epoch(&self) -> u64 {
        self.metadata.as_ref().map(|meta| meta.epoch).unwrap_or(0)
    }

    pub fn list_items(&self) -> CoreResult<Vec<ItemSummary>> {
        self.ensure_unlocked()?;
        let mut items: Vec<ItemSummary> = self
            .entries
            .iter()
            .map(|(item, conflicts)| item.to_summary(*conflicts))
            .collect();
        items.sort_by(|a, b| {
            b.pinned
                .cmp(&a.pinned)
                .then_with(|| b.updated_at.cmp(&a.updated_at))
                .then_with(|| a.id.cmp(&b.id))
        });
        Ok(items)
    }

    pub fn search(&self, query: &str, type_filter: Option<ItemType>) -> CoreResult<Vec<SearchHit>> {
        self.ensure_unlocked()?;
        Ok(search_entries(&self.entries, query, type_filter))
    }

    pub fn get_item(&self, id: &str) -> CoreResult<ItemDetail> {
        self.ensure_unlocked()?;
        let (item, conflicts) = self
            .entries
            .iter()
            .find(|(item, _)| item.id == id)
            .ok_or(CoreError::ItemNotFound)?;
        Ok(item.to_detail(*conflicts))
    }

    pub fn create_item(&mut self, input: ItemInput) -> CoreResult<ItemDetail> {
        self.ensure_unlocked()?;
        let now = store::now_millis();
        let id = Uuid::new_v4().to_string();
        let fields = build_fields(&input.fields, &[], &id);
        let body = input.body.trim_end().to_string();
        let item = StoredItem {
            id: id.clone(),
            item_type: input.item_type,
            title: resolved_title(&input.title, &body),
            body,
            tags: normalize_tags(input.tags),
            pinned: input.pinned,
            fields,
            version: 1,
            created_at: now,
            updated_at: now,
            updated_by: self.device.device_id.clone(),
            deleted: false,
        };
        self.put_item(&item)?;
        self.persist_and_refresh()?;
        self.get_item(&id)
    }

    pub fn update_item(&mut self, id: &str, input: ItemInput) -> CoreResult<ItemDetail> {
        self.ensure_unlocked()?;
        let (existing, conflicts) = self
            .entries
            .iter()
            .find(|(item, _)| item.id == id)
            .cloned()
            .ok_or(CoreError::ItemNotFound)?;
        let fields = build_fields(&input.fields, &existing.fields, id);
        let body = input.body.trim_end().to_string();
        let item = StoredItem {
            id: id.to_string(),
            item_type: input.item_type,
            title: resolved_title(&input.title, &body),
            body,
            tags: normalize_tags(input.tags),
            pinned: input.pinned,
            fields,
            version: existing.version.saturating_add(conflicts as u64 + 1),
            created_at: existing.created_at,
            updated_at: store::now_millis().max(existing.updated_at.saturating_add(1)),
            updated_by: self.device.device_id.clone(),
            deleted: false,
        };
        self.put_item(&item)?;
        self.persist_and_refresh()?;
        self.get_item(id)
    }

    pub fn delete_item(&mut self, id: &str) -> CoreResult<()> {
        self.ensure_unlocked()?;
        let (existing, conflicts) = self
            .entries
            .iter()
            .find(|(item, _)| item.id == id)
            .cloned()
            .ok_or(CoreError::ItemNotFound)?;
        let mut tombstone = existing;
        tombstone.deleted = true;
        tombstone.version = tombstone.version.saturating_add(conflicts as u64 + 1);
        tombstone.updated_at = store::now_millis().max(tombstone.updated_at.saturating_add(1));
        tombstone.updated_by = self.device.device_id.clone();
        self.put_item(&tombstone)?;
        self.persist_and_refresh()?;
        Ok(())
    }

    pub fn reveal_secret(&self, item_id: &str, field_id: &str) -> CoreResult<String> {
        self.ensure_unlocked()?;
        let (item, conflicts) = self
            .entries
            .iter()
            .find(|(item, _)| item.id == item_id)
            .ok_or(CoreError::ItemNotFound)?;
        if *conflicts > 0 {
            return Err(CoreError::InvalidInput(
                "该记录存在冲突，请先选择版本".to_string(),
            ));
        }
        let field = item
            .fields
            .iter()
            .find(|field| field.id == field_id)
            .ok_or_else(|| CoreError::InvalidInput("找不到该字段".to_string()))?;
        if !field.secret {
            return Err(CoreError::InvalidInput("该字段不是凭据".to_string()));
        }
        Ok(field.value.clone())
    }

    pub fn conflicts(&self) -> CoreResult<Vec<ConflictInfo>> {
        self.ensure_unlocked()?;
        let mut result = Vec::new();
        let mut ids: Vec<&String> = self.candidates.keys().collect();
        ids.sort();
        for id in ids {
            let candidates = &self.candidates[id];
            if candidates.len() < 2 || candidates.iter().all(|item| item.deleted) {
                continue;
            }
            let primary = pick_primary(candidates);
            push_scalar_conflict(
                &mut result,
                candidates,
                id,
                "title",
                "标题",
                false,
                |item| item.title.clone(),
            );
            push_scalar_conflict(
                &mut result,
                candidates,
                id,
                "body",
                "正文",
                false,
                |item| item.body.clone(),
            );
            push_scalar_conflict(
                &mut result,
                candidates,
                id,
                "tags",
                "标签",
                false,
                |item| item.tags.join(", "),
            );
            if candidates.iter().any(|item| item.deleted) {
                result.push(ConflictInfo {
                    item_id: id.clone(),
                    field_id: "deleted".into(),
                    field_label: "删除状态".into(),
                    secret: false,
                    values: candidates
                        .iter()
                        .map(|item| ConflictValue {
                            value: if item.deleted {
                                "已删除"
                            } else {
                                "保留记录"
                            }
                            .into(),
                            device_id: item.updated_by.clone(),
                            updated_at: item.updated_at,
                        })
                        .collect(),
                });
            }
            for field in &primary.fields {
                let mut values = Vec::new();
                for candidate in candidates {
                    if candidate.deleted {
                        continue;
                    }
                    if let Some(other) = candidate
                        .fields
                        .iter()
                        .find(|other| other.id == field.id || other.label == field.label)
                    {
                        values.push(ConflictValue {
                            value: if field.secret {
                                "（已隐藏）".into()
                            } else {
                                other.value.clone()
                            },
                            device_id: candidate.updated_by.clone(),
                            updated_at: candidate.updated_at,
                        });
                    }
                }
                if distinct_conflict_values(&values) {
                    result.push(ConflictInfo {
                        item_id: id.clone(),
                        field_id: field.id.clone(),
                        field_label: field.label.clone(),
                        secret: field.secret,
                        values,
                    });
                }
            }
        }
        Ok(result)
    }

    pub fn resolve_conflict(
        &mut self,
        item_id: &str,
        chosen_index: usize,
    ) -> CoreResult<ItemDetail> {
        self.ensure_unlocked()?;
        let candidates = self
            .candidates
            .get(item_id)
            .ok_or(CoreError::ItemNotFound)?;
        let mut visible: Vec<StoredItem> = candidates
            .iter()
            .filter(|item| !item.deleted)
            .cloned()
            .collect();
        if chosen_index >= visible.len() {
            return Err(CoreError::InvalidInput("冲突版本索引无效".into()));
        }
        visible.sort_by(compare_candidates);
        let mut chosen = visible.swap_remove(chosen_index);
        chosen.version = candidates
            .iter()
            .map(|item| item.version)
            .max()
            .unwrap_or(chosen.version)
            .saturating_add(1);
        chosen.updated_at = store::now_millis().max(chosen.updated_at.saturating_add(1));
        chosen.updated_by = self.device.device_id.clone();
        chosen.deleted = false;
        self.put_item(&chosen)?;
        self.persist_and_refresh()?;
        self.get_item(item_id)
    }

    pub fn change_password(&mut self, current: &str, new: &str) -> CoreResult<VaultStatus> {
        validate_password(new)?;
        self.rotate_key(current, new)
    }

    pub fn compact_and_rotate(&mut self, current: &str) -> CoreResult<VaultStatus> {
        self.rotate_key(current, current)
    }

    pub fn export_snapshot(&mut self) -> CoreResult<Vec<u8>> {
        self.ensure_unlocked()?;
        let metadata = self.metadata.clone().ok_or(CoreError::NotInitialized)?;
        let key = self.vault_key.as_ref().ok_or(CoreError::Locked)?;
        let doc = self.doc.as_mut().ok_or(CoreError::Locked)?;
        let snapshot = doc.save();
        seal_snapshot(&snapshot, key, &metadata.vault_id, metadata.epoch)
    }

    /// Export the encrypted database plus its password-protected metadata for
    /// an authenticated peer joining an empty device. No plaintext key or
    /// master password is included; the joining device still has to unlock
    /// with the shared master password.
    pub fn export_vault_bundle(&mut self) -> CoreResult<VaultBundle> {
        self.ensure_unlocked()?;
        let metadata = self.metadata.clone().ok_or(CoreError::NotInitialized)?;
        // Close any buffered SQLite transaction before reading the database
        // file. journal_mode=DELETE ensures committed pages are in the main
        // file, but executing a trivial query also catches deferred I/O.
        if let Some(conn) = self.conn.as_ref() {
            let _: i64 =
                conn.query_row("SELECT count(*) FROM sqlite_master", [], |row| row.get(0))?;
        }
        let db = fs::read(db_path(&self.root))?;
        validate_encrypted_database(&db)?;
        let meta_json = serde_json::to_string(&metadata)?;
        Ok(VaultBundle { meta_json, db })
    }

    /// Install an encrypted vault received from a paired device onto an empty
    /// local device. The vault is installed locked; the caller must then ask
    /// the user for the shared master password.
    pub fn join_vault_bundle(
        &mut self,
        meta_json: &str,
        db_bytes: &[u8],
    ) -> CoreResult<VaultStatus> {
        if self.metadata.is_some() || self.root.join(store::META_FILE).exists() {
            return Err(CoreError::AlreadyInitialized);
        }
        let metadata: VaultMetadata = serde_json::from_str(meta_json)
            .map_err(|_| CoreError::InvalidInput("保险库元数据格式无效".into()))?;
        validate_imported_metadata(&metadata)?;
        validate_encrypted_database(db_bytes)?;

        self.lock()?;
        install_vault_files(&self.root, &metadata, db_bytes)?;
        self.metadata = Some(metadata);
        self.entries.clear();
        self.candidates.clear();
        Ok(self.status())
    }

    /// Export every visible record (primary version only) so an unlocked device
    /// that joins another vault can hand its own records to the host first.
    /// Tombstones are excluded: a record deleted here never deletes anything on
    /// the host, it is simply not merged.
    pub fn export_items_for_merge(&self) -> CoreResult<Vec<StoredItem>> {
        self.ensure_unlocked()?;
        Ok(self
            .entries
            .iter()
            .map(|(item, _)| item.clone())
            .collect())
    }

    /// Merge records pushed by a device that is joining this vault. Existing
    /// record ids are never overwritten, so the host keeps its own copy when
    /// both devices happen to share an id.
    pub fn merge_external_items(&mut self, items: Vec<StoredItem>) -> CoreResult<usize> {
        self.ensure_unlocked()?;
        let mut inserted = 0usize;
        for item in items {
            if item.deleted {
                continue;
            }
            if Uuid::parse_str(&item.id).is_err() {
                continue;
            }
            let key = format!("{ITEM_PREFIX}{}", item.id);
            let exists = {
                let doc = self.doc.as_ref().ok_or(CoreError::Locked)?;
                doc.get(ROOT, key.as_str())?.is_some()
            };
            if exists {
                continue;
            }
            self.put_item(&item)?;
            inserted += 1;
        }
        if inserted > 0 {
            self.persist_and_refresh()?;
        }
        Ok(inserted)
    }

    /// Install the vault of another device over this unlocked, already
    /// initialized vault. Used when this device joins a host whose vault
    /// already contains this device's records. The replacement stays locked so
    /// the user has to unlock it with the host's master password.
    pub fn replace_with_joined_vault(
        &mut self,
        meta_json: &str,
        db_bytes: &[u8],
    ) -> CoreResult<VaultStatus> {
        self.ensure_unlocked()?;
        let current = self.metadata.clone().ok_or(CoreError::NotInitialized)?;
        let metadata: VaultMetadata = serde_json::from_str(meta_json)
            .map_err(|_| CoreError::InvalidInput("保险库元数据格式无效".into()))?;
        validate_imported_metadata(&metadata)?;
        validate_encrypted_database(db_bytes)?;
        if metadata.vault_id == current.vault_id {
            return Err(CoreError::InvalidInput(
                "两台电脑已经在同一个保险库中".into(),
            ));
        }

        self.lock()?;
        install_vault_files(&self.root, &metadata, db_bytes)?;
        self.metadata = Some(metadata);
        self.entries.clear();
        self.candidates.clear();
        Ok(self.status())
    }

    /// Replace this device's unlocked vault with a newer key generation pushed
    /// by an authenticated paired device. The replacement stays locked so the
    /// user must enter the new master password before accessing it.
    pub fn replace_vault_bundle(
        &mut self,
        meta_json: &str,
        db_bytes: &[u8],
    ) -> CoreResult<VaultStatus> {
        self.ensure_unlocked()?;
        let current = self.metadata.clone().ok_or(CoreError::NotInitialized)?;
        let metadata: VaultMetadata = serde_json::from_str(meta_json)
            .map_err(|_| CoreError::InvalidInput("保险库元数据格式无效".into()))?;
        validate_imported_metadata(&metadata)?;
        validate_encrypted_database(db_bytes)?;
        if metadata.vault_id != current.vault_id || metadata.epoch <= current.epoch {
            return Err(CoreError::VaultMismatch);
        }

        self.lock()?;
        install_vault_files(&self.root, &metadata, db_bytes)?;
        self.metadata = Some(metadata);
        self.entries.clear();
        self.candidates.clear();
        Ok(self.status())
    }

    /// Verify the current master password, close all database handles, and
    /// remove the local vault while keeping this device's identity file.
    pub fn reset_local_vault(&mut self, current_password: &str) -> CoreResult<VaultStatus> {
        let metadata = self.metadata.clone().ok_or(CoreError::NotInitialized)?;
        unwrap_vault_key(&metadata, current_password)?;

        self.lock()?;
        for suffix in ["", "-journal", "-wal", "-shm"] {
            let path = if suffix.is_empty() {
                db_path(&self.root)
            } else {
                self.root.join(format!("{}{suffix}", store::DB_FILE))
            };
            if path.exists() {
                fs::remove_file(path)?;
            }
        }
        let metadata_path = self.root.join(store::META_FILE);
        if metadata_path.exists() {
            fs::remove_file(metadata_path)?;
        }

        self.metadata = None;
        self.conn = None;
        self.vault_key = None;
        self.doc = None;
        self.entries.clear();
        self.candidates.clear();
        Ok(self.status())
    }

    pub fn import_snapshot(&mut self, snapshot: &[u8]) -> CoreResult<()> {
        self.ensure_unlocked()?;
        let metadata = self.metadata.clone().ok_or(CoreError::NotInitialized)?;
        let key = self.vault_key.as_ref().ok_or(CoreError::Locked)?;
        let plaintext = open_snapshot(snapshot, key, &metadata.vault_id, metadata.epoch)?;
        let mut incoming = AutoCommit::load(&plaintext)?;
        verify_document_identity(&incoming, &metadata.vault_id)?;
        let doc = self.doc.as_mut().ok_or(CoreError::Locked)?;
        doc.merge(&mut incoming)?;
        self.persist_and_refresh()?;
        Ok(())
    }

    fn rotate_key(&mut self, current: &str, new_password: &str) -> CoreResult<VaultStatus> {
        self.ensure_unlocked()?;
        let metadata = self.metadata.clone().ok_or(CoreError::NotInitialized)?;
        let current_key = unwrap_vault_key(&metadata, current)?;
        if self
            .vault_key
            .as_ref()
            .is_none_or(|key| key.as_ref() != current_key.as_ref())
        {
            return Err(CoreError::InvalidPassword);
        }
        if self.entries.iter().any(|(_, conflicts)| *conflicts > 0) {
            return Err(CoreError::InvalidInput(
                "请先解决所有记录冲突，再进行安全轮换".to_string(),
            ));
        }

        let new_epoch = metadata.epoch + 1;
        let new_key = Zeroizing::new(random_bytes::<KEY_LEN>()?);
        let new_meta = VaultMetadata {
            created_at: metadata.created_at,
            ..create_metadata(
                new_password,
                &new_key,
                &metadata.vault_id,
                new_epoch,
                store::now_millis(),
                KdfParams::default(),
            )?
        };

        let compacted = self.compacted_document(&metadata.vault_id)?;
        let snapshot = {
            let mut compacted = compacted;
            compacted.save()
        };

        let conn = self.conn.as_mut().ok_or(CoreError::Locked)?;
        rekey_database(conn, &new_key)?;
        persist_snapshot(conn, &snapshot)?;
        save_metadata(&self.root, &new_meta)?;

        self.metadata = Some(new_meta);
        self.vault_key = Some(new_key);
        self.doc = Some(AutoCommit::load_with_options(
            &snapshot,
            LoadOptions::new().author(self.author_id()),
        )?);
        self.refresh_cache()?;
        Ok(self.status())
    }

    fn compacted_document(&self, vault_id: &str) -> CoreResult<AutoCommit> {
        let mut doc = self.new_document(vault_id)?;
        for (item, _) in &self.entries {
            put_item_in_doc(&mut doc, item)?;
        }
        Ok(doc)
    }

    fn new_document(&self, vault_id: &str) -> CoreResult<AutoCommit> {
        let mut doc =
            AutoCommit::load_with_options(&[], LoadOptions::new().author(self.author_id()))?;
        doc.put(ROOT, SCHEMA_KEY, SCHEMA_VERSION)?;
        doc.put(ROOT, VAULT_KEY, vault_id)?;
        Ok(doc)
    }

    fn author_id(&self) -> Author<'static> {
        let digest = Sha256::digest(self.device.device_id.as_bytes());
        Author::from(digest[..16].to_vec())
    }

    fn put_item(&mut self, item: &StoredItem) -> CoreResult<()> {
        let doc = self.doc.as_mut().ok_or(CoreError::Locked)?;
        put_item_in_doc(doc, item)
    }

    fn persist_and_refresh(&mut self) -> CoreResult<()> {
        let snapshot = {
            let doc = self.doc.as_mut().ok_or(CoreError::Locked)?;
            doc.save()
        };
        let conn = self.conn.as_mut().ok_or(CoreError::Locked)?;
        persist_snapshot(conn, &snapshot)?;
        self.refresh_cache()
    }

    fn refresh_cache(&mut self) -> CoreResult<()> {
        let doc = self.doc.as_ref().ok_or(CoreError::Locked)?;
        let candidates = collect_candidates(doc)?;
        let mut entries = Vec::new();
        for candidates_for_id in candidates.values() {
            let visible: Vec<&StoredItem> = candidates_for_id
                .iter()
                .filter(|item| !item.deleted)
                .collect();
            if visible.is_empty() {
                continue;
            }
            let primary = pick_primary(candidates_for_id).clone();
            let conflict_count = candidates_for_id.len().saturating_sub(1);
            entries.push((primary, conflict_count));
        }
        self.candidates = candidates;
        self.entries = entries;
        Ok(())
    }

    fn ensure_unlocked(&self) -> CoreResult<()> {
        if self.doc.is_none() || self.conn.is_none() || self.vault_key.is_none() {
            return Err(CoreError::Locked);
        }
        Ok(())
    }
}

fn validate_password(password: &str) -> CoreResult<()> {
    if password.chars().count() < 8 {
        return Err(CoreError::WeakPassword);
    }
    Ok(())
}

fn validate_imported_metadata(metadata: &VaultMetadata) -> CoreResult<()> {
    if metadata.version != 1
        || metadata.vault_id.trim().is_empty()
        || !metadata.vault_id.starts_with("vault-")
        || metadata.epoch == 0
    {
        return Err(CoreError::InvalidInput("保险库元数据版本或标识无效".into()));
    }
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD as B64;
    let salt = B64
        .decode(&metadata.kdf_salt)
        .map_err(|_| CoreError::InvalidInput("KDF salt 无效".into()))?;
    let nonce = B64
        .decode(&metadata.key_nonce)
        .map_err(|_| CoreError::InvalidInput("密钥 nonce 无效".into()))?;
    let wrapped = B64
        .decode(&metadata.wrapped_key)
        .map_err(|_| CoreError::InvalidInput("密钥包裹无效".into()))?;
    if salt.len() != crate::crypto::SALT_LEN
        || nonce.len() != crate::crypto::NONCE_LEN
        || wrapped.len() != KEY_LEN + 16
        || metadata.kdf.memory_kib < 8
        || metadata.kdf.iterations == 0
        || metadata.kdf.parallelism == 0
    {
        return Err(CoreError::InvalidInput("保险库密钥材料长度无效".into()));
    }
    Ok(())
}

fn validate_encrypted_database(db: &[u8]) -> CoreResult<()> {
    // SQLCipher databases do not start with the plaintext SQLite header.
    // We accept any encrypted SQLCipher page image produced by our app while
    // rejecting empty files and accidental plaintext SQLite exports.
    if db.len() < 4096 || db.len() % 4096 != 0 || db.starts_with(b"SQLite format 3") {
        return Err(CoreError::InvalidInput(
            "数据库文件不是有效的加密保险库".into(),
        ));
    }
    Ok(())
}

fn put_item_in_doc(doc: &mut AutoCommit, item: &StoredItem) -> CoreResult<()> {
    let key = format!("{ITEM_PREFIX}{}", item.id);
    let json = serde_json::to_string(item)?;
    doc.put(ROOT, key, json)?;
    Ok(())
}

fn collect_candidates(doc: &AutoCommit) -> CoreResult<HashMap<String, Vec<StoredItem>>> {
    let mut candidates: HashMap<String, Vec<StoredItem>> = HashMap::new();
    for key in doc.keys(ROOT) {
        if !key.starts_with(ITEM_PREFIX) {
            continue;
        }
        let mut unique: BTreeMap<String, StoredItem> = BTreeMap::new();
        for (value, _) in doc.get_all(ROOT, key.as_str())? {
            let Some(text) = value_to_string(&value) else {
                continue;
            };
            let item: StoredItem =
                serde_json::from_str(&text).map_err(|_| CoreError::InvalidData)?;
            unique.insert(text, item);
        }
        if unique.is_empty() {
            continue;
        }
        let id = unique
            .values()
            .next()
            .map(|item| item.id.clone())
            .unwrap_or_default();
        candidates.insert(id, unique.into_values().collect());
    }
    Ok(candidates)
}

fn value_to_string(value: &Value<'_>) -> Option<String> {
    match value {
        Value::Scalar(scalar) => match scalar.as_ref() {
            ScalarValue::Str(text) => Some(text.to_string()),
            _ => None,
        },
        _ => None,
    }
}

fn verify_document_identity(doc: &AutoCommit, expected_vault_id: &str) -> CoreResult<()> {
    let vault_id = doc
        .get(ROOT, VAULT_KEY)?
        .and_then(|(value, _)| value_to_string(&value))
        .ok_or(CoreError::VaultMismatch)?;
    if vault_id != expected_vault_id {
        return Err(CoreError::VaultMismatch);
    }
    let schema = doc.get(ROOT, SCHEMA_KEY)?;
    if schema.is_none() {
        return Err(CoreError::VaultMismatch);
    }
    Ok(())
}

fn pick_primary(candidates: &[StoredItem]) -> &StoredItem {
    candidates
        .iter()
        .filter(|item| !item.deleted)
        .max_by(|a, b| compare_candidates(a, b))
        .or_else(|| candidates.iter().max_by(|a, b| compare_candidates(a, b)))
        .expect("candidate list is never empty")
}

fn compare_candidates(a: &StoredItem, b: &StoredItem) -> std::cmp::Ordering {
    a.updated_at
        .cmp(&b.updated_at)
        .then_with(|| a.version.cmp(&b.version))
        .then_with(|| a.updated_by.cmp(&b.updated_by))
}

fn build_fields(
    inputs: &[FieldInput],
    existing: &[StoredField],
    _item_id: &str,
) -> Vec<StoredField> {
    inputs
        .iter()
        .map(|input| {
            let id = input
                .id
                .clone()
                .filter(|id| !id.trim().is_empty())
                .unwrap_or_else(|| Uuid::new_v4().to_string());
            let previous = existing.iter().find(|field| field.id == id).or_else(|| {
                existing
                    .iter()
                    .find(|field| field.secret == input.secret && field.label == input.label.trim())
            });
            let value = match (&input.value, previous) {
                (Some(value), _) => value.clone(),
                (None, Some(previous)) if input.secret && previous.secret => previous.value.clone(),
                (None, _) => String::new(),
            };
            StoredField {
                id,
                label: if input.label.trim().is_empty() {
                    if input.secret {
                        "凭据".to_string()
                    } else {
                        "字段".to_string()
                    }
                } else {
                    input.label.trim().to_string()
                },
                value,
                secret: input.secret,
            }
        })
        .collect()
}

fn normalize_tags(tags: Vec<String>) -> Vec<String> {
    let mut output = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for tag in tags {
        let tag = tag.trim().trim_start_matches('#').trim().to_string();
        if tag.is_empty() {
            continue;
        }
        let key = tag.to_lowercase();
        if seen.insert(key) {
            output.push(tag);
        }
    }
    output
}

fn resolved_title(raw_title: &str, body: &str) -> String {
    let trimmed = raw_title.trim();
    if !trimmed.is_empty() {
        return trimmed.to_string();
    }
    let summary = body
        .lines()
        .find(|line| !line.trim().is_empty())
        .map(|line| line.trim())
        .unwrap_or("");
    if summary.is_empty() {
        return "未命名记录".to_string();
    }
    let taken: String = summary.chars().take(48).collect();
    if summary.chars().count() > 48 {
        format!("{taken}…")
    } else {
        taken
    }
}

fn push_scalar_conflict(
    output: &mut Vec<ConflictInfo>,
    candidates: &[StoredItem],
    item_id: &str,
    field_id: &str,
    label: &str,
    secret: bool,
    extract: impl Fn(&StoredItem) -> String,
) {
    let values: Vec<ConflictValue> = candidates
        .iter()
        .map(|item| ConflictValue {
            value: extract(item),
            device_id: item.updated_by.clone(),
            updated_at: item.updated_at,
        })
        .collect();
    if distinct_conflict_values(&values) {
        output.push(ConflictInfo {
            item_id: item_id.to_string(),
            field_id: field_id.to_string(),
            field_label: label.to_string(),
            secret,
            values,
        });
    }
}

fn distinct_conflict_values(values: &[ConflictValue]) -> bool {
    values
        .iter()
        .map(|value| value.value.as_str())
        .collect::<std::collections::HashSet<_>>()
        .len()
        > 1
}

// Kept for API symmetry and so callers can keep AppHandle-free DTO conversion
// local to the desktop layer.
pub fn redacted_field_view(field: &FieldView) -> FieldView {
    FieldView {
        value: if field.secret {
            None
        } else {
            field.value.clone()
        },
        ..field.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{FieldInput, ItemInput, ItemType};
    use tempfile::TempDir;

    const PASSWORD: &str = "correct horse battery staple";

    fn sample_input(item_type: ItemType, title: &str) -> ItemInput {
        ItemInput {
            item_type,
            title: title.into(),
            body: "连接前先确认 VPN 已开启".into(),
            tags: vec!["生产".into(), "#运维".into(), "生产".into()],
            pinned: true,
            fields: vec![
                FieldInput {
                    id: None,
                    label: "主机名".into(),
                    value: Some("srv-prod-01".into()),
                    secret: false,
                },
                FieldInput {
                    id: None,
                    label: "密码".into(),
                    value: Some("S3cr3t-Token-Value".into()),
                    secret: true,
                },
            ],
        }
    }

    fn initialized_vault() -> (TempDir, VaultService) {
        let dir = TempDir::new().unwrap();
        let mut vault = VaultService::new(dir.path().to_path_buf()).unwrap();
        vault.initialize(PASSWORD, "测试主机 A").unwrap();
        (dir, vault)
    }

    #[test]
    fn master_password_must_be_at_least_eight_characters() {
        let dir = TempDir::new().unwrap();
        let mut vault = VaultService::new(dir.path().to_path_buf()).unwrap();
        assert!(matches!(
            vault.initialize("1234567", "短密码设备"),
            Err(CoreError::WeakPassword)
        ));
        assert!(!vault.status().initialized);

        let status = vault.initialize("12345678", "八位密码设备").unwrap();
        assert!(status.initialized && status.unlocked);
        vault.lock().unwrap();
        vault.unlock("12345678").unwrap();
    }

    #[test]
    fn initialize_unlock_wrong_password_and_persist() {
        let (dir, mut vault) = initialized_vault();
        assert!(vault.status().initialized);
        assert!(vault.status().unlocked);
        vault.lock().unwrap();
        assert!(!vault.status().unlocked);
        assert!(matches!(
            vault.unlock("wrong password 123"),
            Err(CoreError::InvalidPassword)
        ));

        vault.unlock(PASSWORD).unwrap();
        let created = vault
            .create_item(sample_input(ItemType::Host, "生产主机 srv-prod-01"))
            .unwrap();
        assert_eq!(created.tags, vec!["生产", "运维"]);
        drop(vault);

        let mut reopened = VaultService::new(dir.path().to_path_buf()).unwrap();
        assert!(matches!(reopened.unlock(PASSWORD), Ok(_)));
        let items = reopened.list_items().unwrap();
        assert_eq!(items.len(), 1);
        assert_eq!(items[0].title, "生产主机 srv-prod-01");
    }

    #[test]
    fn secrets_are_redacted_and_preserved_when_omitted() {
        let (_dir, mut vault) = initialized_vault();
        let created = vault
            .create_item(sample_input(ItemType::Host, "生产主机"))
            .unwrap();
        let secret_id = created
            .fields
            .iter()
            .find(|field| field.label == "密码")
            .unwrap()
            .id
            .clone();
        assert!(
            created
                .fields
                .iter()
                .find(|field| field.secret)
                .unwrap()
                .value
                .is_none()
        );
        assert_eq!(
            vault.reveal_secret(&created.id, &secret_id).unwrap(),
            "S3cr3t-Token-Value"
        );

        let updated = vault
            .update_item(
                &created.id,
                ItemInput {
                    title: "生产主机（已更新）".into(),
                    fields: vec![FieldInput {
                        id: Some(secret_id.clone()),
                        label: "密码".into(),
                        value: None,
                        secret: true,
                    }],
                    ..Default::default()
                },
            )
            .unwrap();
        assert_eq!(
            vault.reveal_secret(&updated.id, &secret_id).unwrap(),
            "S3cr3t-Token-Value"
        );

        let hits = vault.search("S3cr3t", None).unwrap();
        assert_eq!(hits.len(), 1);
        assert!(hits[0].secret_matched);
        assert!(!serde_json::to_string(&hits[0]).unwrap().contains("S3cr3t"));
    }

    #[test]
    fn crud_search_and_delete() {
        let (_dir, mut vault) = initialized_vault();
        let host = vault
            .create_item(sample_input(ItemType::Host, "PostgreSQL 生产数据库"))
            .unwrap();
        let url = vault
            .create_item(ItemInput {
                item_type: ItemType::Url,
                title: "Grafana 面板".into(),
                body: String::new(),
                tags: vec!["监控".into()],
                pinned: false,
                fields: vec![FieldInput {
                    id: None,
                    label: "URL".into(),
                    value: Some("https://grafana.example.com/d/prd".into()),
                    secret: false,
                }],
            })
            .unwrap();

        assert_eq!(vault.list_items().unwrap().len(), 2);
        assert_eq!(vault.search("数据库", None).unwrap()[0].item.id, host.id);
        assert_eq!(
            vault.search("postgrseql", None).unwrap()[0].item.id,
            host.id
        );
        assert_eq!(vault.search("grafna prd", None).unwrap()[0].item.id, url.id);
        assert!(
            vault
                .search("数据库", Some(ItemType::Url))
                .unwrap()
                .is_empty()
        );

        vault.delete_item(&url.id).unwrap();
        assert_eq!(vault.list_items().unwrap().len(), 1);
        assert!(matches!(
            vault.get_item(&url.id),
            Err(CoreError::ItemNotFound)
        ));
    }

    #[test]
    fn database_and_sidecars_contain_no_plaintext_content() {
        let (dir, mut vault) = initialized_vault();
        let item = vault
            .create_item(sample_input(ItemType::Host, "绝密主机唯一标题"))
            .unwrap();
        let secret_id = item
            .fields
            .iter()
            .find(|field| field.secret)
            .unwrap()
            .id
            .clone();
        assert_eq!(
            vault.reveal_secret(&item.id, &secret_id).unwrap(),
            "S3cr3t-Token-Value"
        );
        drop(vault);

        let db = fs::read(dir.path().join(store::DB_FILE)).unwrap();
        let db_str = String::from_utf8_lossy(&db);
        assert!(!db_str.contains("绝密主机唯一标题"));
        assert!(!db_str.contains("S3cr3t-Token-Value"));
        assert!(!db.starts_with(b"SQLite format 3"));

        for file in [store::META_FILE, store::DEVICE_FILE] {
            let text = fs::read_to_string(dir.path().join(file)).unwrap();
            assert!(!text.contains(PASSWORD));
            assert!(!text.contains("S3cr3t-Token-Value"));
            assert!(!text.contains("绝密主机唯一标题"));
        }
    }

    #[test]
    fn change_password_rotates_key_and_invalidates_old_password() {
        let (dir, mut vault) = initialized_vault();
        let item = vault
            .create_item(sample_input(ItemType::Host, "RDS 控制台"))
            .unwrap();
        vault.delete_item(&item.id).unwrap();
        let old_epoch = vault.epoch();
        let new_password = "a brand new strong passphrase";
        let status = vault.change_password(PASSWORD, new_password).unwrap();
        assert_eq!(status.epoch, old_epoch + 1);
        assert!(
            !vault
                .list_items()
                .unwrap()
                .iter()
                .any(|item| item.id == item.id)
        );
        vault.lock().unwrap();
        assert!(matches!(
            vault.unlock(PASSWORD),
            Err(CoreError::InvalidPassword)
        ));
        vault.unlock(new_password).unwrap();
        drop(vault);

        let mut reopened = VaultService::new(dir.path().to_path_buf()).unwrap();
        assert!(matches!(
            reopened.unlock(PASSWORD),
            Err(CoreError::InvalidPassword)
        ));
        reopened.unlock(new_password).unwrap();
        assert_eq!(reopened.epoch(), old_epoch + 1);
    }

    #[test]
    fn encrypted_snapshot_merges_offline_edits_and_preserves_conflicts() {
        let dir_a = TempDir::new().unwrap();
        let dir_b = TempDir::new().unwrap();
        let mut a = VaultService::new(dir_a.path().to_path_buf()).unwrap();
        a.initialize(PASSWORD, "设备 A").unwrap();
        let item = a
            .create_item(sample_input(ItemType::Note, "初始标题"))
            .unwrap();
        a.lock().unwrap();

        for file in [store::META_FILE, store::DEVICE_FILE, store::DB_FILE] {
            fs::copy(dir_a.path().join(file), dir_b.path().join(file)).unwrap();
        }
        let mut device_b: DeviceIdentity =
            serde_json::from_slice(&fs::read(dir_b.path().join(store::DEVICE_FILE)).unwrap())
                .unwrap();
        device_b.device_id = "dev-device-b".into();
        device_b.device_name = "设备 B".into();
        fs::write(
            dir_b.path().join(store::DEVICE_FILE),
            serde_json::to_vec_pretty(&device_b).unwrap(),
        )
        .unwrap();

        a.unlock(PASSWORD).unwrap();
        let mut b = VaultService::new(dir_b.path().to_path_buf()).unwrap();
        b.unlock(PASSWORD).unwrap();
        a.update_item(
            &item.id,
            ItemInput {
                item_type: ItemType::Note,
                title: "A 的离线修改".into(),
                body: "来自 A".into(),
                fields: item
                    .fields
                    .iter()
                    .map(|field| FieldInput {
                        id: Some(field.id.clone()),
                        label: field.label.clone(),
                        value: field.value.clone(),
                        secret: field.secret,
                    })
                    .collect(),
                ..Default::default()
            },
        )
        .unwrap();
        b.update_item(
            &item.id,
            ItemInput {
                item_type: ItemType::Note,
                title: "B 的离线修改".into(),
                body: "来自 B".into(),
                fields: item
                    .fields
                    .iter()
                    .map(|field| FieldInput {
                        id: Some(field.id.clone()),
                        label: field.label.clone(),
                        value: field.value.clone(),
                        secret: field.secret,
                    })
                    .collect(),
                ..Default::default()
            },
        )
        .unwrap();

        let snapshot_a = a.export_snapshot().unwrap();
        assert!(!String::from_utf8_lossy(&snapshot_a).contains("A 的离线修改"));
        b.import_snapshot(&snapshot_a).unwrap();
        assert_eq!(b.conflicts().unwrap().len(), 2);
        assert!(matches!(
            b.reveal_secret(
                &item.id,
                &b.get_item(&item.id)
                    .unwrap()
                    .fields
                    .iter()
                    .find(|field| field.secret)
                    .unwrap()
                    .id
            ),
            Err(CoreError::InvalidInput(_))
        ));
        let snapshot_b = b.export_snapshot().unwrap();
        a.import_snapshot(&snapshot_b).unwrap();
        assert!(a.get_item(&item.id).unwrap().conflict_count >= 1);

        // Resolve on B, then converge A to the resolved value.
        let resolved = b.resolve_conflict(&item.id, 0).unwrap();
        assert_eq!(resolved.conflict_count, 0);
        let resolved_snapshot = b.export_snapshot().unwrap();
        a.import_snapshot(&resolved_snapshot).unwrap();
        let resolved_a = a.get_item(&item.id).unwrap();
        assert_eq!(resolved_a.conflict_count, 0);
        assert!(resolved_a.title == "A 的离线修改" || resolved_a.title == "B 的离线修改");
    }

    #[test]
    fn tampered_snapshot_and_mismatched_vault_are_rejected() {
        let (dir_a, mut a) = initialized_vault();
        a.create_item(sample_input(ItemType::Note, "A")).unwrap();
        let mut snapshot = a.export_snapshot().unwrap();
        let last = snapshot.len() - 1;
        snapshot[last] ^= 0xff;
        assert!(matches!(
            a.import_snapshot(&snapshot),
            Err(CoreError::VaultMismatch)
        ));

        let dir_b = TempDir::new().unwrap();
        let mut b = VaultService::new(dir_b.path().to_path_buf()).unwrap();
        b.initialize("another secure password", "B").unwrap();
        assert!(matches!(
            b.import_snapshot(&a.export_snapshot().unwrap()),
            Err(CoreError::VaultMismatch)
        ));
        let _ = dir_a;
    }

    #[test]
    fn export_and_join_vault_bundle_on_empty_device() {
        let (_dir_a, mut a) = initialized_vault();
        let item = a
            .create_item(sample_input(ItemType::Host, "新电脑同步主机"))
            .unwrap();
        let bundle = a.export_vault_bundle().unwrap();
        assert!(bundle.meta_json.contains("\"epoch\":1"));
        assert!(bundle.db.len() >= 4096);
        assert!(!String::from_utf8_lossy(&bundle.db).contains("新电脑同步主机"));

        let dir_b = TempDir::new().unwrap();
        let mut b = VaultService::new(dir_b.path().to_path_buf()).unwrap();
        let device_id_before = b.device_id().to_string();
        let status = b.join_vault_bundle(&bundle.meta_json, &bundle.db).unwrap();
        assert!(status.initialized);
        assert!(!status.unlocked);
        assert_eq!(status.vault_id.as_deref(), a.vault_id());
        assert_eq!(status.device_id, device_id_before);
        assert!(matches!(b.list_items(), Err(CoreError::Locked)));

        b.unlock(PASSWORD).unwrap();
        assert_eq!(b.get_item(&item.id).unwrap().title, "新电脑同步主机");
        assert!(matches!(
            b.join_vault_bundle(&bundle.meta_json, &bundle.db),
            Err(CoreError::AlreadyInitialized)
        ));
    }

    #[test]
    fn join_rejects_malformed_or_plaintext_bundle() {
        let dir = TempDir::new().unwrap();
        let mut vault = VaultService::new(dir.path().to_path_buf()).unwrap();
        let bad_db = vec![0u8; 4096];
        assert!(matches!(
            vault.join_vault_bundle("{}", &bad_db),
            Err(CoreError::InvalidInput(_))
        ));
        let (_dir_a, mut a) = initialized_vault();
        let mut bundle = a.export_vault_bundle().unwrap();
        bundle.db = b"SQLite format 3\0".repeat(300);
        assert!(matches!(
            vault.join_vault_bundle(&bundle.meta_json, &bundle.db),
            Err(CoreError::InvalidInput(_))
        ));
        assert!(!vault.status().initialized);
    }

    #[test]
    fn replace_vault_bundle_requires_newer_same_vault_and_keeps_device_identity() {
        let (_dir_a, mut a) = initialized_vault();
        let item = a
            .create_item(sample_input(ItemType::Note, "轮换后仍保留"))
            .unwrap();

        let dir_b = TempDir::new().unwrap();
        let mut b = VaultService::new(dir_b.path().to_path_buf()).unwrap();
        let device_id_b = b.device_id().to_string();
        let initial = a.export_vault_bundle().unwrap();
        b.join_vault_bundle(&initial.meta_json, &initial.db)
            .unwrap();
        b.unlock(PASSWORD).unwrap();

        let new_password = "new rotated master password";
        a.change_password(PASSWORD, new_password).unwrap();
        let rotated = a.export_vault_bundle().unwrap();

        assert!(matches!(
            b.replace_vault_bundle(&initial.meta_json, &initial.db),
            Err(CoreError::VaultMismatch)
        ));
        let status = b
            .replace_vault_bundle(&rotated.meta_json, &rotated.db)
            .unwrap();
        assert!(status.initialized);
        assert!(!status.unlocked);
        assert_eq!(status.epoch, 2);
        assert_eq!(status.device_id, device_id_b);
        assert!(status.vault_id == a.vault_id().map(str::to_string));
        assert!(matches!(
            b.unlock(PASSWORD),
            Err(CoreError::InvalidPassword)
        ));
        b.unlock(new_password).unwrap();
        assert_eq!(b.get_item(&item.id).unwrap().title, "轮换后仍保留");

        let dir_c = TempDir::new().unwrap();
        let mut c = VaultService::new(dir_c.path().to_path_buf()).unwrap();
        c.initialize("another secure password", "C").unwrap();
        assert!(matches!(
            c.replace_vault_bundle(&rotated.meta_json, &rotated.db),
            Err(CoreError::VaultMismatch)
        ));
    }

    #[test]
    fn export_items_for_merge_and_merge_external_items_combine_two_vaults() {
        let (_dir_a, mut a) = initialized_vault();
        let dir_b = TempDir::new().unwrap();
        let mut b = VaultService::new(dir_b.path().to_path_buf()).unwrap();
        b.initialize(PASSWORD, "测试主机 B").unwrap();

        let a_item = a
            .create_item(sample_input(ItemType::Host, "A 的主机记录"))
            .unwrap();
        let b_item = b
            .create_item(sample_input(ItemType::Url, "B 的网址记录"))
            .unwrap();
        let deleted = b
            .create_item(sample_input(ItemType::Note, "B 已删除的记录"))
            .unwrap();
        b.delete_item(&deleted.id).unwrap();

        // Only visible records are exported; the tombstone never travels.
        let exported = b.export_items_for_merge().unwrap();
        assert_eq!(exported.len(), 1);
        assert_eq!(exported[0].id, b_item.id);

        assert_eq!(a.merge_external_items(exported).unwrap(), 1);
        let titles: Vec<String> = a
            .list_items()
            .unwrap()
            .into_iter()
            .map(|item| item.title)
            .collect();
        assert_eq!(titles.len(), 2);
        assert!(titles.contains(&"A 的主机记录".to_string()));
        assert!(titles.contains(&"B 的网址记录".to_string()));
        assert!(!titles.contains(&"B 已删除的记录".to_string()));
        assert!(a.conflicts().unwrap().is_empty());

        // Merged records keep their field values, including secret ones, and
        // behave like any other local record afterwards.
        let detail = a.get_item(&b_item.id).unwrap();
        let secret_id = detail
            .fields
            .iter()
            .find(|field| field.secret)
            .unwrap()
            .id
            .clone();
        assert_eq!(
            a.reveal_secret(&b_item.id, &secret_id).unwrap(),
            "S3cr3t-Token-Value"
        );
        a.delete_item(&b_item.id).unwrap();
        let remaining: Vec<String> = a
            .list_items()
            .unwrap()
            .into_iter()
            .map(|item| item.title)
            .collect();
        assert_eq!(remaining, vec!["A 的主机记录".to_string()]);
        assert_eq!(a.get_item(&a_item.id).unwrap().title, "A 的主机记录");
    }

    #[test]
    fn merge_external_items_skips_duplicates_tombstones_and_invalid_ids() {
        let (_dir, mut vault) = initialized_vault();
        vault
            .create_item(sample_input(ItemType::Host, "本机记录"))
            .unwrap();
        let exported = vault.export_items_for_merge().unwrap();
        let existing = exported[0].clone();

        // Same id as a local record: the host copy always wins.
        let mut duplicate = existing.clone();
        duplicate.title = "外来覆盖标题".into();
        // A tombstone must never delete the host record with the same id.
        let mut tombstone = existing.clone();
        tombstone.deleted = true;
        tombstone.title = "外来删除".into();
        // A record without a usable identifier is ignored.
        let mut invalid = existing.clone();
        invalid.id = "not-a-uuid".into();
        invalid.title = "非法标识".into();
        // A genuinely new record is the only one that lands.
        let mut fresh = existing.clone();
        fresh.id = Uuid::new_v4().to_string();
        fresh.title = "外来新记录".into();
        let fresh_id = fresh.id.clone();
        let mut fresh_tombstone = fresh.clone();
        fresh_tombstone.id = Uuid::new_v4().to_string();
        fresh_tombstone.deleted = true;
        fresh_tombstone.title = "外来新删除".into();

        let merged = vault
            .merge_external_items(vec![
                duplicate,
                tombstone,
                invalid,
                fresh,
                fresh_tombstone,
                existing,
            ])
            .unwrap();
        assert_eq!(merged, 1);

        let titles: Vec<String> = vault
            .list_items()
            .unwrap()
            .into_iter()
            .map(|item| item.title)
            .collect();
        assert_eq!(titles.len(), 2);
        assert!(titles.contains(&"本机记录".to_string()));
        assert!(titles.contains(&"外来新记录".to_string()));
        assert!(!titles.contains(&"外来覆盖标题".to_string()));
        assert!(!titles.contains(&"外来新删除".to_string()));
        assert!(vault.conflicts().unwrap().is_empty());

        // Re-sending an already merged record changes nothing.
        let mut resend = fresh_title("外来新记录");
        resend.id = fresh_id;
        assert_eq!(vault.merge_external_items(vec![resend]).unwrap(), 0);
        assert_eq!(vault.list_items().unwrap().len(), 2);
    }

    fn fresh_title(title: &str) -> StoredItem {
        StoredItem {
            id: Uuid::new_v4().to_string(),
            item_type: ItemType::Note,
            title: title.into(),
            body: String::new(),
            tags: Vec::new(),
            pinned: false,
            fields: Vec::new(),
            version: 1,
            created_at: 1,
            updated_at: 1,
            updated_by: "dev-external".into(),
            deleted: false,
        }
    }

    #[test]
    fn replace_with_joined_vault_installs_the_host_vault_locked() {
        let (_dir_a, mut a) = initialized_vault();
        a.create_item(sample_input(ItemType::Host, "主机记录"))
            .unwrap();
        let host_vault_id = a.vault_id().map(str::to_string);

        let dir_b = TempDir::new().unwrap();
        let mut b = VaultService::new(dir_b.path().to_path_buf()).unwrap();
        b.initialize("another secure password", "测试主机 B")
            .unwrap();
        let device_id_b = b.device_id().to_string();
        b.create_item(sample_input(ItemType::Note, "本机记录"))
            .unwrap();

        // The joining device hands its records over first, then installs the
        // host vault that now contains both sides.
        let items = b.export_items_for_merge().unwrap();
        assert_eq!(a.merge_external_items(items).unwrap(), 1);
        let bundle = a.export_vault_bundle().unwrap();

        let status = b
            .replace_with_joined_vault(&bundle.meta_json, &bundle.db)
            .unwrap();
        assert!(status.initialized);
        assert!(!status.unlocked);
        assert_eq!(status.vault_id, host_vault_id);
        assert_eq!(status.device_id, device_id_b);
        assert!(matches!(b.list_items(), Err(CoreError::Locked)));
        assert!(matches!(
            b.export_items_for_merge(),
            Err(CoreError::Locked)
        ));
        assert!(matches!(
            b.unlock("another secure password"),
            Err(CoreError::InvalidPassword)
        ));

        b.unlock(PASSWORD).unwrap();
        let titles: Vec<String> = b
            .list_items()
            .unwrap()
            .into_iter()
            .map(|item| item.title)
            .collect();
        assert_eq!(titles.len(), 2);
        assert!(titles.contains(&"主机记录".to_string()));
        assert!(titles.contains(&"本机记录".to_string()));

        // Joining the same vault twice is rejected.
        let error = b
            .replace_with_joined_vault(&bundle.meta_json, &bundle.db)
            .unwrap_err();
        assert!(
            matches!(&error, CoreError::InvalidInput(message) if message.contains("同一个保险库")),
            "unexpected error: {error}"
        );
        assert!(b.status().unlocked);

        // A locked device and a malformed bundle are both rejected early.
        let dir_c = TempDir::new().unwrap();
        let mut c = VaultService::new(dir_c.path().to_path_buf()).unwrap();
        c.initialize("another secure password", "C").unwrap();
        c.lock().unwrap();
        assert!(matches!(
            c.replace_with_joined_vault(&bundle.meta_json, &bundle.db),
            Err(CoreError::Locked)
        ));
        c.unlock("another secure password").unwrap();
        assert!(matches!(
            c.replace_with_joined_vault("{}", &bundle.db),
            Err(CoreError::InvalidInput(_))
        ));
        assert!(matches!(
            c.replace_with_joined_vault(&bundle.meta_json, b"SQLite format 3\0"),
            Err(CoreError::InvalidInput(_))
        ));
        assert!(c.status().unlocked);
    }

    #[test]
    fn reset_local_vault_requires_password_and_preserves_device_identity() {
        let (dir, mut vault) = initialized_vault();
        vault
            .create_item(sample_input(ItemType::Host, "重置测试主机"))
            .unwrap();
        let device_id = vault.device_id().to_string();
        let device_name = vault.device_name().to_string();

        assert!(matches!(
            vault.reset_local_vault("wrong password"),
            Err(CoreError::InvalidPassword)
        ));
        assert!(vault.status().initialized);
        assert!(db_path(dir.path()).exists());

        let status = vault.reset_local_vault(PASSWORD).unwrap();
        assert!(!status.initialized);
        assert!(!status.unlocked);
        assert_eq!(status.epoch, 0);
        assert_eq!(status.item_count, 0);
        assert_eq!(status.vault_id, None);
        assert_eq!(status.device_id, device_id);
        assert_eq!(status.device_name, device_name);
        assert!(dir.path().join(store::DEVICE_FILE).exists());
        assert!(!db_path(dir.path()).exists());
        assert!(!dir.path().join(store::META_FILE).exists());

        vault
            .initialize("replacement master password", "新设备名")
            .unwrap();
        assert!(vault.status().initialized);
        assert!(vault.list_items().unwrap().is_empty());
    }
}
