use std::{
    collections::HashMap,
    net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener, UdpSocket},
    time::{Duration, Instant},
};

use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use serde::{Deserialize, Serialize};

use crate::{
    error::{Result, SyncError},
    identity::DeviceIdentity,
};

pub const SERVICE_TYPE: &str = "_anytips._tcp.local.";
pub const PROTOCOL_VERSION: &str = "1";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct DiscoveredPeer {
    pub device_id: String,
    pub device_name: String,
    pub address: String,
    pub port: u16,
}

/// Publishes the local AnyTips service using mDNS.
///
/// TXT records contain only protocol version, device id, and display name.
/// Vault names, record counts, and content are never advertised.
pub struct MdnsPublisher {
    daemon: ServiceDaemon,
    fullname: String,
    address: String,
}

impl MdnsPublisher {
    pub fn advertise(identity: &DeviceIdentity, port: u16) -> Result<Self> {
        let mut addresses = local_ipv4_candidates();
        if addresses.is_empty() {
            addresses.push(Ipv4Addr::LOCALHOST);
        }
        Self::advertise_on(identity, port, &addresses)
    }

    pub fn advertise_on(
        identity: &DeviceIdentity,
        port: u16,
        addresses: &[Ipv4Addr],
    ) -> Result<Self> {
        if port == 0 {
            return Err(SyncError::InvalidInput(
                "mDNS service port must not be zero".to_owned(),
            ));
        }
        let daemon = ServiceDaemon::new().map_err(|error| SyncError::Mdns(error.to_string()))?;
        let id_suffix = identity
            .device_id()
            .chars()
            .filter(|character| character.is_ascii_alphanumeric())
            .take(12)
            .collect::<String>();
        let instance = format!("anytips-{id_suffix}");
        let host = format!("{instance}.local.");
        let advertised_addresses: Vec<Ipv4Addr> = if addresses.is_empty() {
            vec![primary_local_ipv4()]
        } else {
            addresses.to_vec()
        };
        let display_name = truncate_utf8(identity.name(), 180);
        let properties = vec![
            ("ver", PROTOCOL_VERSION.to_owned()),
            ("id", identity.device_id().to_owned()),
            ("name", display_name.to_owned()),
        ];
        let service = ServiceInfo::new(
            SERVICE_TYPE,
            &instance,
            &host,
            advertised_addresses
                .iter()
                .map(ToString::to_string)
                .collect::<Vec<_>>()
                .join(",")
                .as_str(),
            port,
            properties.as_slice(),
        )
        .map_err(|error| SyncError::Mdns(error.to_string()))?;
        let fullname = service.get_fullname().to_owned();
        let address =
            SocketAddr::new(std::net::IpAddr::V4(advertised_addresses[0]), port).to_string();
        daemon
            .register(service)
            .map_err(|error| SyncError::Mdns(error.to_string()))?;
        Ok(Self {
            daemon,
            fullname,
            address,
        })
    }

    pub fn fullname(&self) -> &str {
        &self.fullname
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    pub fn stop(&self) {
        let _ = self.daemon.unregister(&self.fullname);
        let _ = self.daemon.shutdown();
    }
}

impl Drop for MdnsPublisher {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Blocking mDNS browser for AnyTips peers.
pub struct MdnsBrowser {
    daemon: ServiceDaemon,
    receiver: mdns_sd::Receiver<ServiceEvent>,
}

impl MdnsBrowser {
    pub fn start() -> Result<Self> {
        let daemon = ServiceDaemon::new().map_err(|error| SyncError::Mdns(error.to_string()))?;
        let receiver = daemon
            .browse(SERVICE_TYPE)
            .map_err(|error| SyncError::Mdns(error.to_string()))?;
        Ok(Self { daemon, receiver })
    }

    /// Waits up to `timeout` for a resolved AnyTips peer.
    ///
    /// Other mDNS events are ignored. `Ok(None)` means the timeout elapsed.
    pub fn recv_timeout(&self, timeout: Duration) -> Result<Option<DiscoveredPeer>> {
        let deadline = Instant::now() + timeout;
        loop {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if remaining.is_zero() {
                return Ok(None);
            }
            match self.receiver.recv_timeout(remaining) {
                Ok(ServiceEvent::ServiceResolved(service)) => {
                    if let Some(peer) = peer_from_resolved(&service) {
                        return Ok(Some(peer));
                    }
                }
                Ok(_) => continue,
                Err(_) => return Ok(None),
            }
        }
    }

