use super::*;
use rusqlite::params;
use std::{cell::Cell, fs};
use tempfile::TempDir;

fn no_dpapi(_: &[u8]) -> Result<Vec<u8>, String> {
    panic!("Synthetic test unexpectedly invoked DPAPI")
}

fn firefox_db(path: &Path) -> Connection {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let db = Connection::open(path).unwrap();
    db.execute_batch("CREATE TABLE moz_cookies (id INTEGER PRIMARY KEY, host TEXT, name TEXT, value TEXT, lastAccessed INTEGER);").unwrap();
    db
}

fn firefox_cookie(db: &Connection, host: &str, name: &str, value: &str, accessed: i64) {
    db.execute(
        "INSERT INTO moz_cookies(host,name,value,lastAccessed) VALUES (?1,?2,?3,?4)",
        params![host, name, value, accessed],
    )
    .unwrap();
}

fn chromium_db(path: &Path, version: i64) -> Connection {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let db = Connection::open(path).unwrap();
    db.execute_batch("CREATE TABLE meta(key TEXT PRIMARY KEY, value TEXT); CREATE TABLE cookies(host_key TEXT, name TEXT, value TEXT, encrypted_value BLOB, last_access_utc INTEGER, creation_utc INTEGER);").unwrap();
    db.execute(
        "INSERT INTO meta VALUES ('version', ?1)",
        [version.to_string()],
    )
    .unwrap();
    db
}

fn chromium_cookie(db: &Connection, host: &str, name: &str, value: &str, encrypted: &[u8]) {
    db.execute(
        "INSERT INTO cookies VALUES (?1,?2,?3,?4,0,0)",
        params![host, name, value, encrypted],
    )
    .unwrap();
}

fn encrypted(prefix: &[u8], key: &[u8], host: &str, value: &[u8], version: i64) -> Vec<u8> {
    let mut plain = Vec::new();
    if version >= 24 {
        plain.extend_from_slice(&Sha256::digest(host.as_bytes()));
    }
    plain.extend_from_slice(value);
    let nonce = [42_u8; 12];
    let cipher = Aes256Gcm::new_from_slice(key).unwrap();
    let body = cipher
        .encrypt(Nonce::from_slice(&nonce), plain.as_slice())
        .unwrap();
    [prefix, &nonce, body.as_slice()].concat()
}

fn local_state(path: &Path) {
    fs::write(path, serde_json::json!({"os_crypt": {"encrypted_key": STANDARD.encode(b"DPAPIsynthetic-wrapped-key")}}).to_string()).unwrap();
}

#[test]
fn extract_consent_guard_precedes_discovery_and_dpapi_for_every_browser() {
    for browser in [
        Browser::Auto,
        Browser::Firefox,
        Browser::Chrome,
        Browser::Edge,
        Browser::Brave,
    ] {
        let result = extract_with(
            browser,
            false,
            |_| panic!("Discovery must not run without consent"),
            &no_dpapi,
        );
        assert!(result.err().unwrap().contains("Explicit consent"));
        // Public API also refuses before production discovery/environment lookup.
        assert!(
            extract(browser, false)
                .err()
                .unwrap()
                .contains("Explicit consent")
        );
    }
}

#[test]
fn read_firefox_exact_hosts_names_and_newest_value_only() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("cookies.sqlite");
    let db = firefox_db(&path);
    firefox_cookie(&db, "evades.io", "session", "old", 1);
    firefox_cookie(&db, ".evades.io", "session", "synthetic-session", 2);
    firefox_cookie(&db, "evades.io", "csrf_token", "synthetic-csrf", 3);
    for host in [
        "evil-evades.io",
        "evades.io.attacker.invalid",
        "play.evades.io",
        "unrelated.invalid",
    ] {
        firefox_cookie(&db, host, "session", "must-not-match", 100);
    }
    firefox_cookie(
        &db,
        "evades.io",
        "unwanted",
        &"x".repeat(MAX_VALUE_BYTES + 1),
        100,
    );
    let cookies = read_firefox(&path).unwrap_or_else(|_| panic!("synthetic import failed"));
    assert_eq!(cookies.session, "synthetic-session");
    assert_eq!(cookies.csrf_token, "synthetic-csrf");
}

