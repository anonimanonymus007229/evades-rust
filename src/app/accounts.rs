use super::*;

// Exact UTF-8 usernames deliberately remain case/whitespace sensitive. This is
// an opaque cache key, not encryption: guessable usernames can still be hashed.
pub(super) fn credential_cache_dir(root: &std::path::Path, username: &str) -> std::path::PathBuf {
    use sha2::{Digest, Sha256};
    let mut hash = Sha256::new();
    hash.update(b"evades-rust/session-cache/credentials/v1\0");
    hash.update(username.as_bytes());
    root.join("sessions").join(format!("{:x}", hash.finalize()))
}

impl App {
    pub(in crate::app) fn sign_in(&mut self) {
        if self.smoke.is_some() {
            return;
        }
        self.pending_login = Some(SavedLogin {
            username: self.username.clone(),
            password: self.password.clone(),
        });
        let auth = Auth::Credentials {
            username: self.username.clone(),
            password: std::mem::take(&mut self.password),
        };
        self.connect(auth);
    }
    pub(in crate::app) fn complete_credential_login(&mut self, login: &SavedLogin) {
        if self.smoke.is_some() || self.guest {
            return;
        }
        let store = CredentialStore::new(self.paths.clone());
        if self.remember {
            match store.remember(&login.username, &login.password) {
                Ok(()) => {
                    self.accounts.retain(|a| a.username != login.username);
                    self.accounts.insert(0, login.clone());
                    self.accounts.truncate(32);
                }
                Err(e) => self.log(e),
            }
        } else {
            if let Err(e) = store.forget(Some(&login.username)) {
                self.log(e);
            }
            self.accounts.retain(|a| a.username != login.username);
        }
    }
    pub(in crate::app) fn restore_pending_auth(&mut self) {
        match self.session.pending_auth.take() {
            Some(Auth::Credentials { username, password }) => {
                self.username = username;
                clear_secret(&mut self.password);
                self.password = password;
            }
            Some(Auth::ExplicitCookies {
                session,
                csrf_token,
            }) => {
                clear_secret(&mut self.cookie_session);
                clear_secret(&mut self.cookie_csrf);
                self.cookie_session = session;
                self.cookie_csrf = csrf_token;
            }
            _ => {}
        }
        if let Some(mut a) = self.pending_login.take() {
            clear_secret(&mut a.password);
        }
    }
    pub(in crate::app) fn remove_session(&self) -> Result<(), String> {
        if self.smoke.is_some() {
            return Ok(());
        }
        // Admission excludes independent workers for this scope during cleanup.
        crate::net::NativeClient::invalidate_cache(&self.session_cache_dir)
    }
    pub(in crate::app) fn logout(&mut self) {
        self.session.pending_auth = None;
        self.resume_play = false;
        // Invalidation is a cache-only gate, not a network join. The worker
        // owns it, so no in-flight save can resurrect a logged-out session.
        let result = if self.smoke.is_some() {
            Ok(())
        } else if let Some(worker_result) = self.session.logout_transport() {
            if self.active_session_cache_dir.as_ref() != Some(&self.session_cache_dir) {
                // A newly selected account may still be waiting for the old
                // worker to detach. Invalidate both, each under its own gate.
                let selected_result = self.remove_session();
                worker_result.and(selected_result)
            } else {
                worker_result
            }
        } else {
            self.remove_session()
        };
        self.close_transport();
        self.logout_pending = self.session.transport.is_some();
        self.phase = Phase::Login;
        self.account_name.clear();
        self.progress = None;
        self.servers.clear();
        self.selected_server_label.clear();
        self.browser_discard = true;
        self.consent = false;
        clear_secret(&mut self.password);
        clear_secret(&mut self.cookie_session);
        clear_secret(&mut self.cookie_csrf);
        clear_secret(&mut self.cookie_import);
        if let Some(mut a) = self.pending_login.take() {
            clear_secret(&mut a.password);
        }
        self.status = result
            .err()
            .unwrap_or_else(|| "Logged out (saved accounts retained)".into());
    }
    pub(in crate::app) fn login_busy(&self) -> bool {
        self.session.pending_auth.is_some()
            || self.session.transport.is_some()
            || self.browser_result.is_some()
            || self.logout_pending
    }
    pub(in crate::app) fn submit_cookie_fields(&mut self) {
        if self.smoke.is_some() || self.login_busy() {
            return;
        }
        match cookie_fields(&self.cookie_session, &self.cookie_csrf) {
            Ok(cookies) => {
                self.connect(Auth::ExplicitCookies {
                    session: cookies.session,
                    csrf_token: cookies.csrf_token,
                });
            }
            Err(e) => self.status = e,
        }
    }
    pub(in crate::app) fn forget_saved_accounts(&mut self, all: bool) {
        if self.smoke.is_some() {
            return;
        }
        let result = CredentialStore::new(self.paths.clone()).forget(if all {
            None
        } else {
            Some(&self.username)
        });
        match result {
            Ok(()) => {
                if all {
                    for a in &mut self.accounts {
                        clear_secret(&mut a.password);
                    }
                    self.accounts.clear();
                } else {
                    self.accounts.retain(|a| a.username != self.username);
                }
                clear_secret(&mut self.password);
                self.remember = false;
            }
            Err(e) => self.status = e,
        }
    }
    pub(in crate::app) fn import_cookie_file(&mut self) {
        if self.smoke.is_some() {
            return;
        }
        match read_cookie_file(&self.cookie_file) {
            Ok(text) => {
                clear_secret(&mut self.cookie_import);
                self.cookie_import = text;
                self.parse_manual_cookies();
            }
            Err(e) => self.status = e,
        }
    }
    pub(in crate::app) fn import_browser_session(&mut self) {
        if self.smoke.is_some()
            || !self.consent
            || self.browser_result.is_some()
            || self.session.transport.is_some()
            || self.session.pending_auth.is_some()
            || self.logout_pending
        {
            return;
        }
        let browser = [
            Browser::Auto,
            Browser::Firefox,
            Browser::Chrome,
            Browser::Edge,
            Browser::Brave,
        ][self.browser];
        let (tx, rx) = mpsc::sync_channel(1);
        match std::thread::Builder::new()
            .name("authorized-browser-import".into())
            .spawn(move || {
                let _ = tx.send(browser::extract(browser, true));
            }) {
            Ok(_) => {
                self.browser_discard = false;
                self.browser_result = Some(rx);
                self.status = "Reading explicitly authorized evades.io cookies…".into();
            }
            Err(_) => self.status = "Cannot start browser import worker".into(),
        }
    }
    pub(in crate::app) fn parse_manual_cookies(&mut self) {
        if self.cookie_import.trim().is_empty() {
            self.status="Paste a header or JSON into the import box first. Use Connect with cookies for the two fields above.".into();
            return;
        }
        match parse_cookies(&self.cookie_import) {
            Ok(c) => {
                clear_secret(&mut self.cookie_session);
                clear_secret(&mut self.cookie_csrf);
                self.cookie_session = c.session;
                self.cookie_csrf = c.csrf_token;
                self.status = "Cookie fields filled. Click Connect with cookies when ready.".into();
            }
            Err(e) => self.status = e,
        }
        clear_secret(&mut self.cookie_import);
    }
}

