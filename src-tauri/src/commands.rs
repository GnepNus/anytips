use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anytips_core::{
    ConflictInfo, ItemDetail, ItemInput, ItemSummary, ItemType, SearchHit, VaultStatus,
};
use serde::Serialize;
use tauri::{AppHandle, State};

use crate::shortcuts::{ShortcutBindings, ShortcutStatus};
use crate::state::AppState;
use crate::sync_manager::{PairingOffer, PeerView, SyncReport, SyncStatus};

fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as u64)
        .unwrap_or_default()
}

fn map_error(error: impl ToString) -> String {
    error.to_string()
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CopyResult {
    pub copied: bool,
    pub clears_at: Option<u64>,
}

#[tauri::command]
pub fn vault_status(state: State<'_, AppState>) -> Result<VaultStatus, String> {
    Ok(state.vault.lock().map_err(map_error)?.status())
}

#[tauri::command]
pub fn vault_init(
    master_password: String,
    device_name: String,
    state: State<'_, AppState>,
) -> Result<VaultStatus, String> {
    let status = state
        .vault
        .lock()
        .map_err(map_error)?
        .initialize(&master_password, &device_name)
        .map_err(map_error)?;
    let mut sync = state.sync.lock().map_err(map_error)?;
    sync.set_device_name(&status.device_name)?;
    sync.start_if_unlocked(&status)?;
    Ok(status)
}

#[tauri::command]
pub fn vault_unlock(
    master_password: String,
    state: State<'_, AppState>,
) -> Result<VaultStatus, String> {
    let status = state
        .vault
        .lock()
        .map_err(map_error)?
        .unlock(&master_password)
        .map_err(map_error)?;
    state
        .sync
        .lock()
        .map_err(map_error)?
        .start_if_unlocked(&status)?;
    Ok(status)
}

#[tauri::command]
pub fn vault_lock(state: State<'_, AppState>) -> Result<VaultStatus, String> {
    state.sync.lock().map_err(map_error)?.stop();
    state
        .vault
        .lock()
        .map_err(map_error)?
        .lock()
        .map_err(map_error)
}

#[tauri::command]
pub fn vault_change_password(
    current_password: String,
    new_password: String,
    state: State<'_, AppState>,
) -> Result<VaultStatus, String> {
    let mut sync = state.sync.lock().map_err(map_error)?;
    let reachable = sync.sync_reachable_peer_ids();
    let status = state
        .vault
        .lock()
        .map_err(map_error)?
        .change_password(&current_password, &new_password)
        .map_err(map_error)?;
    let bundle = state
        .vault
        .lock()
        .map_err(map_error)?
        .export_vault_bundle()
        .map_err(map_error)?;
    sync.push_rotation(&bundle, &reachable)?;
    Ok(status)
}

#[tauri::command]
pub fn compact_and_rotate(
    current_password: String,
    state: State<'_, AppState>,
) -> Result<VaultStatus, String> {
    let mut sync = state.sync.lock().map_err(map_error)?;
    let reachable = sync.sync_reachable_peer_ids();
    let status = state
        .vault
        .lock()
        .map_err(map_error)?
        .compact_and_rotate(&current_password)
        .map_err(map_error)?;
    let bundle = state
        .vault
        .lock()
        .map_err(map_error)?
        .export_vault_bundle()
        .map_err(map_error)?;
    sync.push_rotation(&bundle, &reachable)?;
    Ok(status)
}

#[tauri::command]
pub fn vault_reset(
    current_password: String,
    state: State<'_, AppState>,
) -> Result<VaultStatus, String> {
    state.sync.lock().map_err(map_error)?.stop();
    state
        .vault
        .lock()
        .map_err(map_error)?
        .reset_local_vault(&current_password)
        .map_err(map_error)
}

#[tauri::command]
pub fn list_items(state: State<'_, AppState>) -> Result<Vec<ItemSummary>, String> {
    state
        .vault
        .lock()
        .map_err(map_error)?
        .list_items()
        .map_err(map_error)
}

#[tauri::command]
pub fn search_items(
    query: String,
    item_type: Option<ItemType>,
    state: State<'_, AppState>,
) -> Result<Vec<SearchHit>, String> {
    state
        .vault
        .lock()
        .map_err(map_error)?
        .search(&query, item_type)
        .map_err(map_error)
}

#[tauri::command]
pub fn get_item(id: String, state: State<'_, AppState>) -> Result<ItemDetail, String> {
    state
        .vault
        .lock()
        .map_err(map_error)?
        .get_item(&id)
        .map_err(map_error)
}

#[tauri::command]
pub fn create_item(input: ItemInput, state: State<'_, AppState>) -> Result<ItemDetail, String> {
    state
        .vault
        .lock()
        .map_err(map_error)?
        .create_item(input)
        .map_err(map_error)
}

#[tauri::command]
pub fn update_item(
    id: String,
    input: ItemInput,
    state: State<'_, AppState>,
) -> Result<ItemDetail, String> {
    state
        .vault
        .lock()
        .map_err(map_error)?
        .update_item(&id, input)
        .map_err(map_error)
}

#[tauri::command]
pub fn delete_item(id: String, state: State<'_, AppState>) -> Result<(), String> {
    state
        .vault
        .lock()
        .map_err(map_error)?
        .delete_item(&id)
        .map_err(map_error)
}

#[tauri::command]
pub fn reveal_secret(
    item_id: String,
    field_id: String,
    state: State<'_, AppState>,
) -> Result<String, String> {
    state
        .vault
        .lock()
        .map_err(map_error)?
        .reveal_secret(&item_id, &field_id)
        .map_err(map_error)
}

#[tauri::command]
pub fn list_conflicts(state: State<'_, AppState>) -> Result<Vec<ConflictInfo>, String> {
    state
        .vault
        .lock()
        .map_err(map_error)?
        .conflicts()
        .map_err(map_error)
}

#[tauri::command]
pub fn resolve_conflict(
    item_id: String,
    _field_id: String,
    value_index: usize,
    state: State<'_, AppState>,
) -> Result<ItemDetail, String> {
    state
        .vault
        .lock()
        .map_err(map_error)?
        .resolve_conflict(&item_id, value_index)
        .map_err(map_error)
}

#[tauri::command]
pub fn copy_text(text: String, secret: bool) -> Result<CopyResult, String> {
    let mut clipboard = arboard::Clipboard::new().map_err(map_error)?;
    clipboard.set_text(text.clone()).map_err(map_error)?;
    if !secret {
        return Ok(CopyResult {
            copied: true,
            clears_at: None,
        });
    }

    let clears_at = now_millis().saturating_add(30_000);
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(30));
        if let Ok(mut clipboard) = arboard::Clipboard::new() {
            if clipboard.get_text().ok().as_deref() == Some(text.as_str()) {
                let _ = clipboard.clear();
            }
        }
    });
    Ok(CopyResult {
        copied: true,
        clears_at: Some(clears_at),
    })
}

