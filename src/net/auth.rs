//! Native HTTPS authentication and DPAPI-only session persistence.
//! No error returned by this module includes response bodies, cookies or credentials.
use crate::net::{AccountInfo, Auth, Region, ServerInfo};
use reqwest::blocking::Client;
use reqwest::header::{
    ACCEPT, COOKIE, HeaderMap, HeaderValue, ORIGIN, REFERER, SET_COOKIE, USER_AGENT,
};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, SystemTime};

pub(crate) const USER_AGENT_VALUE: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/120.0 Safari/537.36";
const HTTP_BODY_LIMIT: u64 = 2 * 1024 * 1024;
const CACHE_LIMIT: u64 = 64 * 1024;
const COOKIE_LIMIT: usize = 16 * 1024;

#[derive(Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct Cookies {
    pub(crate) session: String,
    pub(crate) csrf_token: String,
}
impl Cookies {
    fn unquoted_value(value: &str) -> Option<&str> {
        let value = value.trim();
        if value.starts_with('"') || value.ends_with('"') {
            value.strip_prefix('"')?.strip_suffix('"')
        } else {
            Some(value)
        }
    }
    fn valid_value(value: &str) -> bool {
        !value.is_empty()
            && value.len() <= COOKIE_LIMIT
            && value
                .bytes()
                .all(|b| matches!(b, 0x21 | 0x23..=0x2b | 0x2d..=0x3a | 0x3c..=0x5b | 0x5d..=0x7e))
    }
    fn validate_present(&self) -> Result<(), String> {
        if !self.session.is_empty() && !Self::valid_value(&self.session) {
            return Err("invalid session cookie syntax or size".into());
        }
        if !self.csrf_token.is_empty() && !Self::valid_value(&self.csrf_token) {
            return Err("invalid CSRF cookie syntax or size".into());
        }
        Ok(())
    }
    fn validate(&self) -> Result<(), String> {
        self.validate_present()?;
        if self.session.is_empty() || self.csrf_token.is_empty() {
            return Err("both session and CSRF cookies are required".into());
        }
        Ok(())
    }
    // Discovery/bootstrap can seed either cookie before authentication. Ordinary
    // HTTP must send the valid cookies available, without requiring a full pair.
    fn request_header(&self) -> Result<Option<HeaderValue>, String> {
        self.validate_present()?;
        let raw = match (self.session.is_empty(), self.csrf_token.is_empty()) {
            (true, true) => return Ok(None),
            (false, true) => format!("session={}", self.session),
            (true, false) => format!("csrf_token={}", self.csrf_token),
            (false, false) => format!("session={}; csrf_token={}", self.session, self.csrf_token),
        };
        let mut value = HeaderValue::from_str(&raw).map_err(|_| "invalid cookie header")?;
        value.set_sensitive(true);
        Ok(Some(value))
    }
    pub(crate) fn header(&self) -> Result<HeaderValue, String> {
        self.validate()?;
        self.request_header()?
            .ok_or_else(|| "both session and CSRF cookies are required".into())
    }
    fn store(&mut self, headers: &HeaderMap) -> Result<(), String> {
        for value in headers.get_all(SET_COOKIE) {
            let mut parts = value
                .to_str()
                .map_err(|_| "invalid authentication cookies")?
                .split(';');
            let pair = parts.next().unwrap_or("");
            if let Some((name, value)) = pair.split_once('=') {
                let slot = match name.trim() {
                    "session" => &mut self.session,
                    "csrf_token" => &mut self.csrf_token,
                    _ => continue,
                };
                // RFC6265 quotes are syntax, not part of the opaque token.
                let value = Self::unquoted_value(value).ok_or("invalid authentication cookies")?;
                if !value.is_empty() && !Self::valid_value(value) {
                    return Err("invalid authentication cookies".into());
                }
                let mut max_age_expired = None;
                let mut expires = None;
                for attribute in parts {
                    if let Some((name, attribute)) = attribute.trim().split_once('=') {
                        let attribute = attribute.trim();
                        if name.trim().eq_ignore_ascii_case("Max-Age") {
                            let digits = attribute.strip_prefix('-').unwrap_or(attribute);
                            if !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()) {
                                // Only the sign/zero matters; avoid overflow on
                                // valid arbitrarily large positive lifetimes.
                                max_age_expired = Some(
                                    attribute.starts_with('-') || digits.bytes().all(|b| b == b'0'),
                                );
                            }
                        } else if name.trim().eq_ignore_ascii_case("Expires")
                            && let Ok(date) = httpdate::parse_http_date(attribute)
                        {
                            expires = Some(date);
                        }
                    }
                }
                let expired = max_age_expired
                    .unwrap_or_else(|| expires.is_some_and(|date| date <= SystemTime::now()));
                if value.is_empty() || expired {
                    slot.clear();
                } else {
                    *slot = value.to_owned();
                }
            }
        }
        Ok(())
    }
}