    pub fn stop(&self) {
        let _ = self.daemon.shutdown();
    }
}

impl Drop for MdnsBrowser {
    fn drop(&mut self) {
        self.stop();
    }
}

fn peer_from_resolved(service: &mdns_sd::ResolvedService) -> Option<DiscoveredPeer> {
    if service.get_property_val_str("ver") != Some(PROTOCOL_VERSION) {
        return None;
    }
    let device_id = service.get_property_val_str("id")?.to_owned();
    let device_name = service
        .get_property_val_str("name")
        .unwrap_or("AnyTips 设备")
        .to_owned();
    let port = service.get_port();
    if port == 0 {
        return None;
    }
    let ip = service
        .get_addresses_v4()
        .into_iter()
        .min_by_key(|address| address_preference(*address))?;
    Some(DiscoveredPeer {
        device_id,
        device_name,
        address: SocketAddr::new(IpAddr::V4(ip), port).to_string(),
        port,
    })
}

fn address_preference(address: Ipv4Addr) -> u8 {
    if address.is_private() {
        0
    } else if address.is_loopback() {
        2
    } else {
        1
    }
}

/// Returns the preferred non-loopback IPv4 address, with a loopback fallback.
pub fn primary_local_ipv4() -> Ipv4Addr {
    local_ipv4_candidates()
        .into_iter()
        .next()
        .unwrap_or(Ipv4Addr::LOCALHOST)
}

fn local_ipv4_candidates() -> Vec<Ipv4Addr> {
    let mut candidates = Vec::new();
    if let Ok(interfaces) = if_addrs::get_if_addrs() {
        for interface in interfaces {
            if !interface.is_oper_up() || interface.is_p2p() {
                continue;
            }
            if let IpAddr::V4(address) = interface.ip() {
                if is_usable_lan_ipv4(address) && !candidates.contains(&address) {
                    candidates.push(address);
                }
            }
        }
    }

    const ROUTE_PROBES: [&str; 4] = ["192.168.0.1:9", "10.0.0.1:9", "172.16.0.1:9", "8.8.8.8:9"];
    for target in ROUTE_PROBES {
        let Ok(socket) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) else {
            continue;
        };
        if socket.connect(target).is_err() {
            continue;
        }
        if let Ok(local) = socket.local_addr() {
            if let IpAddr::V4(address) = local.ip() {
                if is_usable_lan_ipv4(address) && !candidates.contains(&address) {
                    candidates.push(address);
                }
            }
        }
    }
    candidates.sort_by_key(|address| (lan_address_rank(*address), *address));
    candidates
}

fn is_usable_lan_ipv4(address: Ipv4Addr) -> bool {
    let octets = address.octets();
    !address.is_unspecified()
        && !address.is_loopback()
        && !address.is_link_local()
        && !address.is_multicast()
        && octets != [255, 255, 255, 255]
        && !(octets[0] == 198 && (octets[1] & 0xfe) == 18)
}

fn lan_address_rank(address: Ipv4Addr) -> u8 {
    let octets = address.octets();
    if octets[0] == 192 && octets[1] == 168 {
        0
    } else if octets[0] == 172 && (16..=31).contains(&octets[1]) {
        1
    } else if octets[0] == 10 {
        2
    } else if octets[0] == 100 && (64..=127).contains(&octets[1]) {
        3
    } else {
        4
    }
}

/// Binds the AnyTips listener on all IPv4 interfaces and a random port.
pub fn bind_listener(port: u16) -> Result<(TcpListener, u16)> {
    let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, port))?;
    let bound_port = listener.local_addr()?.port();
    Ok((listener, bound_port))
}

pub fn txt_preview(identity: &DeviceIdentity, port: u16) -> HashMap<String, String> {
    HashMap::from([
        ("ver".to_owned(), PROTOCOL_VERSION.to_owned()),
        ("id".to_owned(), identity.device_id().to_owned()),
        (
            "name".to_owned(),
            truncate_utf8(identity.name(), 180).to_owned(),
        ),
        ("port".to_owned(), port.to_string()),
    ])
}

fn truncate_utf8(input: &str, maximum_bytes: usize) -> &str {
    if input.len() <= maximum_bytes {
        return input;
    }
    let mut boundary = maximum_bytes;
    while !input.is_char_boundary(boundary) {
        boundary -= 1;
    }
    &input[..boundary]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_addresses_are_preferred() {
        assert_eq!(address_preference("192.168.1.7".parse().unwrap()), 0);
        assert_eq!(address_preference("8.8.8.8".parse().unwrap()), 1);
        assert_eq!(address_preference("127.0.0.1".parse().unwrap()), 2);
    }

    #[test]
    fn benchmark_and_point_to_point_ranges_are_not_lan_candidates() {
        assert!(!is_usable_lan_ipv4("198.18.0.1".parse().unwrap()));
        assert!(!is_usable_lan_ipv4("169.254.10.20".parse().unwrap()));
        assert!(!is_usable_lan_ipv4("127.0.0.1".parse().unwrap()));
        assert!(is_usable_lan_ipv4("192.168.1.20".parse().unwrap()));
        assert!(is_usable_lan_ipv4("10.15.11.2".parse().unwrap()));
    }

    #[test]
    fn txt_preview_has_no_content_fields() {
        let identity = DeviceIdentity::from_secret_bytes("device-a", "My laptop", [1; 32]).unwrap();
        let properties = txt_preview(&identity, 4242);
        assert_eq!(properties.get("ver").map(String::as_str), Some("1"));
        assert_eq!(properties.get("id").map(String::as_str), Some("device-a"));
        assert!(!properties.contains_key("vault"));
        assert!(!properties.contains_key("content"));
    }

    #[test]
    fn utf8_truncation_preserves_character_boundaries() {
        let value = "任意提示AnyTips";
        let truncated = truncate_utf8(value, 10);
        assert!(truncated.is_char_boundary(truncated.len()));
        assert!(value.starts_with(truncated));
        assert!(truncated.len() <= 10);
    }

    #[test]
    fn listener_selects_a_nonzero_port() {
        let (_listener, port) = bind_listener(0).unwrap();
        assert_ne!(port, 0);
    }
}
