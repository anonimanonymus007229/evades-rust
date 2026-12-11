use evades_rust::credentials::{AppPaths, CredentialStore};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

static NEXT_TEMP: AtomicUsize = AtomicUsize::new(0);
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "evades-credentials-test-{}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn paths(&self) -> AppPaths {
        AppPaths::new(&self.0).unwrap()
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn app_paths_construction_does_not_create_or_read_files() {
    let temp = Temp::new();
    let directory = temp.0.join("not-created");
    let paths = AppPaths::new(&directory).unwrap();
    assert_eq!(paths.directory, directory);
    assert_eq!(
        paths.credentials_file(),
        directory.join("credentials.dpapi")
    );
    let _store = CredentialStore::new(paths);
    assert!(!directory.exists());
}

#[cfg(windows)]
#[test]
fn temporary_dpapi_accounts_roundtrip_order_replace_and_forget() {
    let temp = Temp::new();
    let store = CredentialStore::new(temp.paths());
    assert!(store.load().unwrap().is_empty());
    store
        .remember("synthetic-user-one", "synthetic-password-one")
        .unwrap();
    store
        .remember("synthetic-user-two", "synthetic-password-two")
        .unwrap();
    store
        .remember("synthetic-user-one", "synthetic-password-replaced")
        .unwrap();
    let accounts = store.load().unwrap();
    assert_eq!(accounts.len(), 2);
    assert_eq!(accounts[0].username, "synthetic-user-one");
    assert_eq!(accounts[0].password, "synthetic-password-replaced");
    assert_eq!(accounts[1].username, "synthetic-user-two");
    let ciphertext = fs::read(temp.paths().credentials_file()).unwrap();
    for secret in [
        b"synthetic-user-one".as_slice(),
        b"synthetic-password-replaced".as_slice(),
    ] {
        assert!(
            !ciphertext
                .windows(secret.len())
                .any(|window| window == secret)
        );
    }
    assert_eq!(
        fs::read_dir(&temp.0).unwrap().count(),
        1,
        "no temporary ciphertext left behind"
    );
    store.forget(Some("synthetic-user-one")).unwrap();
    assert_eq!(store.load().unwrap()[0].username, "synthetic-user-two");
    store.forget(None).unwrap();
    store.forget(None).unwrap();
    assert!(store.load().unwrap().is_empty());
    assert!(!temp.paths().credentials_file().exists());
}

#[cfg(windows)]
#[test]
fn corrupted_or_oversized_credentials_are_not_overwritten() {
    let temp = Temp::new();
    let store = CredentialStore::new(temp.paths());
    for bytes in [
        b"synthetic-invalid-ciphertext".to_vec(),
        vec![42; 1024 * 1024 + 1],
    ] {
        fs::write(temp.paths().credentials_file(), &bytes).unwrap();
        assert!(store.load().is_err());
        assert!(store.remember("synthetic", "synthetic").is_err());
        assert_eq!(fs::read(temp.paths().credentials_file()).unwrap(), bytes);
    }
}

#[cfg(windows)]
#[test]
fn invalid_account_sizes_do_not_create_files() {
    let temp = Temp::new();
    let store = CredentialStore::new(temp.paths());
    assert!(store.remember("", "synthetic").is_err());
    assert!(store.remember(&"u".repeat(1025), "synthetic").is_err());
    assert!(
        store
            .remember("synthetic", &"p".repeat(16 * 1024 + 1))
            .is_err()
    );
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 0);
}

#[cfg(windows)]
#[test]
fn atomic_replacement_failure_preserves_old_encrypted_accounts() {
    use std::fs::OpenOptions;
    use std::os::windows::fs::OpenOptionsExt;
    let temp = Temp::new();
    let store = CredentialStore::new(temp.paths());
    store
        .remember("synthetic-original", "synthetic-password")
        .unwrap();
    let original = fs::read(temp.paths().credentials_file()).unwrap();
    // Allow reads, but prohibit replacement while the old encrypted file is open.
    let lock = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .open(temp.paths().credentials_file())
        .unwrap();
    assert!(
        store
            .remember("synthetic-new", "synthetic-new-password")
            .is_err()
    );
    drop(lock);
    assert_eq!(fs::read(temp.paths().credentials_file()).unwrap(), original);
    assert_eq!(store.load().unwrap()[0].username, "synthetic-original");
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 1);
}

#[cfg(not(windows))]
#[test]
fn non_windows_storage_has_no_plaintext_fallback() {
    let temp = Temp::new();
    let store = CredentialStore::new(temp.paths());
    assert!(store.load().err().unwrap().contains("Windows DPAPI"));
    assert!(store.remember("synthetic", "synthetic").is_err());
    assert!(store.forget(None).is_err());
    assert_eq!(fs::read_dir(&temp.0).unwrap().count(), 0);
}
