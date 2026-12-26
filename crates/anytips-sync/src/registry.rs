use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};

use crate::{
    error::{Result, SyncError},
    util::atomic_write,
};

const REGISTRY_VERSION: u32 = 1;
const REGISTRY_FILE: &str = "peers.json";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PeerRecord {
    pub device_id: String,
    pub device_name: String,
    pub public_key: [u8; 32],
    pub paired_at: u64,
    pub last_address: Option<String>,
    pub last_sync_at: Option<u64>,
    pub revoked: bool,
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct RegistryFile {
    version: u32,
    peers: BTreeMap<String, PeerRecord>,
}

/// Persistent trust registry. It stores public keys and connection metadata
/// only; private identity keys and vault content never enter this file.
pub struct PeerRegistry {
    path: PathBuf,
    peers: BTreeMap<String, PeerRecord>,
}

impl PeerRegistry {
    pub fn load(root: &Path) -> Result<Self> {
        let path = root.join(REGISTRY_FILE);
        if !path.exists() {
            return Ok(Self {
                path,
                peers: BTreeMap::new(),
            });
        }
        let data: RegistryFile = serde_json::from_slice(&fs::read(&path)?)?;
        if data.version != REGISTRY_VERSION {
            return Err(SyncError::InvalidInput(
                "unsupported peer registry version".to_owned(),
            ));
        }
        Ok(Self {
            path,
            peers: data.peers,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn list(&self) -> Vec<PeerRecord> {
        self.peers.values().cloned().collect()
    }

    pub fn get(&self, device_id: &str) -> Option<&PeerRecord> {
        self.peers.get(device_id)
    }

    pub fn upsert(&mut self, mut peer: PeerRecord) -> Result<()> {
        if peer.device_id.trim().is_empty() || peer.device_name.trim().is_empty() {
            return Err(SyncError::InvalidInput(
                "peer id and name must not be empty".to_owned(),
            ));
        }
        if peer.paired_at == 0 {
            peer.paired_at = now_ms();
        }
        if self
            .peers
            .get(&peer.device_id)
            .is_some_and(|existing| existing.revoked)
        {
            return Err(SyncError::PeerRevoked(peer.device_id));
        }
        peer.revoked = false;
        self.peers.insert(peer.device_id.clone(), peer);
        self.save()
    }

    pub fn mark_synced(&mut self, device_id: &str, address: Option<&str>) -> Result<()> {
        let peer = self
            .peers
            .get_mut(device_id)
            .ok_or_else(|| SyncError::PeerNotFound(device_id.to_owned()))?;
        if peer.revoked {
            return Err(SyncError::PeerRevoked(device_id.to_owned()));
        }
        peer.last_sync_at = Some(now_ms());
        if address.is_some() {
            peer.last_address = address.map(str::to_owned);
        }
        self.save()
    }

    pub fn revoke(&mut self, device_id: &str) -> Result<()> {
        let peer = self
            .peers
            .get_mut(device_id)
            .ok_or_else(|| SyncError::PeerNotFound(device_id.to_owned()))?;
        peer.revoked = true;
        self.save()
    }

    /// Removes a trust record so the user can explicitly pair the device again.
    pub fn remove(&mut self, device_id: &str) -> Result<Option<PeerRecord>> {
        let removed = self.peers.remove(device_id);
        if removed.is_some() {
            self.save()?;
        }
        Ok(removed)
    }

    /// Keeps only the given peer and drops every other trust record. Used when
    /// this device joins another vault: pairings made by the discarded vault no
    /// longer apply and have to be paired again.
    pub fn retain_only(&mut self, keep_device_id: &str) -> Result<()> {
        self.peers.retain(|device_id, _| device_id == keep_device_id);
        self.save()
    }

    fn save(&self) -> Result<()> {
        let file = RegistryFile {
            version: REGISTRY_VERSION,
            peers: self.peers.clone(),
        };
        let json = serde_json::to_vec_pretty(&file)?;
        atomic_write(&self.path, &json)
    }
}

fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

#[cfg(test)]
mod tests {
    use tempfile::tempdir;

    use super::*;

    fn peer(id: &str) -> PeerRecord {
        PeerRecord {
            device_id: id.to_owned(),
            device_name: format!("Device {id}"),
            public_key: [id.as_bytes()[0]; 32],
            paired_at: 0,
            last_address: None,
            last_sync_at: None,
            revoked: false,
        }
    }

    #[test]
    fn registry_round_trips_and_records_sync_metadata() {
        let directory = tempdir().unwrap();
        let mut registry = PeerRegistry::load(directory.path()).unwrap();
        registry.upsert(peer("a")).unwrap();
        registry
            .mark_synced("a", Some("192.168.1.20:48122"))
            .unwrap();

        let reopened = PeerRegistry::load(directory.path()).unwrap();
        let stored = reopened.get("a").unwrap();
        assert_eq!(stored.device_name, "Device a");
        assert_eq!(stored.last_address.as_deref(), Some("192.168.1.20:48122"));
        assert!(stored.last_sync_at.is_some());
        assert!(stored.paired_at > 0);
    }

    #[test]
    fn revoked_peer_cannot_be_silently_restored() {
        let directory = tempdir().unwrap();
        let mut registry = PeerRegistry::load(directory.path()).unwrap();
        registry.upsert(peer("b")).unwrap();
        registry.revoke("b").unwrap();
        assert!(matches!(
            registry.upsert(peer("b")),
            Err(SyncError::PeerRevoked(_))
        ));
        assert!(registry.get("b").unwrap().revoked);
    }

    #[test]
    fn explicit_remove_allows_a_fresh_pairing() {
        let directory = tempdir().unwrap();
        let mut registry = PeerRegistry::load(directory.path()).unwrap();
        registry.upsert(peer("c")).unwrap();
        registry.revoke("c").unwrap();
        assert!(registry.remove("c").unwrap().is_some());
        registry.upsert(peer("c")).unwrap();
        assert!(!registry.get("c").unwrap().revoked);
    }

    #[test]
    fn missing_registry_is_empty() {
        let directory = tempdir().unwrap();
        let registry = PeerRegistry::load(directory.path()).unwrap();
        assert!(registry.list().is_empty());
    }

    #[test]
    fn retain_only_drops_peers_from_a_previous_vault() {
        let directory = tempdir().unwrap();
        let mut registry = PeerRegistry::load(directory.path()).unwrap();
        registry.upsert(peer("old")).unwrap();
        registry.upsert(peer("kept")).unwrap();

        registry.retain_only("kept").unwrap();
        assert_eq!(
            registry
                .list()
                .into_iter()
                .map(|record| record.device_id)
                .collect::<Vec<_>>(),
            vec!["kept".to_owned()]
        );

        let reopened = PeerRegistry::load(directory.path()).unwrap();
        assert_eq!(reopened.list().len(), 1);
        assert!(reopened.get("kept").is_some());
        assert!(reopened.get("old").is_none());
    }
}
