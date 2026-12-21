use std::sync::{Arc, Mutex};

use anytips_core::VaultService;

use crate::sync_manager::SyncManager;

pub struct AppState {
    pub vault: Arc<Mutex<VaultService>>,
    pub sync: Mutex<SyncManager>,
}

impl AppState {
    pub fn new(root: std::path::PathBuf) -> Result<Self, String> {
        let vault = VaultService::new(root.clone()).map_err(|error| error.to_string())?;
        let device_name = vault.status().device_name;
        let vault = Arc::new(Mutex::new(vault));
        let sync = SyncManager::new(root.clone(), vault.clone(), &device_name)?;
        Ok(Self {
            vault,
            sync: Mutex::new(sync),
        })
    }
}