/// Serializes the small cache commit with explicit logout invalidation. The
/// invalidated flag survives UI Drop through the worker's shared ownership.
pub(crate) struct SessionCache {
    directory: PathBuf,
    invalidated: Mutex<bool>,
}
impl SessionCache {
    pub(crate) fn new(directory: PathBuf) -> Self {
        Self {
            directory,
            invalidated: Mutex::new(false),
        }
    }
    fn save(&self, cookies: &Cookies) -> Result<(), String> {
        let invalidated = self
            .invalidated
            .lock()
            .map_err(|_| "session cache unavailable")?;
        if *invalidated {
            return Err("session cache invalidated".into());
        }
        // Only DPAPI and <=64KiB cache I/O occur under this gate, never HTTP.
        save_cache(&self.directory, cookies)
    }
    pub(crate) fn invalidate(&self) -> Result<(), String> {
        let mut invalidated = self
            .invalidated
            .lock()
            .map_err(|_| "session cache unavailable")?;
        *invalidated = true;
        let mut failed = false;
        for name in ["session.dpapi", "session.dpapi.tmp"] {
            match fs::remove_file(self.directory.join(name)) {
                Ok(()) => (),
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
                Err(_) => failed = true,
            }
        }
        if failed {
            Err("cannot remove session cache".into())
        } else {
            Ok(())
        }
    }
}