#[test]
fn read_firefox_requires_both_cookies_and_does_not_combine_profiles() {
    let temp = TempDir::new().unwrap();
    let first = temp.path().join("first.sqlite");
    let second = temp.path().join("second.sqlite");
    firefox_cookie(
        &firefox_db(&first),
        "evades.io",
        "session",
        "synthetic-session",
        0,
    );
    firefox_cookie(
        &firefox_db(&second),
        "evades.io",
        "csrf_token",
        "synthetic-csrf",
        0,
    );
    assert!(
        read_firefox(&first)
            .err()
            .unwrap()
            .contains("Missing evades.io csrf_token")
    );
    assert!(
        extract_with(
            Browser::Firefox,
            true,
            |_| Ok(vec![Profile::Firefox(first), Profile::Firefox(second)]),
            &no_dpapi
        )
        .is_err()
    );
}

#[test]
fn read_firefox_enforces_row_and_byte_limits() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("oversize.sqlite");
    let db = firefox_db(&path);
    // Multibyte UTF-8 must be limited in bytes rather than characters.
    firefox_cookie(
        &db,
        "evades.io",
        "session",
        &"é".repeat(MAX_VALUE_BYTES / 2 + 1),
        0,
    );
    assert!(read_firefox(&path).err().unwrap().contains("size limit"));
    db.execute("DELETE FROM moz_cookies", []).unwrap();
    for _ in 0..=MAX_ROWS {
        firefox_cookie(&db, "evades.io", "session", "synthetic", 0);
    }
    assert!(read_firefox(&path).err().unwrap().contains("Too many"));
}

#[test]
fn firefox_profiles_ini_discovers_relative_absolute_and_only_profile_sections() {
    let temp = TempDir::new().unwrap();
    let root = temp.path().join("Mozilla/Firefox");
    let relative = root.join("Profiles/relative/cookies.sqlite");
    let absolute = temp.path().join("absolute/cookies.sqlite");
    drop(firefox_db(&relative));
    drop(firefox_db(&absolute));
    let absolute_directory = absolute.parent().unwrap().to_str().unwrap();
    fs::write(root.join("profiles.ini"), format!("[General]\nPath=ignored\n[Profile0]\nName=synthetic\nIsRelative=1\nPath=Profiles/relative\n[InstallABC]\nDefault=ignored\n[Profile1]\nIsRelative=0\nPath={absolute_directory}\n[Profile2]\nPath=missing\n")).unwrap();
    let profiles = firefox_profiles(&root).unwrap();
    assert_eq!(profiles.len(), 2);
    assert!(matches!(&profiles[0], Profile::Firefox(p) if *p == relative));
    assert!(matches!(&profiles[1], Profile::Firefox(p) if *p == absolute));
}

#[test]
fn chromium_profiles_prefer_network_and_support_old_location() {
    let temp = TempDir::new().unwrap();
    let root = temp.path();
    for suffix in [
        "Default/Network/Cookies",
        "Default/Cookies",
        "Profile 2/Cookies",
        "Profile 1/Network/Cookies",
        "Guest Profile/Cookies",
        "Profile xyz/Cookies",
    ] {
        let path = root.join(suffix);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, []).unwrap();
    }
    let profiles = chromium_profiles(root).unwrap();
    let paths: Vec<_> = profiles
        .iter()
        .map(|p| match p {
            Profile::Chromium { database, .. } => database.clone(),
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(
        paths,
        vec![
            root.join("Default/Network/Cookies"),
            root.join("Profile 1/Network/Cookies"),
            root.join("Profile 2/Cookies")
        ]
    );
}

#[test]
fn chromium_local_state_unwraps_only_dpapi_and_checks_key_size() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("Local State");
    local_state(&path);
    let calls = Cell::new(0);
    let key = chromium_key(&path, &|wrapped| {
        assert_eq!(wrapped, b"synthetic-wrapped-key");
        calls.set(calls.get() + 1);
        Ok(vec![7; 32])
    })
    .unwrap();
    assert_eq!(key.len(), 32);
    assert_eq!(calls.get(), 1);
    assert!(chromium_key(&path, &|_| Ok(vec![0; 31])).is_err());
    for content in [
        "not json",
        r#"{"os_crypt":{}}"#,
        r#"{"os_crypt":{"encrypted_key":"?"}}"#,
        r#"{"os_crypt":{"encrypted_key":"QUJDRA=="}}"#,
    ] {
        fs::write(&path, content).unwrap();
        assert!(chromium_key(&path, &no_dpapi).is_err());
    }
}

