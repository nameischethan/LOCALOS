//! Device identity: a self-signed certificate generated on first run.
//!
//! The device ID is the BLAKE3 fingerprint of the certificate. Peers pin that
//! fingerprint when the user approves a pairing, so no certificate authority
//! or account is involved. Keys are generated locally and never leave the
//! device; nothing is hardcoded.

use std::fs;
use std::path::Path;

use crate::error::{CoreError, Result};

#[derive(Clone)]
pub struct Identity {
    pub cert_der: Vec<u8>,
    pub key_der: Vec<u8>,
    /// Lower-case hex BLAKE3 of the certificate (64 chars). This is the device ID.
    pub fingerprint: String,
}

pub fn fingerprint_of(cert_der: &[u8]) -> String {
    blake3::hash(cert_der).to_hex().to_string()
}

impl Identity {
    /// Load the identity from `dir`, generating and saving a new one if absent.
    pub fn load_or_create(dir: &Path) -> Result<Identity> {
        fs::create_dir_all(dir)?;
        restrict_dir(dir);
        let cert_path = dir.join("cert.der");
        let key_path = dir.join("key.der");

        if cert_path.exists() && key_path.exists() {
            let cert_der = fs::read(&cert_path)?;
            let key_der = fs::read(&key_path)?;
            let fingerprint = fingerprint_of(&cert_der);
            return Ok(Identity {
                cert_der,
                key_der,
                fingerprint,
            });
        }

        let generated = rcgen::generate_simple_self_signed(vec!["localos".to_string()])?;
        let cert_der = generated.cert.der().to_vec();
        let key_der = generated.key_pair.serialize_der();

        fs::write(&cert_path, &cert_der)?;
        write_private(&key_path, &key_der)?;

        let fingerprint = fingerprint_of(&cert_der);
        Ok(Identity {
            cert_der,
            key_der,
            fingerprint,
        })
    }

    pub fn short_fingerprint(&self) -> String {
        self.fingerprint.chars().take(12).collect()
    }
}

#[cfg(unix)]
fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    use std::os::unix::fs::OpenOptionsExt;
    let mut file = fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)
        .map_err(CoreError::from)?;
    file.write_all(bytes)?;
    Ok(())
}

#[cfg(not(unix))]
fn write_private(path: &Path, bytes: &[u8]) -> Result<()> {
    fs::write(path, bytes).map_err(CoreError::from)?;
    // Best effort: drop inherited permissions and grant only the current user.
    // NOT verified on a real Windows machine; failure is logged, never fatal,
    // because the app data directory is normally already private to the profile.
    #[cfg(windows)]
    if let Ok(user) = std::env::var("USERNAME") {
        let grant = format!("{user}:F");
        match std::process::Command::new("icacls")
            .arg(path)
            .args(["/inheritance:r", "/grant:r", &grant])
            .output()
        {
            Ok(out) if out.status.success() => {}
            Ok(out) => log::warn!(
                "could not restrict key file permissions: {}",
                String::from_utf8_lossy(&out.stderr)
            ),
            Err(e) => log::warn!("could not run icacls: {e}"),
        }
    }
    Ok(())
}

/// Make the identity directory readable by the owner only (Unix).
#[cfg(unix)]
fn restrict_dir(dir: &Path) {
    use std::os::unix::fs::PermissionsExt;
    if let Err(e) = fs::set_permissions(dir, fs::Permissions::from_mode(0o700)) {
        log::warn!("could not restrict identity directory permissions: {e}");
    }
}

#[cfg(not(unix))]
fn restrict_dir(_dir: &Path) {}