pub(crate) struct Http {
    client: Client,
    cache: Option<Arc<SessionCache>>,
    base: reqwest::Url,
    pub(crate) cookies: Cookies,
    cancel: Arc<AtomicBool>,
}
impl Http {
    pub(crate) fn new(cancel: Arc<AtomicBool>, cache: Arc<SessionCache>) -> Result<Self, String> {
        let mut http = Self::with_base("https://evades.io", cancel)?;
        http.cache = Some(cache);
        Ok(http)
    }
    #[cfg(test)]
    pub(crate) fn fixture_cache(&mut self, cache: Arc<SessionCache>) {
        self.cache = Some(cache);
    }
    #[cfg(test)]
    pub(crate) fn fixture(base: &str, cancel: Arc<AtomicBool>) -> Self {
        Self::with_base(base, cancel).unwrap()
    }
    fn with_base(base: &str, cancel: Arc<AtomicBool>) -> Result<Self, String> {
        let base = reqwest::Url::parse(base).map_err(|_| "invalid authentication host")?;
        // Redirects must never carry credentials to a different origin. Explicitly
        // disable environment proxies as well: authentication is direct HTTPS.
        let client = Client::builder()
            .https_only(base.scheme() == "https")
            .no_proxy()
            .redirect(reqwest::redirect::Policy::none())
            .connect_timeout(Duration::from_secs(5))
            .timeout(Duration::from_secs(10))
            .build()
            .map_err(|_| "cannot initialize HTTPS")?;
        Ok(Self {
            client,
            cache: None,
            base,
            cookies: Cookies::default(),
            cancel,
        })
    }
    fn check_cancel(&self) -> Result<(), String> {
        if self.cancel.load(Ordering::Acquire) {
            Err("connection cancelled".into())
        } else {
            Ok(())
        }
    }
    fn headers(&self, write: bool) -> Result<HeaderMap, String> {
        let mut headers = HeaderMap::new();
        let origin = self.base.origin().ascii_serialization();
        headers.insert(ACCEPT, HeaderValue::from_static("application/json"));
        headers.insert(
            ORIGIN,
            HeaderValue::from_str(&origin).map_err(|_| "invalid origin")?,
        );
        headers.insert(
            REFERER,
            HeaderValue::from_str(&format!("{origin}/")).map_err(|_| "invalid origin")?,
        );
        headers.insert(USER_AGENT, HeaderValue::from_static(USER_AGENT_VALUE));
        if let Some(value) = self.cookies.request_header()? {
            headers.insert(COOKIE, value);
        }
        if write {
            headers.insert(
                "X-Requested-With",
                HeaderValue::from_static("XMLHttpRequest"),
            );
            if !self.cookies.csrf_token.is_empty() {
                let mut csrf = HeaderValue::from_str(&self.cookies.csrf_token)
                    .map_err(|_| "invalid CSRF cookie")?;
                csrf.set_sensitive(true);
                headers.insert("X-CSRF-Token", csrf);
            }
        }
        Ok(headers)
    }
    fn request(&mut self, url: reqwest::Url, body: Option<Value>) -> Result<(u16, Value), String> {
        self.check_cancel()?;
        if url.origin() != self.base.origin() {
            return Err("invalid authentication origin".into());
        }
        let write = body.is_some();
        let mut request = if write {
            self.client.post(url)
        } else {
            self.client.get(url)
        };
        request = request.headers(self.headers(write)?);
        if let Some(body) = body {
            request = request.json(&body);
        }
        let response = request.send().map_err(|_| "HTTPS request failed")?;
        self.check_cancel()?;
        let status = response.status().as_u16();
        self.cookies.store(response.headers())?;
        if response
            .content_length()
            .is_some_and(|n| n > HTTP_BODY_LIMIT)
        {
            return Err("HTTPS response too large".into());
        }
        let mut bytes = Vec::new();
        response
            .take(HTTP_BODY_LIMIT + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| "HTTPS response failed")?;
        self.check_cancel()?;
        if bytes.len() as u64 > HTTP_BODY_LIMIT {
            return Err("HTTPS response too large".into());
        }
        let body = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
        Ok((status, body))
    }
    fn api(&mut self, path: &str, body: Option<Value>) -> Result<(u16, Value), String> {
        let url = self.base.join(path).map_err(|_| "invalid API path")?;
        self.request(url, body)
    }
    pub(crate) fn servers(&mut self) -> Result<Vec<ServerInfo>, String> {
        let (status, body) = self.api("/api/game/list", None)?;
        if status != 200 {
            return Err("server discovery failed".into());
        }
        Ok(flatten_servers(&body))
    }
    pub(crate) fn authenticate(
        &mut self,
        auth: Auth,
        data_dir: &Path,
    ) -> Result<(String, bool), String> {
        let (path, body, fallback_name, guest) = match auth {
            Auth::Credentials { username, password } => {
                if username.is_empty() || username.len() > 256 || password.len() > COOKIE_LIMIT {
                    return Err("invalid credential length".into());
                }
                (
                    "/api/auth/login",
                    json!({"username": username, "password": password, "captchaToken": null}),
                    username,
                    false,
                )
            }
            Auth::Guest => (
                "/api/auth/guest",
                json!({"captchaToken": null}),
                String::new(),
                true,
            ),
            Auth::Local => return Err("Local Network does not use official authentication".into()),
            Auth::Cached => {
                self.cookies = load_cache(data_dir)?;
                ("/api/auth/check", json!({}), String::new(), false)
            }
            Auth::ExplicitCookies {
                session,
                csrf_token,
            } => {
                // Accept raw values or their browser-exported DQUOTE wrapper,
                // preserving '=' padding and rejecting malformed token syntax.
                self.cookies = Cookies {
                    session: Cookies::unquoted_value(&session)
                        .ok_or("invalid session cookie syntax or size")?
                        .to_owned(),
                    csrf_token: Cookies::unquoted_value(&csrf_token)
                        .ok_or("invalid CSRF cookie syntax or size")?
                        .to_owned(),
                };
                self.cookies.validate()?;
                ("/api/auth/check", json!({}), String::new(), false)
            }
        };
        let (status, body) = self.api(path, Some(body))?;
        if status != 200 {
            return Err(match status {
                429 => "authentication rate limited",
                400 | 403 => "authentication rejected; captcha or fresh cookies may be required",
                401 => "authentication rejected",
                _ => "authentication failed",
            }
            .into());
        }
        // The browser treats presence of `error` as failure even with HTTP200
        // and even when its value is null/false. Never expose that remote value.
        if body.get("error").is_some() {
            self.cookies = Cookies::default();
            return Err("authentication rejected by server".into());
        }
        self.cookies.validate()?;
        let name = body
            .get("username")
            .or_else(|| body.get("name"))
            .and_then(Value::as_str)
            .filter(|s| s.len() <= 256)
            .unwrap_or(&fallback_name)
            .to_owned();
        let guest = body
            .get("isGuest")
            .and_then(Value::as_bool)
            .unwrap_or(guest);
        Ok((name, guest))
    }
    pub(crate) fn progress(&mut self, account: &mut AccountInfo) -> Result<(), String> {
        let (status, me) = self.api("/api/account", None)?;
        if status != 200 {
            return Err("account progress unavailable".into());
        }
        let username = me
            .get("username")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty() && s.len() <= 256)
            .ok_or("account progress unavailable")?;
        let mut url = self.base.clone();
        // A path segment, not string interpolation: slash, ?, # and Unicode in
        // a username cannot alter the endpoint or leak cookies to another host.
        url.path_segments_mut()
            .map_err(|_| "invalid profile URL")?
            .clear()
            .extend(["api", "account", username]);
        let (status, profile) = self.request(url, None)?;
        if status != 200 {
            return Err("account progress unavailable".into());
        }
        let progress = parse_progress(&profile)?;
        // Commit only a complete, valid snapshot. A transient malformed profile
        // must not erase unlock progress or change identity/guest state.
        account.username = username.to_owned();
        account.guest = me.get("isGuest").and_then(Value::as_bool).unwrap_or(false);
        account.progress = progress;
        Ok(())
    }
    pub(crate) fn save(&self, dir: &Path) -> Result<(), String> {
        self.check_cancel()?;
        match &self.cache {
            Some(cache) => cache.save(&self.cookies),
            None => save_cache(dir, &self.cookies),
        }
    }
}