#[test]
fn decrypt_chromium_v10_v11_pre24_and_host_bound_24_plus() {
    let key = [7_u8; 32];
    for prefix in [b"v10", b"v11"] {
        for version in [23, 24, 25] {
            let blob = encrypted(prefix, &key, ".evades.io", b"synthetic-value", version);
            assert_eq!(
                decrypt_chromium(&blob, Some(&key), ".evades.io", version, &no_dpapi).unwrap(),
                "synthetic-value"
            );
            if version >= 24 {
                assert!(
                    decrypt_chromium(&blob, Some(&key), "evades.io", version, &no_dpapi)
                        .err()
                        .unwrap()
                        .contains("host hash")
                );
            }
        }
    }
}

#[test]
fn decrypt_chromium_rejects_tampering_truncation_bad_key_utf8_and_bad_hash() {
    let key = [7_u8; 32];
    let blob = encrypted(b"v10", &key, "evades.io", b"synthetic-value", 24);
    let mut tampered = blob.clone();
    *tampered.last_mut().unwrap() ^= 1;
    assert!(decrypt_chromium(&tampered, Some(&key), "evades.io", 24, &no_dpapi).is_err());
    assert!(decrypt_chromium(&blob, Some(&[8_u8; 32]), "evades.io", 24, &no_dpapi).is_err());
    assert!(decrypt_chromium(&blob, Some(&[8_u8; 31]), "evades.io", 24, &no_dpapi).is_err());
    for end in [3, 10, 20, 30] {
        assert!(decrypt_chromium(&blob[..end], Some(&key), "evades.io", 24, &no_dpapi).is_err());
    }
    let invalid_utf8 = encrypted(b"v11", &key, "evades.io", &[0xff], 24);
    assert!(
        decrypt_chromium(&invalid_utf8, Some(&key), "evades.io", 24, &no_dpapi)
            .err()
            .unwrap()
            .contains("UTF-8")
    );
    let missing_hash = encrypted(b"v10", &key, "evades.io", b"short", 23);
    assert!(
        decrypt_chromium(&missing_hash, Some(&key), "evades.io", 24, &no_dpapi)
            .err()
            .unwrap()
            .contains("host hash")
    );
    assert!(decrypt_chromium(b"v99unsupported", None, "evades.io", 24, &no_dpapi).is_err());
}

#[test]
fn decrypt_chromium_legacy_dpapi_also_verifies_host_hash() {
    for version in [23, 24] {
        let unprotect = |wrapped: &[u8]| {
            assert_eq!(wrapped, b"synthetic-legacy-blob");
            let mut plain = Vec::new();
            if version >= 24 {
                plain.extend_from_slice(&Sha256::digest(b"evades.io"));
            }
            plain.extend_from_slice(b"synthetic-legacy-value");
            Ok(plain)
        };
        assert_eq!(
            decrypt_chromium(
                b"synthetic-legacy-blob",
                None,
                "evades.io",
                version,
                &unprotect
            )
            .unwrap(),
            "synthetic-legacy-value"
        );
        if version >= 24 {
            assert!(
                decrypt_chromium(
                    b"synthetic-legacy-blob",
                    None,
                    ".evades.io",
                    version,
                    &unprotect
                )
                .is_err()
            );
        }
    }
}

#[test]
fn read_chromium_decrypts_synthetic_database_and_unwraps_key_once() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("Network/Cookies");
    let state = temp.path().join("Local State");
    let db = chromium_db(&path, 24);
    let key = [7_u8; 32];
    local_state(&state);
    for (name, value) in [
        ("session", "synthetic-session"),
        ("csrf_token", "synthetic-csrf"),
    ] {
        chromium_cookie(
            &db,
            ".evades.io",
            name,
            "",
            &encrypted(b"v10", &key, ".evades.io", value.as_bytes(), 24),
        );
    }
    chromium_cookie(
        &db,
        "evades.io.attacker.invalid",
        "session",
        "",
        b"v20do-not-read",
    );
    chromium_cookie(&db, "evades.io", "unwanted", "", b"v20do-not-read");
    let calls = Cell::new(0);
    let cookies = read_chromium(&path, &state, &|wrapped| {
        assert_eq!(wrapped, b"synthetic-wrapped-key");
        calls.set(calls.get() + 1);
        Ok(key.to_vec())
    })
    .unwrap_or_else(|_| panic!("synthetic Chromium import failed"));
    assert_eq!(calls.get(), 1);
    assert_eq!(cookies.session, "synthetic-session");
    assert_eq!(cookies.csrf_token, "synthetic-csrf");
}

