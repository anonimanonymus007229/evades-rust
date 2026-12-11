//! Explicit-consent, native Windows browser cookie import. No subprocesses.
//! Call `extract` on an owned background thread after affirmative UI consent.
use aes_gcm::{Aes256Gcm, KeyInit, Nonce, aead::Aead};
use base64::{Engine, engine::general_purpose::STANDARD};
use rusqlite::{Connection, OpenFlags};
use sha2::{Digest, Sha256};
use std::{
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    time::Duration,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Browser {
    Auto,
    Firefox,
    Chrome,
    Edge,
    Brave,
}

// Deliberately not Debug: these fields are authentication secrets.
pub struct Cookies {
    pub session: String,
    pub csrf_token: String,
}

const MAX_VALUE_BYTES: usize = 16 * 1024;
const MAX_ENCRYPTED_BYTES: usize = MAX_VALUE_BYTES + 64;
const MAX_ROWS: usize = 64;
const MAX_PROFILES: usize = 128;
const CONSENT_ERROR: &str = "Explicit consent is required before reading browser cookies.";
const APP_BOUND_ERROR: &str = "Chromium app-bound (v20) cookies are unsupported outside the browser. Use Firefox or manual cookie import; OS security will not be bypassed.";
const DB_ERROR: &str = "Cannot read browser cookie database. Close the browser and retry, or use manual cookie import.";

type Unprotect<'a> = dyn Fn(&[u8]) -> Result<Vec<u8>, String> + 'a;

enum Profile {
    Firefox(PathBuf),
    Chromium {
        database: PathBuf,
        local_state: PathBuf,
    },
}

/// Refuses before environment, profile, or filesystem access unless consent is true.
/// Both cookies must come from a single profile. No partial authentication result.
pub fn extract(browser: Browser, consent: bool) -> Result<Cookies, String> {
    extract_with(browser, consent, discover, &platform_unprotect)
}

fn extract_with(
    browser: Browser,
    consent: bool,
    discover: impl FnOnce(Browser) -> Result<Vec<Profile>, String>,
    unprotect: &Unprotect<'_>,
) -> Result<Cookies, String> {
    if !consent {
        return Err(CONSENT_ERROR.into());
    }
    let profiles = discover(browser)?;
    let mut failure = "No evades.io session and csrf_token cookies found. Log in in your browser, or use manual cookie import.".to_owned();
    let mut app_bound = false;
    for profile in profiles {
        let result = match profile {
            Profile::Firefox(database) => read_firefox(&database),
            Profile::Chromium {
                database,
                local_state,
            } => read_chromium(&database, &local_state, unprotect),
        };
        match result {
            Ok(cookies) => return Ok(cookies),
            Err(error) => {
                app_bound |= error == APP_BOUND_ERROR;
                failure = error;
            }
        }
    }
    Err(if app_bound {
        APP_BOUND_ERROR.into()
    } else {
        failure
    })
}

fn platform_unprotect(bytes: &[u8]) -> Result<Vec<u8>, String> {
    #[cfg(windows)]
    {
        crate::credentials::decrypt(bytes).map_err(|_| "Windows DPAPI decryption failed.".into())
    }
    #[cfg(not(windows))]
    {
        let _ = bytes;
        Err("Browser cookie DPAPI decryption is only supported on Windows.".into())
    }
}

fn discover(browser: Browser) -> Result<Vec<Profile>, String> {
    #[cfg(not(windows))]
    {
        let _ = browser;
        Err("Native browser cookie import is currently supported only on Windows. Use manual cookie import on Linux/macOS.".into())
    }
    #[cfg(windows)]
    {
        let order: &[Browser] = match browser {
            Browser::Auto => &[
                Browser::Chrome,
                Browser::Edge,
                Browser::Brave,
                Browser::Firefox,
            ],
            Browser::Firefox => &[Browser::Firefox],
            Browser::Chrome => &[Browser::Chrome],
            Browser::Edge => &[Browser::Edge],
            Browser::Brave => &[Browser::Brave],
        };
        let mut profiles = Vec::new();
        for browser in order {
            let found = if *browser == Browser::Firefox {
                std::env::var_os("APPDATA")
                    .map(|root| firefox_profiles(&PathBuf::from(root).join("Mozilla/Firefox")))
            } else {
                let suffix = match browser {
                    Browser::Chrome => "Google/Chrome/User Data",
                    Browser::Edge => "Microsoft/Edge/User Data",
                    Browser::Brave => "BraveSoftware/Brave-Browser/User Data",
                    _ => unreachable!(),
                };
                std::env::var_os("LOCALAPPDATA")
                    .map(|root| chromium_profiles(&PathBuf::from(root).join(suffix)))
            };
            // A malformed installation must not prevent Auto trying other browsers.
            if let Some(Ok(found)) = found {
                profiles.extend(found);
            }
        }
        Ok(profiles)
    }
}

fn read_bounded(path: &Path, max: usize) -> Result<Vec<u8>, String> {
    let file = File::open(path).map_err(|_| "Cannot open browser metadata.".to_owned())?;
    let mut bytes = Vec::new();
    file.take((max + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read browser metadata.".to_owned())?;
    if bytes.len() > max {
        return Err("Browser metadata exceeds the import size limit.".into());
    }
    Ok(bytes)
}

fn firefox_profiles(root: &Path) -> Result<Vec<Profile>, String> {
    let bytes = read_bounded(&root.join("profiles.ini"), 128 * 1024)?;
    let ini =
        std::str::from_utf8(&bytes).map_err(|_| "Invalid Firefox profiles.ini.".to_owned())?;
    let mut sections = Vec::new();
    let mut current: Option<(Option<String>, bool)> = None;
    for raw in ini.lines().chain(std::iter::once("[end]")) {
        let line = raw.trim().trim_start_matches('\u{feff}');
        if line.starts_with('[') && line.ends_with(']') {
            if let Some(profile) = current.take() {
                sections.push(profile);
                if sections.len() > MAX_PROFILES {
                    return Err("Too many Firefox profiles.".into());
                }
            }
            let section = &line[1..line.len() - 1];
            if section
                .strip_prefix("Profile")
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
            {
                current = Some((None, true));
            }
        } else if let Some((path, relative)) = current.as_mut() {
            if let Some(value) = line.strip_prefix("Path=") {
                *path = Some(value.to_owned());
            } else if let Some(value) = line.strip_prefix("IsRelative=") {
                *relative = match value {
                    "1" => true,
                    "0" => false,
                    _ => return Err("Invalid Firefox profile path type.".into()),
                };
            }
        }
    }
    let mut profiles = Vec::new();
    for (path, relative) in sections {
        if let Some(path) = path.filter(|p| !p.is_empty()) {
            let path = PathBuf::from(path);
            if !relative && !path.is_absolute() {
                return Err("Firefox absolute profile path is not absolute.".into());
            }
            let database = if relative { root.join(path) } else { path }.join("cookies.sqlite");
            if database.is_file() {
                profiles.push(Profile::Firefox(database));
            }
        }
    }
    Ok(profiles)
}

fn chromium_profiles(root: &Path) -> Result<Vec<Profile>, String> {
    let entries =
        std::fs::read_dir(root).map_err(|_| "Cannot list Chromium profiles.".to_owned())?;
    let mut names = vec!["Default".to_owned()];
    for entry in entries {
        let entry = entry.map_err(|_| "Cannot list Chromium profiles.".to_owned())?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        if name
            .strip_prefix("Profile ")
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        {
            names.push(name.to_owned());
            if names.len() > MAX_PROFILES {
                return Err("Too many Chromium profiles.".into());
            }
        }
    }
    names[1..].sort();
    let mut profiles = Vec::new();
    for name in names {
        for suffix in ["Network/Cookies", "Cookies"] {
            let database = root.join(&name).join(suffix);
            if database.is_file() {
                profiles.push(Profile::Chromium {
                    database,
                    local_state: root.join("Local State"),
                });
                break;
            }
        }
    }
    Ok(profiles)
}

fn open_database(path: &Path) -> Result<Connection, String> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(|_| DB_ERROR.to_owned())?;
    db.busy_timeout(Duration::from_millis(250))
        .map_err(|_| DB_ERROR.to_owned())?;
    Ok(db)
}

fn finish(session: String, csrf_token: String) -> Result<Cookies, String> {
    if session.is_empty() {
        return Err(
            "Missing evades.io session cookie in this profile. Log in or use manual cookie import."
                .into(),
        );
    }
    if csrf_token.is_empty() {
        return Err("Missing evades.io csrf_token cookie in this profile. Log in or use manual cookie import.".into());
    }
    Ok(Cookies {
        session,
        csrf_token,
    })
}

fn value_string(value: Vec<u8>) -> Result<String, String> {
    if value.len() > MAX_VALUE_BYTES {
        return Err("Cookie exceeds the import size limit.".into());
    }
    let text = String::from_utf8(value).map_err(|_| "Cookie is not valid UTF-8.".to_owned())?;
    if text.chars().any(char::is_control) {
        return Err("Cookie contains invalid control characters.".into());
    }
    Ok(text)
}

fn read_firefox(path: &Path) -> Result<Cookies, String> {
    let db = open_database(path)?;
    // CASE bounds the materialized value, not just the Rust-side allocation.
    let mut statement = db.prepare(
        "SELECT name, CASE WHEN length(CAST(value AS BLOB)) <= 16384 THEN CAST(value AS BLOB) END
         FROM moz_cookies WHERE host IN ('evades.io', '.evades.io')
         AND name IN ('session', 'csrf_token') ORDER BY lastAccessed DESC, id DESC LIMIT 65"
    ).map_err(|_| DB_ERROR.to_owned())?;
    let mut rows = statement.query([]).map_err(|_| DB_ERROR.to_owned())?;
    let (mut session, mut csrf) = (String::new(), String::new());
    let mut count = 0;
    while let Some(row) = rows.next().map_err(|_| DB_ERROR.to_owned())? {
        count += 1;
        if count > MAX_ROWS {
            return Err("Too many matching browser cookies.".into());
        }
        let name: String = row.get(0).map_err(|_| DB_ERROR.to_owned())?;
        let bytes: Option<Vec<u8>> = row.get(1).map_err(|_| DB_ERROR.to_owned())?;
        let value = value_string(bytes.ok_or("Cookie exceeds the import size limit.")?)?;
        let target = if name == "session" {
            &mut session
        } else {
            &mut csrf
        };
        if target.is_empty() {
            *target = value;
        }
    }
    finish(session, csrf)
}

fn chromium_key(path: &Path, unprotect: &Unprotect<'_>) -> Result<Vec<u8>, String> {
    let bytes = read_bounded(path, 16 * 1024 * 1024)?;
    let state: serde_json::Value =
        serde_json::from_slice(&bytes).map_err(|_| "Invalid Chromium Local State.".to_owned())?;
    let encoded = state
        .pointer("/os_crypt/encrypted_key")
        .and_then(|v| v.as_str())
        .ok_or("Chromium Local State has no encrypted key.")?;
    if encoded.len() > 16 * 1024 {
        return Err("Chromium encrypted key exceeds the size limit.".into());
    }
    let wrapped = STANDARD
        .decode(encoded)
        .map_err(|_| "Invalid Chromium encrypted key encoding.".to_owned())?;
    let wrapped = wrapped
        .strip_prefix(b"DPAPI")
        .ok_or("Chromium key is not DPAPI-wrapped.")?;
    let key = unprotect(wrapped).map_err(|_| "Windows DPAPI key decryption failed.".to_owned())?;
    if key.len() != 32 {
        return Err("Chromium AES key is not 256 bits.".into());
    }
    Ok(key)
}

fn decrypt_chromium(
    blob: &[u8],
    key: Option<&[u8]>,
    host: &str,
    version: i64,
    unprotect: &Unprotect<'_>,
) -> Result<String, String> {
    if blob.len() > MAX_ENCRYPTED_BYTES {
        return Err("Encrypted cookie exceeds the import size limit.".into());
    }
    if blob.starts_with(b"v20") {
        return Err(APP_BOUND_ERROR.into());
    }
    let plaintext = if blob.starts_with(b"v10") || blob.starts_with(b"v11") {
        if blob.len() < 3 + 12 + 16 {
            return Err("Truncated Chromium encrypted cookie.".into());
        }
        let cipher = Aes256Gcm::new_from_slice(key.ok_or("Chromium AES key is unavailable.")?)
            .map_err(|_| "Chromium AES key is not 256 bits.".to_owned())?;
        cipher
            .decrypt(Nonce::from_slice(&blob[3..15]), &blob[15..])
            .map_err(|_| "Chromium cookie authentication failed.".to_owned())?
    } else if blob.starts_with(b"v") {
        return Err(
            "Unsupported Chromium cookie encryption version. Use Firefox or manual cookie import."
                .into(),
        );
    } else {
        unprotect(blob).map_err(|_| "Windows DPAPI cookie decryption failed.".to_owned())?
    };
    let plaintext = if version >= 24 {
        let expected = Sha256::digest(host.as_bytes());
        if plaintext.len() < 32 || plaintext[..32] != expected[..] {
            return Err("Chromium cookie host hash verification failed.".into());
        }
        plaintext[32..].to_vec()
    } else {
        plaintext
    };
    value_string(plaintext)
}

fn read_chromium(
    path: &Path,
    local_state: &Path,
    unprotect: &Unprotect<'_>,
) -> Result<Cookies, String> {
    let db = open_database(path)?;
    // Read schema version and cookies from one consistent read-only snapshot.
    db.execute_batch("BEGIN DEFERRED")
        .map_err(|_| DB_ERROR.to_owned())?;
    let version: String = db
        .query_row(
            "SELECT CASE WHEN length(CAST(value AS BLOB)) <= 20 THEN CAST(value AS TEXT) END FROM meta WHERE key = 'version' LIMIT 1",
            [],
            |row| row.get(0),
        )
        .map_err(|_| "Cannot read Chromium cookie database version.".to_owned())?;
    let version: i64 = version
        .parse()
        .map_err(|_| "Invalid Chromium cookie database version.".to_owned())?;
    if version < 0 {
        return Err("Invalid Chromium cookie database version.".into());
    }
    let mut statement = db.prepare(
        "SELECT host_key, name,
         CASE WHEN length(CAST(value AS BLOB)) <= 16384 THEN CAST(value AS BLOB) END,
         CASE WHEN length(encrypted_value) <= 16448 THEN encrypted_value END
         FROM cookies WHERE host_key IN ('evades.io', '.evades.io')
         AND name IN ('session', 'csrf_token') ORDER BY last_access_utc DESC, creation_utc DESC LIMIT 65"
    ).map_err(|_| DB_ERROR.to_owned())?;
    let mut rows = statement.query([]).map_err(|_| DB_ERROR.to_owned())?;
    let (mut session, mut csrf) = (String::new(), String::new());
    let mut key = None;
    let mut count = 0;
    while let Some(row) = rows.next().map_err(|_| DB_ERROR.to_owned())? {
        count += 1;
        if count > MAX_ROWS {
            return Err("Too many matching browser cookies.".into());
        }
        let host: String = row.get(0).map_err(|_| DB_ERROR.to_owned())?;
        let name: String = row.get(1).map_err(|_| DB_ERROR.to_owned())?;
        let plain: Option<Vec<u8>> = row.get(2).map_err(|_| DB_ERROR.to_owned())?;
        let plain = plain.ok_or("Cookie exceeds the import size limit.")?;
        let value = if !plain.is_empty() {
            value_string(plain)?
        } else {
            let blob: Option<Vec<u8>> = row.get(3).map_err(|_| DB_ERROR.to_owned())?;
            let blob = blob.ok_or("Encrypted cookie exceeds the import size limit.")?;
            // v20 is rejected without accessing Local State or invoking DPAPI.
            if blob.starts_with(b"v20") {
                return Err(APP_BOUND_ERROR.into());
            }
            if key.is_none() && (blob.starts_with(b"v10") || blob.starts_with(b"v11")) {
                key = Some(chromium_key(local_state, unprotect)?);
            }
            decrypt_chromium(&blob, key.as_deref(), &host, version, unprotect)?
        };
        let target = if name == "session" {
            &mut session
        } else {
            &mut csrf
        };
        if target.is_empty() {
            *target = value;
        }
    }
    finish(session, csrf)
}

#[cfg(test)]
#[path = "tests/browser.rs"]
mod tests;
