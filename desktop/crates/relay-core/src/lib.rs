//! Shared building blocks for the Relay desktop agent: the wire protocol,
//! framing, UDP crypto, the TLS identity and the pairing store.

pub mod frame;
pub mod identity;
pub mod pairing;
pub mod proto;
pub mod udp_crypto;
pub mod update;

/// Wire protocol version; bumped only on incompatible changes.
pub const PROTOCOL_VERSION: u32 = 1;

/// mDNS service type the agent advertises.
pub const MDNS_SERVICE_TYPE: &str = "_relayrc._tcp.local.";

/// Preferred TCP/UDP port; the agent falls back to an ephemeral port if busy.
pub const DEFAULT_PORT: u16 = 47820;

/// Directory holding the identity and paired devices.
pub fn config_dir() -> std::path::PathBuf {
    directories::ProjectDirs::from("dev", "relay", "Relay")
        .map(|d| d.config_dir().to_path_buf())
        .unwrap_or_else(|| std::env::temp_dir().join("relay"))
}
