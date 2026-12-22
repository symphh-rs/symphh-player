//! Per-source secrets.
//!
//! First choice is the OS keychain (macOS Keychain, Windows Credential Manager,
//! Secret Service on Linux). If the keychain is missing or refuses, the secret
//! goes into `secrets.json` in the config directory, readable only by the user
//! (mode 0600 on Unix). Reads check the keychain first, then the file.
//!
//! What is stored for a Subsonic source is its salt and token, never the
//! password itself (see `sources::subsonic::Credentials`).

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{Context as _, Result};

const SERVICE: &str = "symphh";

/// Where a secret ended up.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Store {
    Keychain,
    File,
}

pub fn set(id: &str, secret: &str) -> Result<Store> {
    let keychain = keyring::Entry::new(SERVICE, id).and_then(|e| e.set_password(secret));
    match keychain {
        Ok(()) => {
            // Don't leave an older copy behind in the fallback file.
            let _ = file_remove(id);
            Ok(Store::Keychain)
        }
        Err(err) => {
            log::warn!("keychain unavailable ({err}); storing the secret for {id} in secrets.json");
            file_set(id, secret)?;
            Ok(Store::File)
        }
    }
}

pub fn get(id: &str) -> Result<Option<String>> {
    if let Ok(secret) = keyring::Entry::new(SERVICE, id).and_then(|e| e.get_password()) {
        return Ok(Some(secret));
    }
    Ok(file_load()?.remove(id))
}

pub fn delete(id: &str) -> Result<()> {
    if let Ok(entry) = keyring::Entry::new(SERVICE, id) {
        let _ = entry.delete_credential();
    }
    file_remove(id)
}

fn file_path() -> Result<PathBuf> {
    Ok(crate::config::config_dir()?.join("secrets.json"))
}

fn file_load() -> Result<BTreeMap<String, String>> {
    let path = file_path()?;
    if !path.exists() {
        return Ok(BTreeMap::new());
    }
    let text = std::fs::read_to_string(&path).with_context(|| format!("reading {}", path.display()))?;
    serde_json::from_str(&text).with_context(|| format!("parsing {}", path.display()))
}

fn file_save(map: &BTreeMap<String, String>) -> Result<()> {
    let path = file_path()?;
    if map.is_empty() {
        if path.exists() {
            std::fs::remove_file(&path)?;
        }
        return Ok(());
    }
    let tmp = path.with_extension("json.tmp");
    write_private(&tmp, serde_json::to_string_pretty(map)?.as_bytes())?;
    std::fs::rename(&tmp, &path).with_context(|| format!("replacing {}", path.display()))?;
    Ok(())
}

fn file_set(id: &str, secret: &str) -> Result<()> {
    let mut map = file_load()?;
    map.insert(id.to_string(), secret.to_string());
    file_save(&map)
}

fn file_remove(id: &str) -> Result<()> {
    let mut map = file_load()?;
    if map.remove(id).is_some() {
        file_save(&map)?;
    }
    Ok(())
}

/// Create the file readable and writable by the owner only, then write to it.
fn write_private(path: &std::path::Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write as _;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        options.mode(0o600);
    }
    let mut file = options.open(path).with_context(|| format!("creating {}", path.display()))?;
    #[cfg(unix)]
    {
        // `mode` only applies when the file is created; enforce it if it existed.
        use std::os::unix::fs::PermissionsExt as _;
        file.set_permissions(std::fs::Permissions::from_mode(0o600))?;
    }
    file.write_all(bytes)?;
    Ok(())
}
