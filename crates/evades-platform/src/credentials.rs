//! Current-user Windows DPAPI account storage. No plaintext fallback or migration.
//! All filesystem access is explicit; constructors only resolve paths.
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

const MAX_CREDENTIAL_BYTES: usize = 1024 * 1024;
const MAX_ACCOUNTS: usize = 32;

#[derive(Clone, Debug)]
pub struct AppPaths {
    pub directory: PathBuf,
}
impl AppPaths {
    /// Resolves a configurable data directory without opening any user files.
    pub fn new(directory: impl Into<PathBuf>) -> Result<Self, String> {
        let directory = directory.into();
        let directory = if directory.is_absolute() {
            directory
        } else {
            std::env::current_dir()
                .map_err(|_| "cannot resolve data directory")?
                .join(directory)
        };
        Ok(Self { directory })
    }
    pub fn for_current_user() -> Result<Self, String> {
        #[cfg(windows)]
        let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from);
        #[cfg(not(windows))]
        let base = std::env::var_os("XDG_DATA_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/share")));
        Self::new(
            base.ok_or("application data directory unavailable")?
                .join("evades-rust"),
        )
    }
    pub fn credentials_file(&self) -> PathBuf {
        self.directory.join("credentials.dpapi")
    }
    fn ensure(&self) -> Result<(), String> {
        fs::create_dir_all(&self.directory)
            .map_err(|_| "cannot create application data directory".into())
    }
}

// No Debug implementation: do not accidentally log passwords.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct SavedLogin {
    pub username: String,
    pub password: String,
}