#[test]
fn read_chromium_plaintext_needs_no_local_state_or_dpapi() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("Cookies");
    let db = chromium_db(&path, 24);
    chromium_cookie(&db, "evades.io", "session", "synthetic-session", &[]);
    chromium_cookie(&db, "evades.io", "csrf_token", "synthetic-csrf", &[]);
    let cookies = read_chromium(&path, &temp.path().join("absent"), &no_dpapi)
        .unwrap_or_else(|_| panic!("plaintext import failed"));
    assert_eq!(cookies.session, "synthetic-session");
    assert_eq!(cookies.csrf_token, "synthetic-csrf");
}

#[test]
fn read_chromium_v20_explicitly_rejected_without_key_access_or_dpapi() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("Cookies");
    let db = chromium_db(&path, 24);
    chromium_cookie(&db, "evades.io", "session", "", b"v20synthetic-app-bound");
    let error = read_chromium(&path, &temp.path().join("does-not-exist"), &no_dpapi)
        .err()
        .unwrap();
    assert!(error.contains("app-bound (v20)"));
    assert!(error.contains("Firefox or manual"));
    assert!(
        decrypt_chromium(b"v20", None, "evades.io", 24, &no_dpapi)
            .err()
            .unwrap()
            .contains("v20")
    );
}

#[test]
fn extract_auto_falls_back_to_other_synthetic_profiles_and_keeps_v20_error() {
    let temp = TempDir::new().unwrap();
    let chromium = temp.path().join("Cookies");
    let firefox = temp.path().join("cookies.sqlite");
    chromium_cookie(
        &chromium_db(&chromium, 24),
        "evades.io",
        "session",
        "",
        b"v20synthetic",
    );
    let db = firefox_db(&firefox);
    firefox_cookie(&db, "evades.io", "session", "synthetic-session", 0);
    firefox_cookie(&db, "evades.io", "csrf_token", "synthetic-csrf", 0);
    let candidates = || {
        vec![
            Profile::Chromium {
                database: chromium.clone(),
                local_state: temp.path().join("missing"),
            },
            Profile::Firefox(firefox.clone()),
        ]
    };
    assert!(extract_with(Browser::Auto, true, |_| Ok(candidates()), &no_dpapi).is_ok());
    db.execute("DELETE FROM moz_cookies", []).unwrap();
    assert!(
        extract_with(Browser::Auto, true, |_| Ok(candidates()), &no_dpapi)
            .err()
            .unwrap()
            .contains("v20")
    );
}

#[test]
fn read_chromium_limits_rows_plaintext_and_encrypted_bytes() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("Cookies");
    let db = chromium_db(&path, 24);
    chromium_cookie(
        &db,
        "evades.io",
        "session",
        &"x".repeat(MAX_VALUE_BYTES + 1),
        &[],
    );
    assert!(
        read_chromium(&path, Path::new("not-accessed"), &no_dpapi)
            .err()
            .unwrap()
            .contains("size limit")
    );
    db.execute("DELETE FROM cookies", []).unwrap();
    chromium_cookie(
        &db,
        "evades.io",
        "session",
        "",
        &vec![0; MAX_ENCRYPTED_BYTES + 1],
    );
    assert!(
        read_chromium(&path, Path::new("not-accessed"), &no_dpapi)
            .err()
            .unwrap()
            .contains("size limit")
    );
    db.execute("DELETE FROM cookies", []).unwrap();
    for _ in 0..=MAX_ROWS {
        chromium_cookie(&db, "evades.io", "session", "synthetic", &[]);
    }
    assert!(
        read_chromium(&path, Path::new("not-accessed"), &no_dpapi)
            .err()
            .unwrap()
            .contains("Too many")
    );
}

