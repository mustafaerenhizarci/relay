//! Paired devices and one-time pairing codes.

use anyhow::Result;
use rand::RngExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use subtle::ConstantTimeEq;

const CODE_TTL: Duration = Duration::from_secs(5 * 60);

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PairedDevice {
    pub token_id: u32,
    pub name: String,
    /// Unix seconds.
    pub paired_at: u64,
    /// SHA-256 of the device token, hex.
    token_hash: String,
}

pub struct PairingStore {
    path: PathBuf,
    devices: Vec<PairedDevice>,
    pending: Option<(String, Instant)>,
}

impl PairingStore {
    pub fn load(dir: &Path) -> Result<Self> {
        let path = dir.join("devices.json");
        let devices: Vec<PairedDevice> = match std::fs::read(&path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
            Err(_) => Vec::new(),
        };
        let count = devices.len();
        let store = Self {
            path,
            devices: dedupe(devices),
            pending: None,
        };
        // Before 0.5 re-pairing a phone added it again; keep its newest pairing.
        if store.devices.len() != count
            && let Err(e) = store.save()
        {
            tracing::error!("saving paired devices: {e:#}");
        }
        Ok(store)
    }

    /// Creates a new one-time code (32 hex chars), replacing any previous one.
    pub fn begin_pairing(&mut self) -> String {
        let bytes: [u8; 16] = rand::rng().random();
        let code = hex::encode(bytes);
        self.pending = Some((code.clone(), Instant::now()));
        code
    }

    /// The current code if it is still valid.
    pub fn pending_code(&self) -> Option<&str> {
        match &self.pending {
            Some((code, at)) if at.elapsed() < CODE_TTL => Some(code),
            _ => None,
        }
    }

    /// Consumes the code and registers the device, returning its credentials.
    pub fn complete_pairing(&mut self, code: &str, device_name: &str) -> Option<(u32, [u8; 32])> {
        let expected = self.pending_code()?.to_owned();
        if !bool::from(expected.as_bytes().ct_eq(code.as_bytes())) {
            return None;
        }
        self.pending = None;
        let mut rng = rand::rng();
        let token: [u8; 32] = rng.random();
        let mut token_id: u32 = rng.random_range(1..u32::MAX);
        while self.devices.iter().any(|d| d.token_id == token_id) {
            token_id = rng.random_range(1..u32::MAX);
        }
        let paired_at = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let name: String = device_name.chars().take(64).collect();
        // The same phone pairing again replaces its old entry.
        self.devices.retain(|d| d.name != name);
        self.devices.push(PairedDevice {
            token_id,
            name,
            paired_at,
            token_hash: hash(&token),
        });
        if let Err(e) = self.save() {
            tracing::error!("saving paired devices: {e:#}");
        }
        Some((token_id, token))
    }

    pub fn verify(&self, token_id: u32, token: &[u8]) -> Option<&PairedDevice> {
        let h = hash(token);
        self.devices.iter().find(|d| {
            d.token_id == token_id && bool::from(d.token_hash.as_bytes().ct_eq(h.as_bytes()))
        })
    }

    pub fn devices(&self) -> &[PairedDevice] {
        &self.devices
    }

    pub fn revoke(&mut self, token_id: u32) {
        self.devices.retain(|d| d.token_id != token_id);
        if let Err(e) = self.save() {
            tracing::error!("saving paired devices: {e:#}");
        }
    }

    fn save(&self) -> Result<()> {
        if let Some(dir) = self.path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        crate::identity::write_private(&self.path, &serde_json::to_vec_pretty(&self.devices)?)
    }
}

/// One entry per device name: the most recent pairing wins.
fn dedupe(devices: Vec<PairedDevice>) -> Vec<PairedDevice> {
    let mut out: Vec<PairedDevice> = Vec::new();
    for d in devices {
        match out.iter_mut().find(|o| o.name == d.name) {
            Some(o) if d.paired_at >= o.paired_at => *o = d,
            Some(_) => {}
            None => out.push(d),
        }
    }
    out
}

fn hash(token: &[u8]) -> String {
    hex::encode(Sha256::digest(token))
}
