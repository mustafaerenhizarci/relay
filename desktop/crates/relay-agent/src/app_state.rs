//! State shared between the network tasks and the UI.

use parking_lot::Mutex;
use relay_core::pairing::PairingStore;
use std::sync::{Arc, OnceLock};

pub struct AppState {
    pub pairing: PairingStore,
    /// Name of the phone currently controlling this computer.
    pub connected: Option<String>,
    /// Token id of the connected phone (names aren't unique).
    pub connected_token: Option<u32>,
    pub has_permission: bool,
    pub fingerprint: String,
    pub host: String,
    pub port: u16,
    pub host_name: String,
    /// "Downloading Relay 0.4.0…" while an update is in progress.
    pub update_status: Option<String>,
}

pub type Shared = Arc<Mutex<AppState>>;

static UI_NOTIFIER: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();

/// Registers the callback that refreshes the UI after a state change.
pub fn set_ui_notifier(f: impl Fn() + Send + Sync + 'static) {
    let _ = UI_NOTIFIER.set(Box::new(f));
}

/// Asks the UI to re-read the state (no-op before the UI is up).
pub fn notify_ui() {
    if let Some(f) = UI_NOTIFIER.get() {
        f();
    }
}

impl AppState {
    /// The pairing URI encoded in the QR code; creates a fresh code if needed.
    pub fn pairing_uri(&mut self) -> String {
        let code = match self.pairing.pending_code() {
            Some(c) => c.to_owned(),
            None => {
                let code = self.pairing.begin_pairing();
                tracing::debug!("new pairing code {code}");
                code
            }
        };
        format!(
            "relay://pair?host={}&port={}&fp={}&code={}&name={}",
            self.host,
            self.port,
            self.fingerprint,
            code,
            encode_component(&self.host_name)
        )
    }
}

fn encode_component(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        if b.is_ascii_alphanumeric() || b"-_.~".contains(&b) {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{b:02X}"));
        }
    }
    out
}

/// A friendly name for this computer.
pub fn host_name() -> String {
    #[cfg(target_os = "macos")]
    {
        if let Ok(out) = std::process::Command::new("scutil")
            .args(["--get", "ComputerName"])
            .output()
        {
            let name = String::from_utf8_lossy(&out.stdout).trim().to_string();
            if !name.is_empty() {
                return name;
            }
        }
    }
    #[cfg(windows)]
    {
        if let Ok(name) = std::env::var("COMPUTERNAME") {
            return name;
        }
    }
    "Relay computer".to_string()
}