/// User-scoped Windows DPAPI, UI disabled. The entire JSON account list is
/// encrypted, including usernames. No plaintext fallback or plaintext migration.
/// Methods are synchronous; callers serialize access to a given store.
pub struct CredentialStore {
    paths: AppPaths,
}
impl CredentialStore {
    pub fn new(paths: AppPaths) -> Self {
        Self { paths }
    }
    pub fn load(&self) -> Result<Vec<SavedLogin>, String> {
        require_dpapi()?;
        let file = match File::open(self.paths.credentials_file()) {
            Ok(file) => file,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(_) => return Err("cannot open encrypted credentials".into()),
        };
        let mut encrypted = Vec::new();
        file.take((MAX_CREDENTIAL_BYTES + 1) as u64)
            .read_to_end(&mut encrypted)
            .map_err(|_| "cannot read encrypted credentials")?;
        if encrypted.len() > MAX_CREDENTIAL_BYTES {
            return Err("encrypted credentials too large".into());
        }
        let mut plaintext = decrypt(&encrypted)?;
        let result = serde_json::from_slice::<Vec<SavedLogin>>(&plaintext)
            .map_err(|_| "invalid encrypted account data".to_owned());
        plaintext.fill(0);
        let accounts = result?;
        validate_accounts(&accounts)?;
        Ok(accounts)
    }
    /// Replace matching username and move it to the front (most recent first).
    pub fn remember(&self, username: &str, password: &str) -> Result<(), String> {
        let login = SavedLogin {
            username: username.into(),
            password: password.into(),
        };
        validate_accounts(std::slice::from_ref(&login))?;
        let mut accounts = self.load()?;
        accounts.retain(|entry| entry.username != username);
        accounts.insert(0, login);
        accounts.truncate(MAX_ACCOUNTS);
        self.save(&accounts)
    }
    /// None forgets all; Some(name) removes only that account.
    pub fn forget(&self, username: Option<&str>) -> Result<(), String> {
        require_dpapi()?;
        let Some(username) = username else {
            return match fs::remove_file(self.paths.credentials_file()) {
                Ok(()) => Ok(()),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
                Err(_) => Err("cannot remove encrypted credentials".into()),
            };
        };
        let mut accounts = self.load()?;
        accounts.retain(|entry| entry.username != username);
        self.save(&accounts)
    }
    fn save(&self, accounts: &[SavedLogin]) -> Result<(), String> {
        validate_accounts(accounts)?;
        let mut plaintext = serde_json::to_vec(accounts).map_err(|_| "cannot encode accounts")?;
        let encrypted = encrypt(&plaintext);
        plaintext.fill(0);
        let encrypted = encrypted?;
        if encrypted.len() > MAX_CREDENTIAL_BYTES {
            return Err("encrypted credentials too large".into());
        }
        self.paths.ensure()?;
        atomic_write_ciphertext(&self.paths.credentials_file(), &encrypted)
    }
}
// Same-directory replacement leaves the old encrypted file intact on failed
// writes/rename. A crash may leave a ciphertext-only temporary file behind.
fn atomic_write_ciphertext(destination: &Path, ciphertext: &[u8]) -> Result<(), String> {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);
    struct TemporaryFile(PathBuf);
    impl Drop for TemporaryFile {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
        }
    }
    let directory = destination
        .parent()
        .ok_or("credential directory unavailable")?;
    let mut temporary = None;
    for _ in 0..16 {
        let path = directory.join(format!(
            ".credentials.dpapi.{}.{}.tmp",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        match OpenOptions::new().create_new(true).write(true).open(&path) {
            Ok(file) => {
                temporary = Some((TemporaryFile(path), file));
                break;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(_) => return Err("cannot create encrypted credential temporary file".into()),
        }
    }
    let (temporary, mut file) =
        temporary.ok_or("cannot allocate encrypted credential temporary file")?;
    let written = file.write_all(ciphertext).and_then(|()| file.sync_all());
    drop(file);
    written.map_err(|_| "cannot persist encrypted credential temporary file")?;
    replace_file(&temporary.0, destination)
        .map_err(|_| "cannot replace encrypted credentials".into())
}
#[cfg(windows)]
fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Storage::FileSystem::{
        MOVEFILE_REPLACE_EXISTING, MOVEFILE_WRITE_THROUGH, MoveFileExW,
    };
    let source: Vec<u16> = source.as_os_str().encode_wide().chain(Some(0)).collect();
    let destination: Vec<u16> = destination
        .as_os_str()
        .encode_wide()
        .chain(Some(0))
        .collect();
    let result = unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if result == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}
#[cfg(not(windows))]
fn replace_file(source: &Path, destination: &Path) -> std::io::Result<()> {
    fs::rename(source, destination)
}

fn validate_accounts(accounts: &[SavedLogin]) -> Result<(), String> {
    if accounts.len() > MAX_ACCOUNTS
        || accounts.iter().any(|a| {
            a.username.is_empty() || a.username.len() > 1024 || a.password.len() > 16 * 1024
        })
    {
        return Err("invalid saved account size".into());
    }
    Ok(())
}
fn require_dpapi() -> Result<(), String> {
    if cfg!(windows) {
        Ok(())
    } else {
        Err("credential storage requires Windows DPAPI".into())
    }
}
#[cfg(not(windows))]
pub fn encrypt(_: &[u8]) -> Result<Vec<u8>, String> {
    Err("credential storage requires Windows DPAPI".into())
}
#[cfg(not(windows))]
pub fn decrypt(_: &[u8]) -> Result<Vec<u8>, String> {
    Err("credential storage requires Windows DPAPI".into())
}

#[cfg(windows)]
pub fn encrypt(data: &[u8]) -> Result<Vec<u8>, String> {
    dpapi(data, true)
}
#[cfg(windows)]
pub fn decrypt(data: &[u8]) -> Result<Vec<u8>, String> {
    dpapi(data, false)
}
#[cfg(windows)]
fn dpapi(data: &[u8], encrypt: bool) -> Result<Vec<u8>, String> {
    use windows_sys::Win32::Foundation::LocalFree;
    use windows_sys::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    if data.len() > MAX_CREDENTIAL_BYTES {
        return Err("credential input too large".into());
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr() as *mut u8,
    };
    let mut output = CRYPT_INTEGER_BLOB {
        cbData: 0,
        pbData: std::ptr::null_mut(),
    };
    // DPAPI owns output; it must be wiped and LocalFree'd, not Rust-deallocated.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &input,
                std::ptr::null_mut(),
                std::ptr::null(),
                std::ptr::null(),
                std::ptr::null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        };
        if ok == 0 {
            return Err("Windows DPAPI operation failed".into());
        }
        let result = if output.cbData as usize > MAX_CREDENTIAL_BYTES {
            Err("DPAPI output too large".into())
        } else if output.cbData == 0 {
            Ok(Vec::new())
        } else {
            Ok(std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec())
        };
        if !output.pbData.is_null() {
            for index in 0..output.cbData as usize {
                std::ptr::write_volatile(output.pbData.add(index), 0);
            }
            LocalFree(output.pbData.cast());
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[cfg(windows)]
    #[test]
    fn raw_dpapi_synthetic_bytes_roundtrip_and_reject_tampering() {
        for bytes in [
            b"".as_slice(),
            b"synthetic-native-cache-bytes\0\xff".as_slice(),
        ] {
            let ciphertext = encrypt(bytes).unwrap();
            assert_eq!(decrypt(&ciphertext).unwrap(), bytes);
            assert_ne!(ciphertext, bytes);
            let mut damaged = ciphertext;
            damaged[0] ^= 0xff;
            assert!(decrypt(&damaged).is_err());
        }
    }
    #[cfg(windows)]
    #[test]
    fn raw_dpapi_rejects_oversized_input() {
        let bytes = vec![0; MAX_CREDENTIAL_BYTES + 1];
        assert!(encrypt(&bytes).is_err());
        assert!(decrypt(&bytes).is_err());
    }
    #[cfg(not(windows))]
    #[test]
    fn raw_dpapi_unsupported_without_plaintext_fallback() {
        assert!(encrypt(b"synthetic").is_err());
        assert!(decrypt(b"synthetic").is_err());
    }
}