#[tauri::command]
pub fn sync_status(state: State<'_, AppState>) -> Result<SyncStatus, String> {
    state.sync.lock().map_err(map_error)?.status()
}

#[tauri::command]
pub fn sync_list_peers(state: State<'_, AppState>) -> Result<Vec<PeerView>, String> {
    Ok(state.sync.lock().map_err(map_error)?.status()?.peers)
}

#[tauri::command]
pub fn sync_pair_offer(state: State<'_, AppState>) -> Result<PairingOffer, String> {
    state.sync.lock().map_err(map_error)?.create_pairing_offer()
}

#[tauri::command]
pub fn sync_join_offer(
    address: String,
    code: String,
    state: State<'_, AppState>,
) -> Result<PairingOffer, String> {
    let mut sync = state.sync.lock().map_err(map_error)?;
    let offer = sync.join_pairing_offer(&address, &code)?;
    // A freshly joined vault is installed locked, so the listener has nothing
    // left to protect until the user unlocks it with the shared password.
    let unlocked = state
        .vault
        .lock()
        .map_err(map_error)?
        .status()
        .unlocked;
    if !unlocked {
        sync.stop();
    }
    Ok(offer)
}

#[tauri::command]
pub fn sync_now(state: State<'_, AppState>) -> Result<Vec<SyncReport>, String> {
    state.sync.lock().map_err(map_error)?.sync_now()
}

#[tauri::command]
pub fn sync_revoke_peer(device_id: String, state: State<'_, AppState>) -> Result<(), String> {
    state
        .sync
        .lock()
        .map_err(map_error)?
        .revoke_peer(&device_id)
}

#[tauri::command]
pub fn sync_update_peer_address(
    device_id: String,
    address: String,
    state: State<'_, AppState>,
) -> Result<SyncReport, String> {
    state
        .sync
        .lock()
        .map_err(map_error)?
        .update_peer_address(&device_id, &address)
}

#[tauri::command]
pub fn shortcut_get(bindings: State<'_, ShortcutBindings>) -> ShortcutStatus {
    bindings.status()
}

#[tauri::command]
pub fn shortcut_set(
    app: AppHandle,
    quick_search: String,
    quick_capture: String,
    bindings: State<'_, ShortcutBindings>,
) -> Result<ShortcutStatus, String> {
    bindings.apply(&app, &quick_search, &quick_capture)
}
