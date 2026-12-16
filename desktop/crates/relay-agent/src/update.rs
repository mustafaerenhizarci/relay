//! Automatic updates from GitHub Releases.
//!
//! Every few hours the agent asks GitHub for the latest release. If it is
//! newer, it downloads the release's signed manifest, checks the signature
//! against the key built into Relay, downloads this platform's installer,
//! checks its SHA-256, and installs it once no phone is connected. Then
//! Relay restarts on the new version.

use crate::app_state::{self, Shared};
use anyhow::{Context, Result, bail};
use relay_core::update::{self, Manifest};
use serde::Deserialize;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

const LATEST: &str = "https://api.github.com/repos/mustafaerenhizarci/relay/releases/latest";
const CHECK_EVERY: Duration = Duration::from_secs(6 * 60 * 60);
const RETRY_AFTER: Duration = Duration::from_secs(30 * 60);
/// Installers are a few MB; refuse anything absurd.
const MAX_DOWNLOAD: u64 = 200 * 1024 * 1024;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
}

impl Release {
    fn url(&self, name: &str) -> Result<&str> {
        self.assets
            .iter()
            .find(|a| a.name == name)
            .map(|a| a.browser_download_url.as_str())
            .with_context(|| format!("release {} has no {name} yet", self.tag_name))
    }
}

/// Background task: checks for updates for as long as Relay runs.
pub async fn run(state: Shared) {
    if !installable() {
        tracing::info!("development build: automatic updates are off");
        return;
    }
    tokio::time::sleep(Duration::from_secs(20)).await;
    loop {
        let wait = match check_once(&state).await {
            Ok(()) => CHECK_EVERY,
            Err(e) => {
                tracing::warn!("update check failed: {e:#}");
                set_status(&state, None);
                RETRY_AFTER
            }
        };
        tokio::time::sleep(wait).await;
    }
}

async fn check_once(state: &Shared) -> Result<()> {
    let agent = agent();
    let release: Release = {
        let agent = agent.clone();
        tokio::task::spawn_blocking(move || -> Result<Release> {
            Ok(agent.get(LATEST).call()?.body_mut().read_json()?)
        })
        .await??
    };
    if release.draft
        || release.prerelease
        || !update::is_newer(&release.tag_name, env!("CARGO_PKG_VERSION"))
    {
        return Ok(());
    }
    let version = release.tag_name.trim_start_matches('v').to_string();
    tracing::info!("Relay {version} is available");
    set_status(state, Some(format!("Downloading Relay {version}…")));

    let release = Arc::new(release);
    let installer = {
        let (agent, release) = (agent.clone(), release.clone());
        tokio::task::spawn_blocking(move || download(&agent, &release)).await??
    };

    // Don't pull the rug out from under someone using their phone.
    set_status(
        state,
        Some(format!(
            "Relay {version} will install when your phone disconnects"
        )),
    );
    while state.lock().connected.is_some() {
        tokio::time::sleep(Duration::from_secs(10)).await;
    }
    set_status(state, Some(format!("Installing Relay {version}…")));
    tokio::task::spawn_blocking(move || install(&installer)).await??;
    tracing::info!("update installed, restarting");
    std::process::exit(0);
}

/// Downloads and verifies the manifest, then this platform's installer.
fn download(agent: &ureq::Agent, release: &Release) -> Result<PathBuf> {
    let manifest_bytes = fetch(agent, release.url(update::MANIFEST)?, 64 * 1024)?;
    let sig = fetch(agent, release.url(update::SIGNATURE)?, 1024)?;
    let manifest: Manifest = update::verify(&manifest_bytes, &sig)?;
    if update::Version::parse(&manifest.version) != update::Version::parse(&release.tag_name) {
        bail!(
            "manifest is for {}, release is {}",
            manifest.version,
            release.tag_name
        );
    }
    let entry = manifest
        .file_for(&update::platform_key())
        .with_context(|| {
            format!(
                "release {} has no {} build",
                manifest.version,
                update::platform_key()
            )
        })?;

    let dir = update::download_dir();
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(&entry.name);
    let mut reader = agent
        .get(release.url(&entry.name)?)
        .call()?
        .into_body()
        .into_reader()
        .take(MAX_DOWNLOAD);
    let mut file = std::fs::File::create(&path)?;
    std::io::copy(&mut reader, &mut file)?;
    drop(file);
    if update::sha256_file(&path)? != entry.sha256 {
        let _ = std::fs::remove_file(&path);
        bail!("{} doesn't match its signed checksum", entry.name);
    }
    Ok(path)
}