pub(in crate::app) fn cookie_value<'a>(
    text: &'a str,
    name: &str,
    other: &str,
    allow_name: bool,
) -> Result<&'a str, String> {
    let text = text.trim();
    // A suffix containing only '=' can be Base64 padding, not a name prefix.
    let text = if allow_name
        && let Some(body) = text.strip_prefix(name).and_then(|s| s.strip_prefix('='))
        && body.trim().bytes().any(|b| b != b'=')
    {
        body.trim()
    } else {
        text
    };
    let invalid = || {
        format!(
            "Invalid {name} value. Paste only that cookie; use the import section for a full header or JSON."
        )
    };
    let text = if text.starts_with('"') || text.ends_with('"') {
        if text.len() < 2 || !text.starts_with('"') || !text.ends_with('"') {
            return Err(invalid());
        }
        &text[1..text.len() - 1]
    } else {
        text
    };
    if text.is_empty() {
        return Err(format!("Enter the {name} cookie value."));
    }
    if allow_name
        && text
            .strip_prefix(other)
            .and_then(|s| s.strip_prefix('='))
            .is_some_and(|body| body.trim().bytes().any(|b| b != b'='))
    {
        return Err(format!(
            "The {name} field contains the {other} cookie. Paste the matching value."
        ));
    }
    let valid = |b: u8| {
        b == 0x21
            || (0x23..=0x2b).contains(&b)
            || (0x2d..=0x3a).contains(&b)
            || (0x3c..=0x5b).contains(&b)
            || (0x5d..=0x7e).contains(&b)
    };
    if text.len() > 16384 || !text.bytes().all(valid) {
        return Err(invalid());
    }
    Ok(text)
}
pub(in crate::app) fn cookie_values(session: &str, csrf: &str) -> Result<Cookies, String> {
    Ok(Cookies {
        session: cookie_value(session, "session", "csrf_token", false)?.to_owned(),
        csrf_token: cookie_value(csrf, "csrf_token", "session", false)?.to_owned(),
    })
}
pub(in crate::app) fn cookie_fields(session: &str, csrf: &str) -> Result<Cookies, String> {
    Ok(Cookies {
        session: cookie_value(session, "session", "csrf_token", true)?.to_owned(),
        csrf_token: cookie_value(csrf, "csrf_token", "session", true)?.to_owned(),
    })
}

