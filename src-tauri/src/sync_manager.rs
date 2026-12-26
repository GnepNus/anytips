use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use anytips_core::{StoredItem, VaultBundle, VaultService, VaultStatus};
use anytips_sync::{
    DEFAULT_PAIRING_TTL, DeviceIdentity, MdnsBrowser, MdnsPublisher, PairingCode, PeerRecord,
    PeerRegistry, SecureChannel, decode_public_key,
};
use base64::{Engine as _, engine::general_purpose::STANDARD as BASE64};
use serde::{Deserialize, Serialize};
use uuid::Uuid;

const AUTO_SYNC_INTERVAL_MS: u64 = 12_000;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PeerView {
    pub device_id: String,
    pub device_name: String,
    pub address: Option<String>,
    pub state: String,
    pub paired: bool,
    pub last_sync_at: Option<u64>,
    pub error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncStatus {
    pub running: bool,
    pub discovering: bool,
    pub listen_address: Option<String>,
    pub vault_epoch: u64,
    pub peers: Vec<PeerView>,
    pub last_error: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PairingOffer {
    pub session_id: String,
    pub code: String,
    pub address: String,
    pub expires_at: u64,
    pub role: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncReport {
    pub peer_id: String,
    pub sent_changes: u64,
    pub received_changes: u64,
    pub finished_at: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PairHello {
    kind: String,
    device_id: String,
    device_name: String,
    public_key: String,
    sync_address: Option<String>,
    /// Records the joining device wants merged into the host vault. Only set
    /// when the joining device is already initialized and unlocked.
    #[serde(default)]
    merge_items_json: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PairWelcome {
    kind: String,
    device_id: String,
    device_name: String,
    public_key: String,
    sync_address: String,
    meta_json: String,
    db_base64: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum SyncEnvelope {
    Sync {
        snapshot: String,
        listen_address: Option<String>,
        epoch: u64,
        vault_id: String,
    },
    SyncAck {
        snapshot: String,
        epoch: u64,
    },
    VaultRotate {
        meta_json: String,
        db_base64: String,
    },
    VaultRotateAck {
        epoch: u64,
    },
    Error {
        message: String,
    },
}

#[derive(Debug, Clone)]
struct PeerRuntime {
    state: String,
    address: Option<String>,
    error: Option<String>,
    last_attempt_at: u64,
}

impl Default for PeerRuntime {
    fn default() -> Self {
        Self {
            state: "offline".to_string(),
            address: None,
            error: None,
            last_attempt_at: 0,
        }
    }
}

struct Shared {
    identity: RwLock<DeviceIdentity>,
    registry: Mutex<PeerRegistry>,
    runtime: Mutex<HashMap<String, PeerRuntime>>,
    vault: Arc<Mutex<VaultService>>,
    stop: AtomicBool,
    running: AtomicBool,
    discovering: AtomicBool,
    listen_address: Mutex<Option<String>>,
    last_error: Mutex<Option<String>>,
    sync_gate: Mutex<()>,
    pairing_generation: AtomicU64,
}

pub struct SyncManager {
    root: PathBuf,
    shared: Arc<Shared>,
    listener_thread: Option<JoinHandle<()>>,
    discovery_thread: Option<JoinHandle<()>>,
    pairing_threads: Vec<JoinHandle<()>>,
}

impl SyncManager {
    pub fn new(
        root: PathBuf,
        vault: Arc<Mutex<VaultService>>,
        device_name: &str,
    ) -> Result<Self, String> {
        let mut identity = DeviceIdentity::load_or_create(&root, device_name)
            .map_err(|error| error.to_string())?;
        if !device_name.trim().is_empty() && identity.name() != device_name.trim() {
            identity
                .rename(&root, device_name)
                .map_err(|error| error.to_string())?;
        }
        let registry = PeerRegistry::load(&root).map_err(|error| error.to_string())?;
        Ok(Self {
            root,
            shared: Arc::new(Shared {
                identity: RwLock::new(identity),
                registry: Mutex::new(registry),
                runtime: Mutex::new(HashMap::new()),
                vault,
                stop: AtomicBool::new(true),
                running: AtomicBool::new(false),
                discovering: AtomicBool::new(false),
                listen_address: Mutex::new(None),
                last_error: Mutex::new(None),
                sync_gate: Mutex::new(()),
                pairing_generation: AtomicU64::new(0),
            }),
            listener_thread: None,
            discovery_thread: None,
            pairing_threads: Vec::new(),
        })
    }

    pub fn set_device_name(&mut self, name: &str) -> Result<(), String> {
        let was_running = self.shared.running.load(Ordering::SeqCst);
        if was_running {
            self.stop();
        }
        self.shared
            .identity
            .write()
            .map_err(|_| "设备身份锁不可用".to_string())?
            .rename(&self.root, name)
            .map_err(|error| error.to_string())?;
        if was_running {
            let status = self
                .shared
                .vault
                .lock()
                .map_err(|_| "保险库状态锁不可用".to_string())?
                .status();
            self.start_if_unlocked(&status)?;
        }
        Ok(())
    }

    pub fn start_if_unlocked(&mut self, status: &VaultStatus) -> Result<(), String> {
        self.start_if_unlocked_with_discovery(status, true)
    }

    fn start_if_unlocked_with_discovery(
        &mut self,
        status: &VaultStatus,
        enable_discovery: bool,
    ) -> Result<(), String> {
        if !status.unlocked || self.shared.running.load(Ordering::SeqCst) {
            return Ok(());
        }
        self.stop();

        let (listener, port) = anytips_sync::bind_listener(0).map_err(|error| error.to_string())?;
        listener
            .set_nonblocking(true)
            .map_err(|error| error.to_string())?;
        let listen_address = format!("{}:{port}", anytips_sync::primary_local_ipv4());
        *self
            .shared
            .listen_address
            .lock()
            .map_err(|_| "同步状态锁不可用".to_string())? = Some(listen_address);
        *self
            .shared
            .last_error
            .lock()
            .map_err(|_| "同步状态锁不可用".to_string())? = None;

        self.shared.stop.store(false, Ordering::SeqCst);
        self.shared.running.store(true, Ordering::SeqCst);
        self.shared
            .discovering
            .store(enable_discovery, Ordering::SeqCst);

        let listener_shared = self.shared.clone();
        self.listener_thread = Some(thread::spawn(move || {
            run_listener(listener_shared, listener);
        }));

        if enable_discovery {
            let discovery_shared = self.shared.clone();
            self.discovery_thread = Some(thread::spawn(move || {
                run_discovery(discovery_shared, port);
            }));
        }
        Ok(())
    }

    pub fn stop(&mut self) {
        self.shared.stop.store(true, Ordering::SeqCst);
        self.shared.running.store(false, Ordering::SeqCst);
        self.shared.discovering.store(false, Ordering::SeqCst);
        self.shared
            .pairing_generation
            .fetch_add(1, Ordering::SeqCst);
        *self
            .shared
            .listen_address
            .lock()
            .unwrap_or_else(|e| e.into_inner()) = None;

        if let Some(handle) = self.listener_thread.take() {
            let _ = handle.join();
        }
        if let Some(handle) = self.discovery_thread.take() {
            let _ = handle.join();
        }
        self.pairing_threads.clear();

        if let Ok(mut runtime) = self.shared.runtime.lock() {
            for peer in runtime.values_mut() {
                if peer.state != "revoked" {
                    peer.state = "offline".to_string();
                }
            }
        }
    }

    pub fn status(&self) -> Result<SyncStatus, String> {
        let vault_epoch = self
            .shared
            .vault
            .lock()
            .map_err(|_| "保险库状态锁不可用".to_string())?
            .status()
            .epoch;
        let registry = self
            .shared
            .registry
            .lock()
            .map_err(|_| "设备注册表锁不可用".to_string())?;
        let runtime = self
            .shared
            .runtime
            .lock()
            .map_err(|_| "同步状态锁不可用".to_string())?;
        let peers = registry
            .list()
            .into_iter()
            .map(|record| {
                let state = runtime.get(&record.device_id).cloned().unwrap_or_default();
                PeerView {
                    device_id: record.device_id,
                    device_name: record.device_name,
                    address: state.address.or(record.last_address),
                    state: if record.revoked {
                        "revoked".to_string()
                    } else if state.state.is_empty() {
                        "offline".to_string()
                    } else {
                        state.state
                    },
                    paired: true,
                    last_sync_at: record.last_sync_at,
                    error: state.error,
                }
            })
            .collect();
        Ok(SyncStatus {
            running: self.shared.running.load(Ordering::SeqCst),
            discovering: self.shared.discovering.load(Ordering::SeqCst),
            listen_address: self
                .shared
                .listen_address
                .lock()
                .map_err(|_| "同步状态锁不可用".to_string())?
                .clone(),
            vault_epoch,
            peers,
            last_error: self
                .shared
                .last_error
                .lock()
                .map_err(|_| "同步状态锁不可用".to_string())?
                .clone(),
        })
    }

    pub fn create_pairing_offer(&mut self) -> Result<PairingOffer, String> {
        let unlocked = self
            .shared
            .vault
            .lock()
            .map_err(|_| "保险库状态锁不可用".to_string())?
            .status()
            .unlocked;
        if !unlocked {
            return Err("请先解锁保险库再生成配对邀请".to_string());
        }
        if !self.shared.running.load(Ordering::SeqCst) {
            return Err("同步服务尚未启动，请重新解锁保险库".to_string());
        }

        let (listener, port) = anytips_sync::bind_listener(0).map_err(|error| error.to_string())?;
        listener
            .set_nonblocking(true)
            .map_err(|error| error.to_string())?;
        let code = PairingCode::generate(DEFAULT_PAIRING_TTL);
        let code_value = code.value().to_string();
        let expires_at = system_time_ms(code.expires_at());
        let address = format!("{}:{port}", anytips_sync::primary_local_ipv4());
        let session_id = Uuid::new_v4().to_string();
        let generation = self
            .shared
            .pairing_generation
            .fetch_add(1, Ordering::SeqCst)
            .saturating_add(1);

        self.pairing_threads.retain(|handle| !handle.is_finished());
        let shared = self.shared.clone();
        self.pairing_threads.push(thread::spawn(move || {
            if let Err(error) =
                run_pairing_host(shared.clone(), listener, code, expires_at, generation)
            {
                set_last_error(&shared, error);
            }
        }));

        Ok(PairingOffer {
            session_id,
            code: code_value,
            address,
            expires_at,
            role: "host".to_string(),
        })
    }

    pub fn join_pairing_offer(
        &mut self,
        address: &str,
        code: &str,
    ) -> Result<PairingOffer, String> {
        // An already initialized device can only join while unlocked: its
        // records are merged into the host vault before the host's vault
        // replaces the local one.
        let merge_items_json = {
            let vault = self
                .shared
                .vault
                .lock()
                .map_err(|_| "保险库状态锁不可用".to_string())?;
            let status = vault.status();
            if !status.initialized {
                None
            } else if !status.unlocked {
                return Err("请先解锁本机保险库，再加入另一台电脑".to_string());
            } else {
                let items = vault
                    .export_items_for_merge()
                    .map_err(|error| error.to_string())?;
                Some(serde_json::to_string(&items).map_err(|error| error.to_string())?)
            }
        };
        let merging = merge_items_json.is_some();

        let socket = parse_socket_address(address)?;
        let pairing_code = PairingCode::from_manual(code, DEFAULT_PAIRING_TTL)
            .map_err(|_| "配对码格式无效，应为不含 0、1、I、O 的 8 位字母数字".to_string())?;
        let stream = TcpStream::connect_timeout(&socket, Duration::from_secs(8))
            .map_err(|error| format!("无法连接 {socket}：{error}"))?;
        let identity = self
            .shared
            .identity
            .read()
            .map_err(|_| "设备身份锁不可用".to_string())?;
        let mut channel = SecureChannel::connect_pairing(stream, &identity, &pairing_code)
            .map_err(|error| format!("安全握手或配对码校验失败：{error}"))?;

        let hello = PairHello {
            kind: "pair_hello".to_string(),
            device_id: identity.device_id().to_string(),
            device_name: identity.name().to_string(),
            public_key: identity.public_key_base64(),
            sync_address: None,
            merge_items_json,
        };
        drop(identity);
        let hello_bytes = serde_json::to_vec(&hello).map_err(|error| error.to_string())?;
        channel
            .send_frame(&hello_bytes)
            .map_err(|error| format!("发送配对请求失败：{error}"))?;
        let welcome_bytes = channel
            .recv_frame()
            .map_err(|error| format!("等待主机响应失败：{error}"))?;
        let welcome: PairWelcome = serde_json::from_slice(&welcome_bytes)
            .map_err(|_| "主机返回了无效的配对响应".to_string())?;
        if welcome.kind != "pair_welcome" {
            return Err("主机返回了意外的配对消息".to_string());
        }
        let host_key =
            decode_public_key(&welcome.public_key).map_err(|_| "主机公钥格式无效".to_string())?;
        if host_key != channel.peer_static_key() {
            return Err("主机身份公钥与安全通道不一致".to_string());
        }
        let db = BASE64
            .decode(welcome.db_base64.as_bytes())
            .map_err(|_| "主机发送的加密数据库编码无效".to_string())?;

        {
            let mut vault = self
                .shared
                .vault
                .lock()
                .map_err(|_| "保险库状态锁不可用".to_string())?;
            if merging {
                // The host already merged this device's records, so its vault
                // now replaces the local one.
                vault
                    .replace_with_joined_vault(&welcome.meta_json, &db)
                    .map_err(|error| error.to_string())?;
            } else {
                vault
                    .join_vault_bundle(&welcome.meta_json, &db)
                    .map_err(|error| error.to_string())?;
            }
        }

        let now = now_ms();
        let record = PeerRecord {
            device_id: welcome.device_id.clone(),
            device_name: welcome.device_name.clone(),
            public_key: host_key,
            paired_at: now,
            last_address: Some(welcome.sync_address.clone()),
            last_sync_at: None,
            revoked: false,
        };
        {
            let mut registry = self
                .shared
                .registry
                .lock()
                .map_err(|_| "设备注册表锁不可用".to_string())?;
            // Pairings made by the discarded vault no longer apply; keep only
            // the host we just joined, then register it.
            if merging {
                registry
                    .retain_only(&welcome.device_id)
                    .map_err(|error| error.to_string())?;
            }
            registry
                .upsert(record)
                .map_err(|error| error.to_string())?;
        }
        if merging {
            if let Ok(mut runtime) = self.shared.runtime.lock() {
                runtime.retain(|device_id, _| device_id == &welcome.device_id);
            }
        }
        set_runtime(
            &self.shared,
            &welcome.device_id,
            "offline",
            Some(welcome.sync_address.clone()),
            None,
        );

        Ok(PairingOffer {
            session_id: Uuid::new_v4().to_string(),
            code: pairing_code.value().to_string(),
            address: welcome.sync_address,
            expires_at: now_ms().saturating_add(300_000),
            role: "join".to_string(),
        })
    }

    /// Points a paired peer at a new `IP:port` and immediately tries to sync.
    /// The peer's listening port is re-rolled on every restart, so when mDNS
    /// discovery is unavailable the stored address goes stale; this lets the
    /// user re-enter the address shown on the other machine instead of having
    /// to reset and re-pair. The address is kept even if the attempt fails.
    pub fn update_peer_address(
        &mut self,
        device_id: &str,
        address: &str,
    ) -> Result<SyncReport, String> {
        let address = address.trim();
        parse_socket_address(address)?;
        if !self.shared.running.load(Ordering::SeqCst) {
            return Err("同步服务尚未启动，请先解锁保险库".to_string());
        }
        let record = {
            let mut registry = self
                .shared
                .registry
                .lock()
                .map_err(|_| "设备注册表锁不可用".to_string())?;
            let Some(mut record) = registry.get(device_id).cloned() else {
                return Err("找不到该已配对设备".to_string());
            };
            if record.revoked {
                return Err(
                    "该设备已被撤销，不能直接重新连接；请在对方设备清空保险库后重新配对".to_string()
                );
            }
            record.last_address = Some(address.to_string());
            registry.upsert(record.clone()).map_err(|error| error.to_string())?;
            record
        };
        if let Ok(mut runtime) = self.shared.runtime.lock() {
            let entry = runtime.entry(device_id.to_string()).or_default();
            entry.address = Some(address.to_string());
            entry.state = "discovered".to_string();
            entry.error = None;
            entry.last_attempt_at = 0;
        }
        let _gate = self
            .shared
            .sync_gate
            .lock()
            .map_err(|_| "同步任务锁不可用".to_string())?;
        match sync_with_peer(&self.shared, &record, Duration::from_secs(8)) {
            Ok(report) => Ok(report),
            Err(error) => Err(format!("地址已保存，但连接失败：{error}")),
        }
    }

    pub fn sync_now(&mut self) -> Result<Vec<SyncReport>, String> {
        let peers = self
            .shared
            .registry
            .lock()
            .map_err(|_| "设备注册表锁不可用".to_string())?
            .list()
            .into_iter()
            .filter(|peer| !peer.revoked && peer.last_address.is_some())
            .collect::<Vec<_>>();
        if peers.is_empty() {
            return Ok(Vec::new());
        }
        let _gate = self
            .shared
            .sync_gate
            .lock()
            .map_err(|_| "同步任务锁不可用".to_string())?;
        let mut reports = Vec::new();
        let mut errors = Vec::new();
        for peer in peers {
            match sync_with_peer(&self.shared, &peer, Duration::from_secs(8)) {
                Ok(report) => reports.push(report),
                Err(error) => {
                    set_runtime(
                        &self.shared,
                        &peer.device_id,
                        "offline",
                        peer.last_address.clone(),
                        Some(error.clone()),
                    );
                    errors.push(error);
                }
            }
        }
        if reports.is_empty() && !errors.is_empty() {
            let message = errors.join("；");
            set_last_error(&self.shared, message.clone());
            return Err(message);
        }
        if errors.is_empty() {
            if let Ok(mut last_error) = self.shared.last_error.lock() {
                *last_error = None;
            }
        } else {
            set_last_error(
                &self.shared,
                format!("部分设备同步失败：{}", errors.join("；")),
            );
        }
        Ok(reports)
    }

    /// Syncs every reachable peer and returns the ids that completed a fresh
    /// exchange. Used before key rotation so only up-to-date peers receive the
    /// replacement vault bundle.
    pub fn sync_reachable_peer_ids(&mut self) -> Vec<String> {
        let peers = match self.shared.registry.lock() {
            Ok(registry) => registry
                .list()
                .into_iter()
                .filter(|peer| !peer.revoked && peer.last_address.is_some())
                .collect::<Vec<_>>(),
            Err(_) => return Vec::new(),
        };
        if peers.is_empty() {
            return Vec::new();
        }
        let Ok(_gate) = self.shared.sync_gate.lock() else {
            return Vec::new();
        };
        let mut synced = Vec::new();
        for peer in peers {
            if sync_with_peer(&self.shared, &peer, Duration::from_secs(4)).is_ok() {
                synced.push(peer.device_id);
            }
        }
        synced
    }

    /// Sends a rotated vault bundle to peers that were just synced. Offline or
    /// failed peers are left untouched to avoid discarding local offline edits.
    pub fn push_rotation(
        &mut self,
        bundle: &VaultBundle,
        peer_ids: &[String],
    ) -> Result<(), String> {
        if peer_ids.is_empty() {
            return Ok(());
        }
        let _gate = self
            .shared
            .sync_gate
            .lock()
            .map_err(|_| "同步任务锁不可用".to_string())?;
        let mut failures = Vec::new();
        for device_id in peer_ids {
            let peer = self
                .shared
                .registry
                .lock()
                .map_err(|_| "设备注册表锁不可用".to_string())?
                .get(device_id)
                .cloned();
            let Some(peer) = peer.filter(|peer| !peer.revoked) else {
                continue;
            };
            let Some(address) = peer.last_address.clone() else {
                continue;
            };
            match send_rotation(&self.shared, &peer, &address, bundle) {
                Ok(_) => {
                    self.shared
                        .registry
                        .lock()
                        .map_err(|_| "设备注册表锁不可用".to_string())?
                        .mark_synced(&peer.device_id, Some(&address))
                        .map_err(|error| error.to_string())?;
                    set_rotation_cooldown(&self.shared, &peer.device_id, 60_000);
                    set_runtime(
                        &self.shared,
                        &peer.device_id,
                        "offline",
                        Some(address),
                        None,
                    );
                }
                Err(error) => {
                    let message = format!("新密钥推送失败：{error}");
                    set_runtime(
                        &self.shared,
                        &peer.device_id,
                        "offline",
                        Some(address),
                        Some(message.clone()),
                    );
                    failures.push(format!("{}：{message}", peer.device_name));
                }
            }
        }
        if !failures.is_empty() {
            set_last_error(&self.shared, failures.join("；"));
        } else if let Ok(mut last_error) = self.shared.last_error.lock() {
            *last_error = None;
        }
        Ok(())
    }

    pub fn revoke_peer(&mut self, device_id: &str) -> Result<(), String> {
        self.shared
            .registry
            .lock()
            .map_err(|_| "设备注册表锁不可用".to_string())?
            .revoke(device_id)
            .map_err(|error| error.to_string())?;
        set_runtime(&self.shared, device_id, "revoked", None, None);
        Ok(())
    }
}

impl Drop for SyncManager {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_listener(shared: Arc<Shared>, listener: TcpListener) {
    while !shared.stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                let shared = shared.clone();
                thread::spawn(move || {
                    if let Err(error) = handle_incoming_sync(&shared, stream) {
                        set_last_error(&shared, error);
                    }
                });
            }
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(80));
            }
            Err(error) => {
                set_last_error(&shared, format!("监听连接失败：{error}"));
                thread::sleep(Duration::from_millis(300));
            }
        }
    }
}

fn run_discovery(shared: Arc<Shared>, port: u16) {
    let local_device_id = match shared.identity.read() {
        Ok(identity) => identity.device_id().to_string(),
        Err(_) => {
            shared.discovering.store(false, Ordering::SeqCst);
            set_last_error(&shared, "设备身份锁不可用".to_string());
            return;
        }
    };
    let publisher = match shared.identity.read() {
        Ok(identity) => match MdnsPublisher::advertise(&identity, port) {
            Ok(publisher) => Some(publisher),
            Err(error) => {
                set_last_error(&shared, format!("mDNS 发布失败：{error}"));
                None
            }
        },
        Err(_) => {
            set_last_error(&shared, "设备身份锁不可用".to_string());
            None
        }
    };
    let browser = match MdnsBrowser::start() {
        Ok(browser) => Some(browser),
        Err(error) => {
            shared.discovering.store(false, Ordering::SeqCst);
            set_last_error(&shared, format!("mDNS 发现失败：{error}"));
            None
        }
    };

    while !shared.stop.load(Ordering::SeqCst) {
        if let Some(browser) = browser.as_ref() {
            match browser.recv_timeout(Duration::from_millis(500)) {
                Ok(Some(discovered)) => {
                    if discovered.device_id != local_device_id {
                        handle_discovered(&shared, discovered);
                    }
                }
                Ok(None) => trigger_due_syncs(&shared),
                Err(error) => {
                    set_last_error(&shared, format!("mDNS 发现错误：{error}"));
                    trigger_due_syncs(&shared);
                    thread::sleep(Duration::from_millis(500));
                }
            }
        } else {
            trigger_due_syncs(&shared);
            thread::sleep(Duration::from_millis(500));
        }
    }

    shared.discovering.store(false, Ordering::SeqCst);
    if let Some(publisher) = publisher {
        publisher.stop();
    }
    if let Some(browser) = browser {
        browser.stop();
    }
}

fn handle_discovered(shared: &Arc<Shared>, discovered: anytips_sync::DiscoveredPeer) {
    let record = {
        let Ok(mut registry) = shared.registry.lock() else {
            return;
        };
        let Some(mut record) = registry.get(&discovered.device_id).cloned() else {
            return;
        };
        if record.revoked {
            return;
        }
        record.last_address = Some(discovered.address.clone());
        if registry.upsert(record.clone()).is_err() {
            return;
        }
        record
    };

    if let Ok(mut runtime) = shared.runtime.lock() {
        let entry = runtime.entry(record.device_id.clone()).or_default();
        entry.address = Some(discovered.address.clone());
        if entry.state == "offline" {
            entry.state = "discovered".to_string();
        }
        entry.error = None;
    }
    maybe_spawn_sync(shared, record);
}

fn trigger_due_syncs(shared: &Arc<Shared>) {
    let peers = match shared.registry.lock() {
        Ok(registry) => registry
            .list()
            .into_iter()
            .filter(|peer| !peer.revoked && peer.last_address.is_some())
            .collect::<Vec<_>>(),
        Err(_) => return,
    };
    for peer in peers {
        maybe_spawn_sync(shared, peer);
    }
}

fn maybe_spawn_sync(shared: &Arc<Shared>, peer: PeerRecord) {
    let should_sync = {
        let Ok(mut runtime) = shared.runtime.lock() else {
            return;
        };
        let entry = runtime.entry(peer.device_id.clone()).or_default();
        let now = now_ms();
        if entry.state != "syncing"
            && now.saturating_sub(entry.last_attempt_at) >= AUTO_SYNC_INTERVAL_MS
        {
            entry.last_attempt_at = now;
            true
        } else {
            false
        }
    };
    if !should_sync {
        return;
    }
    let shared = shared.clone();
    thread::spawn(move || {
        let Ok(_gate) = shared.sync_gate.lock() else {
            return;
        };
        if let Err(error) = sync_with_peer(&shared, &peer, Duration::from_secs(8)) {
            set_runtime(
                &shared,
                &peer.device_id,
                "offline",
                peer.last_address.clone(),
                Some(error),
            );
        }
    });
}

fn handle_incoming_sync(shared: &Arc<Shared>, stream: TcpStream) -> Result<(), String> {
    let mut channel = {
        let identity = shared
            .identity
            .read()
            .map_err(|_| "设备身份锁不可用".to_string())?;
        SecureChannel::accept_authenticated(stream, &identity)
            .map_err(|error| format!("拒绝未认证连接：{error}"))?
    };
    let peer_key = channel.peer_static_key();
    let peer = shared
        .registry
        .lock()
        .map_err(|_| "设备注册表锁不可用".to_string())?
        .list()
        .into_iter()
        .find(|peer| peer.public_key == peer_key);
    let Some(peer) = peer else {
        return Err("已拒绝未知设备的同步连接".to_string());
    };
    if peer.revoked {
        set_runtime(shared, &peer.device_id, "revoked", None, None);
        return Err("已拒绝已撤销设备的同步连接".to_string());
    }
    set_runtime(
        shared,
        &peer.device_id,
        "syncing",
        peer.last_address.clone(),
        None,
    );

    let result = (|| -> Result<(Option<String>, bool), String> {
        let request_bytes = channel
            .recv_frame()
            .map_err(|error| format!("读取同步请求失败：{error}"))?;
        let request: SyncEnvelope =
            serde_json::from_slice(&request_bytes).map_err(|_| "同步请求格式无效".to_string())?;
        match request {
            SyncEnvelope::Sync {
                snapshot,
                listen_address,
                epoch,
                vault_id,
            } => {
                let (local_epoch, local_vault_id) = {
                    let vault = shared
                        .vault
                        .lock()
                        .map_err(|_| "保险库状态锁不可用".to_string())?;
                    let status = vault.status();
                    if !status.unlocked {
                        let message = "保险库已锁定，无法同步".to_string();
                        send_sync_error(&mut channel, &message);
                        return Err(message);
                    }
                    (status.epoch, status.vault_id)
                };
                if local_vault_id.as_deref() != Some(vault_id.as_str()) {
                    let message = "同步请求来自不同的保险库".to_string();
                    send_sync_error(&mut channel, &message);
                    return Err(message);
                }
                if local_epoch != epoch {
                    let message = format!(
                        "密钥代际不一致（本机第 {local_epoch} 代，对方第 {epoch} 代）；请重置本机后重新加入，或先让新代际设备完成密钥推送"
                    );
                    send_sync_error(&mut channel, &message);
                    return Err(message);
                }
                let snapshot = BASE64
                    .decode(snapshot.as_bytes())
                    .map_err(|_| "同步快照编码无效".to_string())?;
                let response = {
                    let mut vault = shared
                        .vault
                        .lock()
                        .map_err(|_| "保险库状态锁不可用".to_string())?;
                    vault
                        .import_snapshot(&snapshot)
                        .map_err(|error| error.to_string())?;
                    vault.export_snapshot().map_err(|error| error.to_string())?
                };
                let response = SyncEnvelope::SyncAck {
                    snapshot: BASE64.encode(response),
                    epoch: local_epoch,
                };
                channel
                    .send_frame(&serde_json::to_vec(&response).map_err(|error| error.to_string())?)
                    .map_err(|error| format!("发送同步响应失败：{error}"))?;
                Ok((listen_address, false))
            }
            SyncEnvelope::VaultRotate {
                meta_json,
                db_base64,
            } => {
                let db = match BASE64.decode(db_base64.as_bytes()) {
                    Ok(db) => db,
                    Err(_) => {
                        let message = "新代际数据库编码无效".to_string();
                        send_sync_error(&mut channel, &message);
                        return Err(message);
                    }
                };
                let unlocked = shared
                    .vault
                    .lock()
                    .map_err(|_| "保险库状态锁不可用".to_string())?
                    .status()
                    .unlocked;
                if !unlocked {
                    let message = "保险库已锁定，无法接收新密钥代际".to_string();
                    send_sync_error(&mut channel, &message);
                    return Err(message);
                }
                let replaced = {
                    let mut vault = shared
                        .vault
                        .lock()
                        .map_err(|_| "保险库状态锁不可用".to_string())?;
                    vault
                        .replace_vault_bundle(&meta_json, &db)
                        .map(|status| status.epoch)
                };
                let epoch = match replaced {
                    Ok(epoch) => epoch,
                    Err(error) => {
                        let message = format!("安装新代际保险库失败：{error}");
                        send_sync_error(&mut channel, &message);
                        return Err(message);
                    }
                };
                let ack = SyncEnvelope::VaultRotateAck { epoch };
                let _ = channel
                    .send_frame(&serde_json::to_vec(&ack).map_err(|error| error.to_string())?);
                Ok((None, true))
            }
            SyncEnvelope::Error { message } => Err(message),
            _ => Err("收到意外的同步消息".to_string()),
        }
    })();

    match result {
        Ok((_, true)) => {
            shared.stop.store(true, Ordering::SeqCst);
            shared.running.store(false, Ordering::SeqCst);
            shared.discovering.store(false, Ordering::SeqCst);
            *shared
                .listen_address
                .lock()
                .unwrap_or_else(|error| error.into_inner()) = None;
            *shared
                .last_error
                .lock()
                .unwrap_or_else(|error| error.into_inner()) = None;
            set_runtime(shared, &peer.device_id, "offline", peer.last_address, None);
            Ok(())
        }
        Ok((peer_listen_address, false)) => {
            let effective_address = peer_listen_address.or(peer.last_address.clone());
            shared
                .registry
                .lock()
                .map_err(|_| "设备注册表锁不可用".to_string())?
                .mark_synced(&peer.device_id, effective_address.as_deref())
                .map_err(|error| error.to_string())?;
            set_runtime(shared, &peer.device_id, "online", effective_address, None);
            *shared
                .last_error
                .lock()
                .unwrap_or_else(|error| error.into_inner()) = None;
            Ok(())
        }
        Err(error) => {
            set_runtime(
                shared,
                &peer.device_id,
                "offline",
                peer.last_address,
                Some(error.clone()),
            );
            Err(error)
        }
    }
}

fn sync_with_peer(
    shared: &Arc<Shared>,
    peer: &PeerRecord,
    connect_timeout: Duration,
) -> Result<SyncReport, String> {
    let address = peer
        .last_address
        .as_deref()
        .ok_or_else(|| "缺少该设备的连接地址".to_string())?;
    let socket = parse_socket_address(address)?;
    set_runtime(
        shared,
        &peer.device_id,
        "syncing",
        Some(address.to_string()),
        None,
    );

    let result = (|| -> Result<bool, String> {
        let (snapshot, epoch, vault_id) = {
            let mut vault = shared
                .vault
                .lock()
                .map_err(|_| "保险库状态锁不可用".to_string())?;
            let status = vault.status();
            if !status.unlocked {
                return Err("保险库已锁定，无法同步".to_string());
            }
            let vault_id = status
                .vault_id
                .ok_or_else(|| "本机保险库缺少标识".to_string())?;
            let snapshot = vault.export_snapshot().map_err(|error| error.to_string())?;
            (snapshot, status.epoch, vault_id)
        };
        let stream = TcpStream::connect_timeout(&socket, connect_timeout)
            .map_err(|error| format!("连接 {address} 失败：{error}"))?;
        let mut channel = {
            let identity = shared
                .identity
                .read()
                .map_err(|_| "设备身份锁不可用".to_string())?;
            SecureChannel::connect_trusted(stream, &identity, peer.public_key)
                .map_err(|error| format!("与 {} 的安全握手失败：{error}", peer.device_name))?
        };
        let outgoing = SyncEnvelope::Sync {
            snapshot: BASE64.encode(snapshot),
            listen_address: shared
                .listen_address
                .lock()
                .ok()
                .and_then(|address| address.clone()),
            epoch,
            vault_id,
        };
        channel
            .send_frame(&serde_json::to_vec(&outgoing).map_err(|error| error.to_string())?)
            .map_err(|error| format!("发送同步数据失败：{error}"))?;
        let incoming_bytes = channel
            .recv_frame()
            .map_err(|error| format!("等待同步响应失败：{error}"))?;
        let incoming: SyncEnvelope =
            serde_json::from_slice(&incoming_bytes).map_err(|_| "同步响应格式无效".to_string())?;
        match incoming {
            SyncEnvelope::SyncAck {
                snapshot,
                epoch: remote_epoch,
            } => {
                if remote_epoch != epoch {
                    return Err(format!(
                        "密钥代际不一致（本机第 {epoch} 代，对方第 {remote_epoch} 代）"
                    ));
                }
                let snapshot = BASE64
                    .decode(snapshot.as_bytes())
                    .map_err(|_| "同步响应快照编码无效".to_string())?;
                let mut vault = shared
                    .vault
                    .lock()
                    .map_err(|_| "保险库状态锁不可用".to_string())?;
                vault
                    .import_snapshot(&snapshot)
                    .map_err(|error| error.to_string())?;
                Ok(false)
            }
            SyncEnvelope::VaultRotate {
                meta_json,
                db_base64,
            } => {
                let db = BASE64
                    .decode(db_base64.as_bytes())
                    .map_err(|_| "新代际数据库编码无效".to_string())?;
                let mut vault = shared
                    .vault
                    .lock()
                    .map_err(|_| "保险库状态锁不可用".to_string())?;
                vault
                    .replace_vault_bundle(&meta_json, &db)
                    .map_err(|error| format!("安装新代际保险库失败：{error}"))?;
                Ok(true)
            }
            SyncEnvelope::Error { message } => Err(message),
            _ => Err("收到意外的同步响应".to_string()),
        }
    })();

    match result {
        Ok(rotated) => {
            if rotated {
                shared.stop.store(true, Ordering::SeqCst);
                shared.running.store(false, Ordering::SeqCst);
                shared.discovering.store(false, Ordering::SeqCst);
                *shared
                    .listen_address
                    .lock()
                    .unwrap_or_else(|error| error.into_inner()) = None;
                set_runtime(
                    shared,
                    &peer.device_id,
                    "offline",
                    Some(address.to_string()),
                    None,
                );
            } else {
                shared
                    .registry
                    .lock()
                    .map_err(|_| "设备注册表锁不可用".to_string())?
                    .mark_synced(&peer.device_id, Some(address))
                    .map_err(|error| error.to_string())?;
                set_runtime(
                    shared,
                    &peer.device_id,
                    "online",
                    Some(address.to_string()),
                    None,
                );
            }
            Ok(SyncReport {
                peer_id: peer.device_id.clone(),
                sent_changes: if rotated { 0 } else { 1 },
                received_changes: 1,
                finished_at: now_ms(),
            })
        }
        Err(error) => {
            set_runtime(
                shared,
                &peer.device_id,
                "offline",
                Some(address.to_string()),
                Some(error.clone()),
            );
            Err(error)
        }
    }
}

fn run_pairing_host(
    shared: Arc<Shared>,
    listener: TcpListener,
    code: PairingCode,
    expires_at: u64,
    generation: u64,
) -> Result<(), String> {
    while !shared.stop.load(Ordering::SeqCst)
        && shared.pairing_generation.load(Ordering::SeqCst) == generation
        && now_ms() < expires_at
        && !code.is_expired()
    {
        match listener.accept() {
            Ok((stream, _)) => return complete_pairing_host(&shared, stream, &code),
            Err(error) if error.kind() == ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(80));
            }
            Err(error) => return Err(format!("配对监听失败：{error}")),
        }
    }
    Ok(())
}