#[test]
fn open_database_is_read_only_never_creates_missing_database_and_has_busy_timeout() {
    let temp = TempDir::new().unwrap();
    let missing = temp.path().join("missing.sqlite");
    assert!(open_database(&missing).is_err());
    assert!(!missing.exists());
    let path = temp.path().join("cookies.sqlite");
    drop(firefox_db(&path));
    let db = open_database(&path).unwrap();
    assert!(
        db.execute("CREATE TABLE must_not_exist (value TEXT)", [])
            .is_err()
    );
    let timeout: i64 = db
        .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
        .unwrap();
    assert_eq!(timeout, 250);
}

#[test]
fn read_firefox_reads_committed_wal_without_copying_database() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("cookies.sqlite");
    let db = firefox_db(&path);
    db.pragma_update(None, "journal_mode", "WAL").unwrap();
    firefox_cookie(&db, "evades.io", "session", "synthetic-session", 0);
    firefox_cookie(&db, "evades.io", "csrf_token", "synthetic-csrf", 0);
    let before: Vec<_> = fs::read_dir(temp.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert!(read_firefox(&path).is_ok());
    let after: Vec<_> = fs::read_dir(temp.path())
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(before, after);
}

#[test]
fn bounded_metadata_and_error_messages_do_not_echo_profile_contents_or_secrets() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("metadata");
    fs::write(&path, b"synthetic-secret-marker").unwrap();
    assert!(read_bounded(&path, 4).err().unwrap().contains("size limit"));
    fs::write(&path, b"synthetic-secret-marker invalid JSON").unwrap();
    let error = chromium_key(&path, &no_dpapi).err().unwrap();
    assert!(!error.contains("synthetic-secret-marker"));
    let error = decrypt_chromium(b"legacy", None, "evades.io", 23, &|_| {
        Err("synthetic-secret-marker".into())
    })
    .err()
    .unwrap();
    assert!(!error.contains("synthetic-secret-marker"));
    assert!(value_string(b"synthetic\r\nvalue".to_vec()).is_err());
}

#[cfg(not(windows))]
#[test]
fn extract_consent_on_unsupported_platform_refuses_without_profile_discovery() {
    assert!(
        extract(Browser::Auto, true)
            .err()
            .unwrap()
            .contains("only on Windows")
    );
}

#[test]
fn read_firefox_locked_database_returns_safe_error() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("cookies.sqlite");
    let writer = firefox_db(&path);
    writer.execute_batch("BEGIN EXCLUSIVE").unwrap();
    let error = read_firefox(&path).err().unwrap();
    assert_eq!(error, DB_ERROR);
    writer.execute_batch("ROLLBACK").unwrap();
}

#[test]
fn read_chromium_requires_valid_bounded_metadata_version() {
    let temp = TempDir::new().unwrap();
    let path = temp.path().join("Cookies");
    let db = chromium_db(&path, 24);
    for version in ["", "not-a-version", "-1", &"9".repeat(1024)] {
        db.execute("UPDATE meta SET value = ?1", [version]).unwrap();
        let error = read_chromium(&path, &temp.path().join("absent"), &no_dpapi)
            .err()
            .unwrap();
        assert!(error.contains("version"));
        assert!(!error.contains("not-a-version"));
    }
    db.execute("DELETE FROM meta", []).unwrap();
    assert!(
        read_chromium(&path, &temp.path().join("absent"), &no_dpapi)
            .err()
            .unwrap()
            .contains("version")
    );
}

#[test]
fn firefox_profiles_ini_rejects_invalid_path_type_and_excessive_profile_count() {
    let temp = TempDir::new().unwrap();
    for content in [
        "[Profile0]\nIsRelative=2\nPath=unused\n",
        "[Profile0]\nIsRelative=0\nPath=relative-path\n",
    ] {
        fs::write(temp.path().join("profiles.ini"), content).unwrap();
        assert!(firefox_profiles(temp.path()).is_err());
    }
    let mut content = String::new();
    for index in 0..=MAX_PROFILES {
        content.push_str(&format!("[Profile{index}]\nPath=unused\n"));
    }
    fs::write(temp.path().join("profiles.ini"), content).unwrap();
    assert!(
        firefox_profiles(temp.path())
            .err()
            .unwrap()
            .contains("Too many")
    );
}
