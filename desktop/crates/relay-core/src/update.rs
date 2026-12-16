//! Signed update manifests.
//!
//! Every GitHub release carries `manifest.json` (version, file names and
//! SHA-256 of each installer) and `manifest.sig` (Ed25519 over the manifest
//! bytes), made by the `sign-update` example on the release machine. Agents
//! verify both against [`PUBLIC_KEY`] before installing anything.

use anyhow::{Context, Result, bail};
use ed25519_dalek::{Signature, Verifier, VerifyingKey};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};

/// Release signing key (public half). The private half never leaves the
/// release machine (`~/.config/relay/update-signing.key`).
pub const PUBLIC_KEY: [u8; 32] =
    hex_key("c8fd0de95867546b7b58134943da8767f7df84a0478e49df8bffa1cc41a081c4");

pub const MANIFEST: &str = "manifest.json";
pub const SIGNATURE: &str = "manifest.sig";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Manifest {
    pub version: String,
    pub files: Vec<FileEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct FileEntry {
    /// `macos-aarch64`, `macos-x86_64`, `windows-x86_64` or `android`.
    pub platform: String,
    pub name: String,
    pub sha256: String,
    pub size: u64,
}

impl Manifest {
    pub fn file_for(&self, platform: &str) -> Option<&FileEntry> {
        self.files.iter().find(|f| f.platform == platform)
    }
}

/// This build's platform key in manifests.
pub fn platform_key() -> String {
    let os = if cfg!(target_os = "macos") {
        "macos"
    } else {
        "windows"
    };
    format!("{os}-{}", std::env::consts::ARCH)
}

/// Where downloaded installers are kept until they run.
pub fn download_dir() -> PathBuf {
    crate::config_dir().join("updates")
}

/// Parses and verifies a manifest against its detached signature.
pub fn verify(manifest: &[u8], signature: &[u8]) -> Result<Manifest> {
    let key = VerifyingKey::from_bytes(&PUBLIC_KEY).context("bad public key")?;
    let sig = Signature::from_slice(signature).context("bad signature encoding")?;
    key.verify(manifest, &sig)
        .context("update signature does not match")?;
    let m: Manifest = serde_json::from_slice(manifest).context("bad manifest")?;
    if Version::parse(&m.version).is_none() {
        bail!("bad version {:?}", m.version);
    }
    for f in &m.files {
        if f.name.contains(['/', '\\'])
            || f.name.starts_with('.')
            || f.name == MANIFEST
            || f.name == SIGNATURE
        {
            bail!("bad file name {:?}", f.name);
        }
    }
    Ok(m)
}

pub fn sha256_file(path: &Path) -> Result<String> {
    use std::io::Read;
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex::encode(hasher.finalize()))
}

/// `major.minor.patch` (pre-release suffixes are ignored).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version(pub u32, pub u32, pub u32);

impl Version {
    pub fn parse(s: &str) -> Option<Version> {
        let core = s.trim().trim_start_matches('v').split(['-', '+']).next()?;
        let mut it = core.split('.').map(|p| p.parse::<u32>().ok());
        let v = Version(it.next()??, it.next()??, it.next()??);
        it.next().is_none().then_some(v)
    }

    pub fn current() -> Version {
        Version::parse(env!("CARGO_PKG_VERSION")).unwrap_or(Version(0, 0, 0))
    }
}

/// True if `candidate` is a newer version than `than`.
pub fn is_newer(candidate: &str, than: &str) -> bool {
    match (Version::parse(candidate), Version::parse(than)) {
        (Some(a), Some(b)) => a > b,
        _ => false,
    }
}

const fn hex_key(s: &str) -> [u8; 32] {
    let b = s.as_bytes();
    let mut out = [0u8; 32];
    let mut i = 0;
    while i < 32 {
        out[i] = (nibble(b[2 * i]) << 4) | nibble(b[2 * i + 1]);
        i += 1;
    }
    out
}

const fn nibble(c: u8) -> u8 {
    match c {
        b'0'..=b'9' => c - b'0',
        b'a'..=b'f' => c - b'a' + 10,
        _ => panic!("bad hex"),
    }
}