fn complete_pairing_host(
    shared: &Arc<Shared>,
    stream: TcpStream,
    code: &PairingCode,
) -> Result<(), String> {
    let mut channel = {
        let identity = shared
            .identity
            .read()
            .map_err(|_| "设备身份锁不可用".to_string())?;
        SecureChannel::accept_pairing(stream, &identity, code)
            .map_err(|error| format!("配对安全握手失败：{error}"))?
    };
    let hello_bytes = channel
        .recv_frame()
        .map_err(|error| format!("读取新设备信息失败：{error}"))?;
    let hello: PairHello =
        serde_json::from_slice(&hello_bytes).map_err(|_| "新设备请求格式无效".to_string())?;
    if hello.kind != "pair_hello" {
        return Err("新设备发送了意外的配对消息".to_string());
    }
    let claimed_key =
        decode_public_key(&hello.public_key).map_err(|_| "新设备公钥格式无效".to_string())?;
    if claimed_key != channel.peer_static_key() {
        return Err("新设备身份公钥与安全通道不一致".to_string());
    }

    // A joining device that already has its own vault sends its records first;
    // they are merged here, before the bundle is exported below, so the vault
    // handed back already contains them.
    if let Some(merge_items_json) = hello.merge_items_json.as_deref() {
        let items: Vec<StoredItem> = serde_json::from_str(merge_items_json)
            .map_err(|_| "新设备发送的合并数据格式无效".to_string())?;
        let mut vault = shared
            .vault
            .lock()
            .map_err(|_| "保险库状态锁不可用".to_string())?;
        vault
            .merge_external_items(items)
            .map_err(|error| format!("合并新设备记录失败：{error}"))?;
    }

    let now = now_ms();
    let record = PeerRecord {
        device_id: hello.device_id.clone(),
        device_name: hello.device_name.clone(),
        public_key: claimed_key,
        paired_at: now,
        last_address: hello.sync_address.clone(),
        last_sync_at: None,
        revoked: false,
    };
    shared
        .registry
        .lock()
        .map_err(|_| "设备注册表锁不可用".to_string())?
        .upsert(record)
        .map_err(|error| error.to_string())?;
    set_runtime(
        shared,
        &hello.device_id,
        "offline",
        hello.sync_address.clone(),
        None,
    );

    let bundle = shared
        .vault
        .lock()
        .map_err(|_| "保险库状态锁不可用".to_string())?
        .export_vault_bundle()
        .map_err(|error| format!("导出配对保险库失败：{error}"))?;
    let sync_address = shared
        .listen_address
        .lock()
        .map_err(|_| "同步状态锁不可用".to_string())?
        .clone()
        .ok_or_else(|| "同步监听地址不可用".to_string())?;
    let (local_device_id, local_device_name, local_public_key) = {
        let identity = shared
            .identity
            .read()
            .map_err(|_| "设备身份锁不可用".to_string())?;
        (
            identity.device_id().to_string(),
            identity.name().to_string(),
            identity.public_key_base64(),
        )
    };
    let welcome = PairWelcome {
        kind: "pair_welcome".to_string(),
        device_id: local_device_id,
        device_name: local_device_name,
        public_key: local_public_key,
        sync_address,
        meta_json: bundle.meta_json,
        db_base64: BASE64.encode(bundle.db),
    };
    channel
        .send_frame(&serde_json::to_vec(&welcome).map_err(|error| error.to_string())?)
        .map_err(|error| format!("发送配对保险库失败：{error}"))?;
    Ok(())
}

