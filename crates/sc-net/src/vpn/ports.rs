use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use sha2::{Digest, Sha256};

const CACHE_FILE: &str = "vpn_cache.bin";
const SALT_FILE: &str = ".vpn_salt";
const KEY_DOMAIN: &[u8] = b"sc-net-vpn-fallback-key-v1";

static TMP_SEQ: AtomicU64 = AtomicU64::new(1);

pub trait VpnStorage: Send + Sync {
    fn read(&self) -> io::Result<Option<Vec<u8>>>;
    fn write(&self, data: &[u8]) -> io::Result<()>;
    fn clear(&self) -> io::Result<()>;
}

pub trait VpnKeyProvider: Send + Sync {
    fn device_key(&self) -> [u8; 32];
}

#[derive(Clone)]
pub struct FileVpnStorage {
    path: PathBuf,
}

impl FileVpnStorage {
    pub fn in_dir(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(CACHE_FILE),
        }
    }

    pub fn new(path: PathBuf) -> Self {
        Self { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl VpnStorage for FileVpnStorage {
    fn read(&self) -> io::Result<Option<Vec<u8>>> {
        match std::fs::read(&self.path) {
            Ok(bytes) if !bytes.is_empty() => Ok(Some(bytes)),
            Ok(_) => Ok(None),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(err) => Err(err),
        }
    }

    fn write(&self, data: &[u8]) -> io::Result<()> {
        write_private_atomic(&self.path, data)
    }

    fn clear(&self) -> io::Result<()> {
        match std::fs::remove_file(&self.path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
            Err(err) => Err(err),
        }
    }
}

#[derive(Clone)]
pub struct FallbackFileKeyProvider {
    salt_path: PathBuf,
}

impl FallbackFileKeyProvider {
    pub fn in_dir(data_dir: &Path) -> Self {
        Self {
            salt_path: data_dir.join(SALT_FILE),
        }
    }

    fn load_or_create_salt(&self) -> [u8; 32] {
        if let Ok(bytes) = std::fs::read(&self.salt_path)
            && bytes.len() == 32
        {
            let mut salt = [0u8; 32];
            salt.copy_from_slice(&bytes);
            return salt;
        }
        let mut salt = [0u8; 32];
        let _ = getrandom::fill(&mut salt);
        let _ = write_private_atomic(&self.salt_path, &salt);
        salt
    }
}

impl VpnKeyProvider for FallbackFileKeyProvider {
    fn device_key(&self) -> [u8; 32] {
        let salt = self.load_or_create_salt();
        let mut hasher = Sha256::new();
        hasher.update(KEY_DOMAIN);
        hasher.update(salt);
        hasher.finalize().into()
    }
}

fn write_private_atomic(path: &Path, data: &[u8]) -> io::Result<()> {
    let Some(parent) = path.parent() else {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "path has no parent directory",
        ));
    };
    std::fs::create_dir_all(parent)?;
    let seq = TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let tmp = parent.join(format!(
        ".{}.tmp-{}-{seq}",
        path.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("vpn"),
        std::process::id()
    ));
    write_file_0600(&tmp, data)?;
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    Ok(())
}

#[cfg(unix)]
fn write_file_0600(path: &Path, data: &[u8]) -> io::Result<()> {
    use std::io::Write;
    use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .mode(0o600)
        .open(path)?;
    file.write_all(data)?;
    file.sync_all()?;
    let _ = std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600));
    Ok(())
}

#[cfg(not(unix))]
fn write_file_0600(path: &Path, data: &[u8]) -> io::Result<()> {
    use std::io::Write;

    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;
    file.write_all(data)?;
    file.sync_all()?;
    Ok(())
}