fn parse_progress(profile: &Value) -> Result<BTreeMap<String, u32>, String> {
    let stats = profile
        .get("stats")
        .filter(|stats| stats.is_object())
        .unwrap_or(profile);
    let highest = stats
        .get("highest_area_achieved")
        .and_then(Value::as_object)
        .ok_or("account progress unavailable")?;
    Ok(highest
        .iter()
        .filter(|(key, _)| key.len() <= 256)
        .map(|(key, value)| {
            let n = value
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .or_else(|| value.as_str().and_then(|s| s.parse::<u32>().ok()))
                .unwrap_or(0);
            (key.clone(), n)
        })
        .collect())
}
fn flatten_servers(payload: &Value) -> Vec<ServerInfo> {
    let Some(groups) = payload.get("servers").and_then(Value::as_object) else {
        return Vec::new();
    };
    let mut result = Vec::new();
    for (region, group) in groups {
        let Ok(region) = region.parse::<Region>() else {
            continue;
        };
        let Some(group) = group.as_object() else {
            continue;
        };
        for (key, value) in group {
            let Ok(backend_index) = key.parse::<u32>() else {
                continue;
            };
            if backend_index == u32::MAX {
                continue;
            }
            let number = |key: &str| {
                value
                    .get(key)
                    .and_then(Value::as_u64)
                    .and_then(|n| u32::try_from(n).ok())
                    .unwrap_or(0)
            };
            result.push(ServerInfo {
                region,
                backend_index,
                game_index: 0,
                label: format!("{} {}", region.as_str(), backend_index + 1),
                connected: number("connected"),
                capacity: number("capacity"),
            });
        }
    }
    result.sort_by_key(|s| (s.region.as_str(), s.backend_index));
    result
}
fn load_cache(dir: &Path) -> Result<Cookies, String> {
    if !cfg!(windows) {
        return Err("DPAPI session cache requires Windows".into());
    }
    let file =
        fs::File::open(dir.join("session.dpapi")).map_err(|_| "session cache unavailable")?;
    let mut encrypted = Vec::new();
    file.take(CACHE_LIMIT + 1)
        .read_to_end(&mut encrypted)
        .map_err(|_| "session cache unreadable")?;
    if encrypted.len() as u64 > CACHE_LIMIT {
        return Err("session cache too large".into());
    }
    let mut plaintext =
        crate::credentials::decrypt(&encrypted).map_err(|_| "cannot decrypt session cache")?;
    let decoded = if plaintext.len() as u64 > CACHE_LIMIT {
        Err("session cache too large".into())
    } else {
        serde_json::from_slice::<Cookies>(&plaintext)
            .map_err(|_| "invalid session cache".to_owned())
    };
    plaintext.fill(0);
    let cookies = decoded?;
    cookies.validate()?;
    Ok(cookies)
}
fn save_cache(dir: &Path, cookies: &Cookies) -> Result<(), String> {
    if !cfg!(windows) {
        return Err("DPAPI session cache requires Windows".into());
    }
    cookies.validate()?;
    let mut plaintext = serde_json::to_vec(cookies).map_err(|_| "cannot encode session cache")?;
    let encrypted =
        crate::credentials::encrypt(&plaintext).map_err(|_| "cannot encrypt session cache");
    plaintext.fill(0);
    let encrypted = encrypted?;
    if encrypted.len() as u64 > CACHE_LIMIT {
        return Err("session cache too large".into());
    }
    fs::create_dir_all(dir).map_err(|_| "cannot create session directory")?;
    let temp = dir.join("session.dpapi.tmp");
    // Exactly one admitted worker writes the cache. A leftover file from a crash
    // is removed before create_new; only ciphertext is ever written to disk.
    match fs::remove_file(&temp) {
        Ok(()) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => (),
        Err(_) => return Err("cannot prepare session cache".into()),
    }
    let result = (|| {
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temp)
            .map_err(|_| "cannot create session cache")?;
        file.write_all(&encrypted)
            .and_then(|_| file.sync_all())
            .map_err(|_| "cannot write session cache")?;
        drop(file);
        fs::rename(&temp, dir.join("session.dpapi")).map_err(|_| "cannot replace session cache")?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

#[cfg(test)]
#[path = "../../test-support/fixtures.rs"]
pub(crate) mod fixtures;
#[cfg(test)]
#[path = "tests/auth.rs"]
mod tests;
