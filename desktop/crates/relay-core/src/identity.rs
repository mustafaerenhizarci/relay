//! The agent's long-lived self-signed TLS identity. Phones pin the SHA-256
//! fingerprint of the certificate (DER), so the subject name is irrelevant.

use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::fs;
use std::path::Path;

pub struct Identity {
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
}

impl Identity {
    pub fn load_or_create(dir: &Path) -> Result<Self> {
        let cert_path = dir.join("identity.der");
        let key_path = dir.join("key.der");
        if let (Ok(cert_der), Ok(key_der)) = (fs::read(&cert_path), fs::read(&key_path)) {
            return Ok(Self { cert_der, key_der });
        }
        fs::create_dir_all(dir).with_context(|| format!("creating {}", dir.display()))?;
        let cert = rcgen::generate_simple_self_signed(vec!["relay.local".to_string()])
            .context("generating TLS identity")?;
        let identity = Self {
            cert_der: cert.cert.der().to_vec(),
            key_der: cert.signing_key.serialize_der(),
        };
        write_private(&key_path, &identity.key_der)?;
        fs::write(&cert_path, &identity.cert_der)?;
        Ok(identity)
    }

    pub fn fingerprint_hex(&self) -> String {
        hex::encode(Sha256::digest(&self.cert_der))
    }
}

/// Writes a file readable only by the current user where the OS supports it.
pub(crate) fn write_private(path: &Path, data: &[u8]) -> Result<()> {
    fs::write(path, data).with_context(|| format!("writing {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    Ok(())
}
