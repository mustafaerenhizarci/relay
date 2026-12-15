//! mDNS advertisement so phones find the agent without typing an address.

use anyhow::Result;
use mdns_sd::{ServiceDaemon, ServiceInfo};
use relay_core::{MDNS_SERVICE_TYPE, PROTOCOL_VERSION};

pub fn advertise(port: u16, host_name: &str, fingerprint: &str) -> Result<ServiceDaemon> {
    let daemon = ServiceDaemon::new()?;
    let instance: String = host_name
        .chars()
        .filter(|c| !c.is_control() && *c != '.')
        .take(60)
        .collect();
    let mdns_host: String = instance
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect::<String>()
        .to_lowercase();
    let version = PROTOCOL_VERSION.to_string();
    let props = [("v", version.as_str()), ("fp", fingerprint)];
    let info = ServiceInfo::new(
        MDNS_SERVICE_TYPE,
        &instance,
        &format!("{mdns_host}.local."),
        "",
        port,
        &props[..],
    )?
    .enable_addr_auto();
    daemon.register(info)?;
    Ok(daemon)
}