fn parse_socket_address(input: &str) -> Result<SocketAddr, String> {
    let trimmed = input.trim();
    let cleaned = trimmed
        .strip_prefix("http://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .unwrap_or(trimmed)
        .trim_end_matches('/');
    cleaned
        .parse::<SocketAddr>()
        .map_err(|_| "地址格式应为 `IP:端口`，例如 192.168.1.20:48765".to_string())
}

fn set_runtime(
    shared: &Arc<Shared>,
    device_id: &str,
    state: &str,
    address: Option<String>,
    error: Option<String>,
) {
    if let Ok(mut runtime) = shared.runtime.lock() {
        let entry = runtime.entry(device_id.to_string()).or_default();
        entry.state = state.to_string();
        if address.is_some() {
            entry.address = address;
        }
        entry.error = error;
    }
}

fn set_last_error(shared: &Arc<Shared>, message: String) {
    if let Ok(mut error) = shared.last_error.lock() {
        *error = Some(message);
    }
}

fn now_ms() -> u64 {
    system_time_ms(SystemTime::now())
}

fn system_time_ms(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

fn set_rotation_cooldown(shared: &Arc<Shared>, device_id: &str, delay_ms: u64) {
    if let Ok(mut runtime) = shared.runtime.lock() {
        let entry = runtime.entry(device_id.to_string()).or_default();
        entry.last_attempt_at = now_ms().saturating_add(delay_ms);
    }
}

fn send_rotation(
    shared: &Arc<Shared>,
    peer: &PeerRecord,
    address: &str,
    bundle: &VaultBundle,
) -> Result<u64, String> {
    let socket = parse_socket_address(address)?;
    let stream = TcpStream::connect_timeout(&socket, Duration::from_secs(8))
        .map_err(|error| format!("连接 {address} 失败：{error}"))?;
    let mut channel = {
        let identity = shared
            .identity
            .read()
            .map_err(|_| "设备身份锁不可用".to_string())?;
        SecureChannel::connect_trusted(stream, &identity, peer.public_key)
            .map_err(|error| format!("与 {} 的安全握手失败：{error}", peer.device_name))?
    };
    let outgoing = SyncEnvelope::VaultRotate {
        meta_json: bundle.meta_json.clone(),
        db_base64: BASE64.encode(&bundle.db),
    };
    channel
        .send_frame(&serde_json::to_vec(&outgoing).map_err(|error| error.to_string())?)
        .map_err(|error| format!("发送新代际数据失败：{error}"))?;
    let incoming_bytes = channel
        .recv_frame()
        .map_err(|error| format!("等待新代际确认失败：{error}"))?;
    let incoming: SyncEnvelope =
        serde_json::from_slice(&incoming_bytes).map_err(|_| "新代际确认格式无效".to_string())?;
    match incoming {
        SyncEnvelope::VaultRotateAck { epoch } => Ok(epoch),
        SyncEnvelope::Error { message } => Err(message),
        _ => Err("收到意外的新代际确认".to_string()),
    }
}

fn send_sync_error(channel: &mut SecureChannel, message: &str) {
    let Ok(payload) = serde_json::to_vec(&SyncEnvelope::Error {
        message: message.to_string(),
    }) else {
        return;
    };
    let _ = channel.send_frame(&payload);
}

#[cfg(test)]
mod tests {
    use anytips_core::{ItemInput, ItemType};
    use tempfile::tempdir;

    use super::*;

    const PASSWORD: &str = "correct horse battery staple";
    const GUEST_PASSWORD: &str = "guest master password";

    fn item(title: &str, body: &str) -> ItemInput {
        ItemInput {
            item_type: ItemType::Note,
            title: title.to_string(),
            body: body.to_string(),
            tags: vec!["同步".to_string()],
            pinned: false,
            fields: Vec::new(),
        }
    }

    fn titles(vault: &Arc<Mutex<VaultService>>) -> Vec<String> {
        vault
            .lock()
            .unwrap()
            .list_items()
            .unwrap()
            .into_iter()
            .map(|entry| entry.title)
            .collect()
    }

    fn make_device(root: PathBuf, name: &str) -> (Arc<Mutex<VaultService>>, SyncManager) {
        let vault = VaultService::new(root.clone()).expect("create vault");
        let vault = Arc::new(Mutex::new(vault));
        let sync = SyncManager::new(root, vault.clone(), name).expect("create sync manager");
        (vault, sync)
    }

    #[test]
    fn paired_devices_join_sync_bidirectionally_and_reject_revoked_peer() {
        let host_dir = tempdir().unwrap();
        let guest_dir = tempdir().unwrap();

        let (host_vault, mut host_sync) = make_device(host_dir.path().to_path_buf(), "Host");
        let host_status = host_vault
            .lock()
            .unwrap()
            .initialize(PASSWORD, "Host")
            .unwrap();
        host_vault
            .lock()
            .unwrap()
            .create_item(item("主机记录", "host-only"))
            .unwrap();
        host_sync
            .start_if_unlocked_with_discovery(&host_status, false)
            .unwrap();
        let host_offer = host_sync.create_pairing_offer().unwrap();

        let (guest_vault, mut guest_sync) = make_device(guest_dir.path().to_path_buf(), "Guest");
        let guest_device_id = guest_vault.lock().unwrap().device_id().to_string();
        guest_sync
            .join_pairing_offer(&host_offer.address, &host_offer.code)
            .unwrap();

        let joined = guest_vault.lock().unwrap().status();
        assert!(joined.initialized);
        assert!(!joined.unlocked);
        assert_eq!(guest_vault.lock().unwrap().device_id(), guest_device_id);

        let guest_status = guest_vault.lock().unwrap().unlock(PASSWORD).unwrap();
        guest_sync
            .start_if_unlocked_with_discovery(&guest_status, false)
            .unwrap();

        guest_sync.sync_now().unwrap();
        let guest_titles = guest_vault
            .lock()
            .unwrap()
            .list_items()
            .unwrap()
            .into_iter()
            .map(|item| item.title)
            .collect::<Vec<_>>();
        assert!(guest_titles.contains(&"主机记录".to_string()));

        guest_vault
            .lock()
            .unwrap()
            .create_item(item("笔记本记录", "guest-only"))
            .unwrap();
        guest_sync.sync_now().unwrap();

        let host_titles = host_vault
            .lock()
            .unwrap()
            .list_items()
            .unwrap()
            .into_iter()
            .map(|item| item.title)
            .collect::<Vec<_>>();
        assert!(host_titles.contains(&"笔记本记录".to_string()));

        let guest_peer_id = host_sync
            .status()
            .unwrap()
            .peers
            .into_iter()
            .find(|peer| peer.state != "revoked")
            .expect("paired guest should be registered on host")
            .device_id;
        host_sync.revoke_peer(&guest_peer_id).unwrap();
        guest_vault
            .lock()
            .unwrap()
            .create_item(item("撤销后记录", "must-not-sync"))
            .unwrap();
        assert!(guest_sync.sync_now().is_err());

        let host_titles = host_vault
            .lock()
            .unwrap()
            .list_items()
            .unwrap()
            .into_iter()
            .map(|item| item.title)
            .collect::<Vec<_>>();
        assert!(!host_titles.contains(&"撤销后记录".to_string()));
        assert!(
            host_sync
                .status()
                .unwrap()
                .peers
                .iter()
                .any(|peer| peer.device_id == guest_peer_id && peer.state == "revoked")
        );

        guest_sync.stop();
        host_sync.stop();
    }

    #[test]
    fn rotated_bundle_locks_peer_and_sync_resumes_after_new_password() {
        let host_dir = tempdir().unwrap();
        let guest_dir = tempdir().unwrap();

        let (host_vault, mut host_sync) = make_device(host_dir.path().to_path_buf(), "Host");
        let host_status = host_vault
            .lock()
            .unwrap()
            .initialize(PASSWORD, "Host")
            .unwrap();
        host_sync
            .start_if_unlocked_with_discovery(&host_status, false)
            .unwrap();
        let host_offer = host_sync.create_pairing_offer().unwrap();

        let (guest_vault, mut guest_sync) = make_device(guest_dir.path().to_path_buf(), "Guest");
        guest_sync
            .join_pairing_offer(&host_offer.address, &host_offer.code)
            .unwrap();
        let guest_status = guest_vault.lock().unwrap().unlock(PASSWORD).unwrap();
        guest_sync
            .start_if_unlocked_with_discovery(&guest_status, false)
            .unwrap();
        guest_sync.sync_now().unwrap();

        host_vault
            .lock()
            .unwrap()
            .compact_and_rotate(PASSWORD)
            .unwrap();
        let bundle = host_vault.lock().unwrap().export_vault_bundle().unwrap();
        let guest_peer_id = host_sync
            .status()
            .unwrap()
            .peers
            .into_iter()
            .find(|peer| peer.state != "revoked")
            .expect("paired guest should be registered on host")
            .device_id;
        host_sync
            .push_rotation(&bundle, std::slice::from_ref(&guest_peer_id))
            .unwrap();

        let rotated = guest_vault.lock().unwrap().status();
        assert!(rotated.initialized);
        assert!(!rotated.unlocked);
        assert_eq!(rotated.epoch, 2);
        assert!(!guest_sync.status().unwrap().running);

        let unlocked = guest_vault.lock().unwrap().unlock(PASSWORD).unwrap();
        guest_sync
            .start_if_unlocked_with_discovery(&unlocked, false)
            .unwrap();
        guest_vault
            .lock()
            .unwrap()
            .create_item(item("轮换后记录", "post-rotation"))
            .unwrap();
        guest_sync.sync_now().unwrap();

        let host_titles = host_vault
            .lock()
            .unwrap()
            .list_items()
            .unwrap()
            .into_iter()
            .map(|item| item.title)
            .collect::<Vec<_>>();
        assert!(host_titles.contains(&"轮换后记录".to_string()));

        guest_sync.stop();
        host_sync.stop();
    }

    #[test]
    fn unlocked_device_merges_its_records_into_the_host_vault() {
        let host_dir = tempdir().unwrap();
        let guest_dir = tempdir().unwrap();

        let (host_vault, mut host_sync) = make_device(host_dir.path().to_path_buf(), "Host");
        let host_status = host_vault
            .lock()
            .unwrap()
            .initialize(PASSWORD, "Host")
            .unwrap();
        host_vault
            .lock()
            .unwrap()
            .create_item(item("主机记录", "host-only"))
            .unwrap();
        host_sync
            .start_if_unlocked_with_discovery(&host_status, false)
            .unwrap();
        let host_offer = host_sync.create_pairing_offer().unwrap();
        let host_peer_id = host_sync
            .shared
            .identity
            .read()
            .unwrap()
            .device_id()
            .to_string();
        let host_vault_id = host_vault.lock().unwrap().status().vault_id;

        // The guest already runs its own vault with its own records.
        let (guest_vault, mut guest_sync) = make_device(guest_dir.path().to_path_buf(), "Guest");
        guest_vault
            .lock()
            .unwrap()
            .initialize(GUEST_PASSWORD, "Guest")
            .unwrap();
        let guest_device_id = guest_vault.lock().unwrap().device_id().to_string();
        guest_vault
            .lock()
            .unwrap()
            .create_item(item("本机记录", "guest-only"))
            .unwrap();
        // A pairing made by the vault that is about to be replaced.
        guest_sync
            .shared
            .registry
            .lock()
            .unwrap()
            .upsert(PeerRecord {
                device_id: "dev-old-peer".to_string(),
                device_name: "旧电脑".to_string(),
                public_key: [7u8; 32],
                paired_at: 1,
                last_address: None,
                last_sync_at: None,
                revoked: false,
            })
            .unwrap();
        set_runtime(&guest_sync.shared, "dev-old-peer", "offline", None, None);

        // A locked vault cannot be merged, so joining is refused up front.
        guest_vault.lock().unwrap().lock().unwrap();
        let locked_error = guest_sync
            .join_pairing_offer(&host_offer.address, &host_offer.code)
            .unwrap_err();
        assert!(
            locked_error.contains("请先解锁本机保险库"),
            "unexpected error: {locked_error}"
        );
        guest_vault.lock().unwrap().unlock(GUEST_PASSWORD).unwrap();

        guest_sync
            .join_pairing_offer(&host_offer.address, &host_offer.code)
            .unwrap();

        // The host merged the guest records before exporting its vault.
        let host_titles = titles(&host_vault);
        assert!(host_titles.contains(&"主机记录".to_string()));
        assert!(host_titles.contains(&"本机记录".to_string()));

        // The guest switched to the host vault and is locked again.
        let joined = guest_vault.lock().unwrap().status();
        assert!(joined.initialized);
        assert!(!joined.unlocked);
        assert_eq!(joined.vault_id, host_vault_id);
        assert_eq!(guest_vault.lock().unwrap().device_id(), guest_device_id);
        assert!(guest_vault.lock().unwrap().unlock(GUEST_PASSWORD).is_err());

        // Pairings of the discarded vault are gone; only the host remains.
        let peers = guest_sync.status().unwrap().peers;
        assert_eq!(peers.len(), 1);
        assert_eq!(peers[0].device_id, host_peer_id);
        assert!(!guest_sync
            .shared
            .runtime
            .lock()
            .unwrap()
            .contains_key("dev-old-peer"));

        let guest_status = guest_vault.lock().unwrap().unlock(PASSWORD).unwrap();
        guest_sync
            .start_if_unlocked_with_discovery(&guest_status, false)
            .unwrap();
        let guest_titles = titles(&guest_vault);
        assert_eq!(guest_titles.len(), 2);
        assert!(guest_titles.contains(&"主机记录".to_string()));
        assert!(guest_titles.contains(&"本机记录".to_string()));

        // Both sides keep syncing in both directions after the merge.
        guest_vault
            .lock()
            .unwrap()
            .create_item(item("加入后记录", "after-join"))
            .unwrap();
        guest_sync.sync_now().unwrap();
        assert!(titles(&host_vault).contains(&"加入后记录".to_string()));

        host_vault
            .lock()
            .unwrap()
            .create_item(item("主机新记录", "host-after"))
            .unwrap();
        guest_sync.sync_now().unwrap();
        let guest_titles = titles(&guest_vault);
        assert!(guest_titles.contains(&"主机新记录".to_string()));
        assert!(guest_titles.contains(&"主机记录".to_string()));
        assert!(guest_titles.contains(&"本机记录".to_string()));

        guest_sync.stop();
        host_sync.stop();
    }

    #[test]
    fn manual_address_update_reconnects_after_host_restart() {
        let host_dir = tempdir().unwrap();
        let guest_dir = tempdir().unwrap();

        let (host_vault, mut host_sync) = make_device(host_dir.path().to_path_buf(), "Host");
        let host_status = host_vault
            .lock()
            .unwrap()
            .initialize(PASSWORD, "Host")
            .unwrap();
        host_sync
            .start_if_unlocked_with_discovery(&host_status, false)
            .unwrap();
        let host_offer = host_sync.create_pairing_offer().unwrap();

        let (guest_vault, mut guest_sync) = make_device(guest_dir.path().to_path_buf(), "Guest");
        guest_sync
            .join_pairing_offer(&host_offer.address, &host_offer.code)
            .unwrap();
        let guest_status = guest_vault.lock().unwrap().unlock(PASSWORD).unwrap();
        guest_sync
            .start_if_unlocked_with_discovery(&guest_status, false)
            .unwrap();
        guest_sync.sync_now().unwrap();

        let host_peer_id = guest_sync
            .status()
            .unwrap()
            .peers
            .into_iter()
            .next()
            .expect("paired host is registered on the guest")
            .device_id;

        // The host restarts on a fresh listening port while mDNS discovery is
        // off, so the address saved by the guest no longer reaches it.
        host_sync.stop();
        host_sync
            .start_if_unlocked_with_discovery(&host_status, false)
            .unwrap();
        let new_address = host_sync
            .status()
            .unwrap()
            .listen_address
            .expect("restarted host listens on an address");
        assert!(guest_sync.sync_now().is_err());

        // Malformed input is rejected before anything is changed.
        let invalid = guest_sync
            .update_peer_address(&host_peer_id, "not-an-address")
            .unwrap_err();
        assert!(invalid.contains("IP:端口"));

        // Re-entering the address shown by the host restores the connection and
        // pulls the host's latest records.
        host_vault
            .lock()
            .unwrap()
            .create_item(item("重连后记录", "after-reconnect"))
            .unwrap();
        guest_sync
            .update_peer_address(&host_peer_id, &new_address)
            .unwrap();
        let guest_titles = guest_vault
            .lock()
            .unwrap()
            .list_items()
            .unwrap()
            .into_iter()
            .map(|item| item.title)
            .collect::<Vec<_>>();
        assert!(guest_titles.contains(&"重连后记录".to_string()));
        let peer = guest_sync
            .status()
            .unwrap()
            .peers
            .into_iter()
            .find(|peer| peer.device_id == host_peer_id)
            .unwrap();
        assert_eq!(peer.state, "online");
        assert_eq!(peer.address.as_deref(), Some(new_address.as_str()));

        // A failed attempt still remembers the address the user entered.
        let unreachable = guest_sync
            .update_peer_address(&host_peer_id, "127.0.0.1:1")
            .unwrap_err();
        assert!(unreachable.contains("地址已保存"));
        let stored = guest_sync
            .status()
            .unwrap()
            .peers
            .into_iter()
            .find(|peer| peer.device_id == host_peer_id)
            .unwrap();
        assert_eq!(stored.address.as_deref(), Some("127.0.0.1:1"));

        // Revoked and unknown devices cannot be reconnected this way.
        guest_sync.revoke_peer(&host_peer_id).unwrap();
        let revoked = guest_sync
            .update_peer_address(&host_peer_id, &new_address)
            .unwrap_err();
        assert!(revoked.contains("撤销"));
        assert!(guest_sync.update_peer_address("missing-peer", &new_address).is_err());

        guest_sync.stop();
        host_sync.stop();
    }
}
