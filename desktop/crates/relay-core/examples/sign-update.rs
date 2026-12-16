//! Release tool: writes and signs the update manifest for a release folder.
//!
//!   cargo run -p relay-core --example sign-update -- <dist dir> <version>
//!
//! Signs with ~/.config/relay/update-signing.key (32-byte Ed25519 seed).

use anyhow::{Context, Result, bail};
use ed25519_dalek::{Signer, SigningKey};
use relay_core::update::{self, FileEntry, Manifest};
use std::path::PathBuf;

fn main() -> Result<()> {
    let args: Vec<String> = std::env::args().collect();
    let (dir, version) = match args.as_slice() {
        [_, dir, version] => (PathBuf::from(dir), version.clone()),
        _ => bail!("usage: sign-update <dist dir> <version>"),
    };
    let home = std::env::var("HOME").context("HOME")?;
    let seed = std::fs::read(PathBuf::from(home).join(".config/relay/update-signing.key"))
        .context("reading ~/.config/relay/update-signing.key")?;
    let seed: [u8; 32] = seed
        .try_into()
        .map_err(|_| anyhow::anyhow!("key must be 32 bytes"))?;
    let key = SigningKey::from_bytes(&seed);
    if key.verifying_key().to_bytes() != update::PUBLIC_KEY {
        bail!("signing key does not match relay_core::update::PUBLIC_KEY");
    }

    let platforms = [
        (
            "macos-aarch64",
            format!("Relay-{version}-macos-arm64.app.tar.gz"),
        ),
        (
            "macos-x86_64",
            format!("Relay-{version}-macos-x64.app.tar.gz"),
        ),
        ("windows-x86_64", format!("Relay-{version}-windows-x64.exe")),
        ("android", format!("Relay-{version}-android.apk")),
    ];
    let mut files = Vec::new();
    for (platform, name) in platforms {
        let path = dir.join(&name);
        if !path.exists() {
            eprintln!("note: {name} missing, {platform} won't get this update");
            continue;
        }
        files.push(FileEntry {
            platform: platform.into(),
            size: std::fs::metadata(&path)?.len(),
            sha256: update::sha256_file(&path)?,
            name,
        });
    }
    let manifest = serde_json::to_vec_pretty(&Manifest { version, files })?;
    let sig = key.sign(&manifest).to_bytes();
    update::verify(&manifest, &sig)?;
    std::fs::write(dir.join(update::MANIFEST), &manifest)?;
    std::fs::write(dir.join(update::SIGNATURE), sig)?;
    println!("signed {}", dir.join(update::MANIFEST).display());
    Ok(())
}