fn fetch(agent: &ureq::Agent, url: &str, limit: u64) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    agent
        .get(url)
        .call()?
        .into_body()
        .into_reader()
        .take(limit)
        .read_to_end(&mut out)?;
    Ok(out)
}

fn agent() -> ureq::Agent {
    #[allow(deprecated)]
    let provider = Arc::new(rustls::crypto::ring::default_provider());
    let tls = ureq::tls::TlsConfig::builder()
        .provider(ureq::tls::TlsProvider::Rustls)
        .unversioned_rustls_crypto_provider(provider)
        .build();
    ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_global(Some(Duration::from_secs(300)))
        .user_agent(concat!("Relay/", env!("CARGO_PKG_VERSION")))
        .build()
        .new_agent()
}

fn set_status(state: &Shared, status: Option<String>) {
    state.lock().update_status = status;
    app_state::notify_ui();
}

// ----------------------------------------------------------------- install

/// Only installed builds update themselves (not `cargo run`).
pub fn installable() -> bool {
    install_target().is_some()
}

#[cfg(target_os = "macos")]
fn install_target() -> Option<PathBuf> {
    // …/Relay.app/Contents/MacOS/relay
    let exe = std::env::current_exe().ok()?;
    let app = exe.parent()?.parent()?.parent()?;
    (app.extension()? == "app").then(|| app.to_path_buf())
}

#[cfg(windows)]
fn install_target() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?;
    // The NSIS installer puts an uninstaller next to the program.
    exe.parent()?.join("uninstall.exe").exists().then_some(exe)
}

/// Swaps the .app bundle in place and relaunches it once we've exited.
#[cfg(target_os = "macos")]
fn install(installer: &Path) -> Result<()> {
    use std::process::Command;
    let archive = installer;
    let app = install_target().context("not running from an app bundle")?;
    let parent = app.parent().context("app has no parent")?;
    let staging = parent.join(".relay-update");
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(&staging)
        .with_context(|| format!("can't write to {}", parent.display()))?;
    let status = Command::new("/usr/bin/tar")
        .arg("-xzf")
        .arg(archive)
        .arg("-C")
        .arg(&staging)
        .status()?;
    let new_app = staging.join("Relay.app");
    if !status.success() || !new_app.exists() {
        let _ = std::fs::remove_dir_all(&staging);
        bail!("couldn't unpack the update");
    }
    let old = parent.join(".Relay-previous.app");
    let _ = std::fs::remove_dir_all(&old);
    std::fs::rename(&app, &old)?;
    if let Err(e) = std::fs::rename(&new_app, &app) {
        let _ = std::fs::rename(&old, &app); // put the old version back
        bail!("couldn't replace the app: {e}");
    }
    let _ = std::fs::remove_dir_all(&old);
    let _ = std::fs::remove_dir_all(&staging);
    // Relaunch after we've quit, so the new instance gets our port.
    Command::new("/bin/sh")
        .arg("-c")
        .arg("sleep 1; /usr/bin/open \"$0\"")
        .arg(&app)
        .spawn()?;
    Ok(())
}

/// Runs the installer silently once we've exited, then starts Relay again.
#[cfg(windows)]
fn install(installer: &Path) -> Result<()> {
    use std::os::windows::process::CommandExt;
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let setup = installer;
    // ping = portable 2 s pause that works without a console. The installer
    // runs silently (/S) and starts Relay again when it's done (/R).
    let script = format!("ping -n 3 127.0.0.1 >nul & \"{}\" /S /R", setup.display());
    // /S /C "…": cmd strips only the outer quotes and keeps the inner ones.
    std::process::Command::new("cmd")
        .raw_arg(format!("/S /C \"{script}\""))
        .creation_flags(DETACHED_PROCESS | CREATE_NO_WINDOW)
        .spawn()?;
    Ok(())
}