pub(in crate::app) fn clear_secret(value: &mut String) {
    let mut bytes = std::mem::take(value).into_bytes();
    bytes.fill(0);
}
pub(in crate::app) fn truncate_utf8(text: &mut String, max_bytes: usize) {
    if text.len() <= max_bytes {
        return;
    }
    let mut end = max_bytes;
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
}

pub(in crate::app) fn read_cookie_file(path: &str) -> Result<String, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .map_err(|_| "Cannot open explicitly selected cookie file")?
        .take(65537)
        .read_to_end(&mut bytes)
        .map_err(|_| "Cannot read cookie file")?;
    if bytes.len() > 65536 {
        bytes.fill(0);
        return Err("Cookie import is limited to 64 KiB".into());
    }
    String::from_utf8(bytes).map_err(|_| "Cookie file must be UTF-8".into())
}
pub(in crate::app) fn parse_cookies(text: &str) -> Result<Cookies, String> {
    if text.len() > 65536 {
        return Err("Cookie import is limited to 64 KiB".into());
    }
    let mut session = None;
    let mut csrf = None;
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(text) {
        if let Some(entries) = json
            .as_array()
            .or_else(|| json.get("cookies").and_then(|v| v.as_array()))
        {
            for entry in entries {
                // Browser JSON exports often contain unrelated sites. Never
                // accept a similarly named cookie from an unrelated domain.
                if let Some(domain) = entry.get("domain").and_then(|v| v.as_str()) {
                    let domain = domain.trim_start_matches('.');
                    if domain != "evades.io" && !domain.ends_with(".evades.io") {
                        continue;
                    }
                }
                match (
                    entry.get("name").and_then(|v| v.as_str()),
                    entry.get("value").and_then(|v| v.as_str()),
                ) {
                    (Some("session"), Some(v)) => session = Some(v.to_owned()),
                    (Some("csrf_token"), Some(v)) => csrf = Some(v.to_owned()),
                    _ => {}
                }
            }
        } else {
            session = json
                .get("session")
                .and_then(|v| v.as_str())
                .map(str::to_owned);
            csrf = json
                .get("csrf_token")
                .and_then(|v| v.as_str())
                .map(str::to_owned);
        }
    } else {
        let text = text.trim();
        let text = if text
            .get(..7)
            .is_some_and(|s| s.eq_ignore_ascii_case("Cookie:"))
        {
            text[7..].trim()
        } else {
            text
        };
        for part in text.split(';') {
            if let Some((name, value)) = part.trim().split_once('=') {
                match name.trim() {
                    "session" => session = Some(value.trim().to_owned()),
                    "csrf_token" => csrf = Some(value.trim().to_owned()),
                    _ => {}
                }
            }
        }
    }
    match (session, csrf) {
        (Some(session), Some(csrf_token)) => cookie_values(&session, &csrf_token),
        _ => Err("Import requires valid evades.io session and csrf_token cookies".into()),
    }
}
