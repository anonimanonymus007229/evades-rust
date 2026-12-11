use super::fixtures::{Reply, http};
use super::*;
fn cancellation() -> Arc<AtomicBool> {
    Arc::new(AtomicBool::new(false))
}
fn cookies() -> Cookies {
    Cookies {
        session: "synthetic-session".into(),
        csrf_token: "synthetic-csrf".into(),
    }
}
fn cookie_reply(path: &'static str) -> Reply {
    let mut reply = Reply::json("POST", path, json!({"username":"fixture-user"}));
    reply.headers = vec![
        ("Set-Cookie", "session=synthetic-session; Secure; HttpOnly"),
        ("Set-Cookie", "csrf_token=synthetic-csrf; Secure"),
    ];
    reply
}
#[test]
fn auth_credentials_https_request_contract_with_synthetic_http() {
    let (base, fixture) = http(vec![cookie_reply("/api/auth/login")]);
    let mut client = Http::fixture(&base, cancellation());
    let result = client
        .authenticate(
            Auth::Credentials {
                username: "fixture-user".into(),
                password: "synthetic-password".into(),
            },
            Path::new("unused"),
        )
        .unwrap();
    assert_eq!(result, ("fixture-user".into(), false));
    assert_eq!(
        client.cookies.header().unwrap(),
        "session=synthetic-session; csrf_token=synthetic-csrf"
    );
    let requests = fixture.join().unwrap();
    assert_eq!(
        requests[0].body,
        json!({"username":"fixture-user","password":"synthetic-password","captchaToken":null})
    );
    assert_eq!(requests[0].headers["x-requested-with"], "XMLHttpRequest");
    assert_eq!(requests[0].headers["origin"], base);
    assert_eq!(requests[0].headers["referer"], format!("{base}/"));
    assert!(!requests[0].headers.contains_key("cookie"));
    assert!(!requests[0].headers.contains_key("x-csrf-token"));
}
#[test]
fn auth_explicit_two_cookies_csrf_check_and_rotation() {
    let mut reply = cookie_reply("/api/auth/check");
    reply
        .headers
        .push(("Set-Cookie", "csrf_token=rotated-csrf; Secure"));
    let (base, fixture) = http(vec![reply]);
    let mut client = Http::fixture(&base, cancellation());
    client
        .authenticate(
            Auth::ExplicitCookies {
                session: "synthetic-session".into(),
                csrf_token: "synthetic-csrf".into(),
            },
            Path::new("unused"),
        )
        .unwrap();
    let requests = fixture.join().unwrap();
    assert_eq!(requests[0].body, json!({}));
    assert_eq!(
        requests[0].headers["cookie"],
        "session=synthetic-session; csrf_token=synthetic-csrf"
    );
    assert_eq!(requests[0].headers["x-csrf-token"], "synthetic-csrf");
    assert_eq!(requests[0].headers["x-requested-with"], "XMLHttpRequest");
    assert_eq!(client.cookies.csrf_token, "rotated-csrf");
}
#[test]
fn auth_guest_contract_and_no_credential_fallback() {
    let (base, fixture) = http(vec![cookie_reply("/api/auth/guest")]);
    let mut client = Http::fixture(&base, cancellation());
    assert!(
        client
            .authenticate(Auth::Guest, Path::new("unused"))
            .unwrap()
            .1
    );
    assert_eq!(
        fixture.join().unwrap()[0].body,
        json!({"captchaToken":null})
    );
}
#[test]
fn auth_errors_redact_server_bodies_and_secrets() {
    for status in [400, 401, 403, 429, 500] {
        let mut reply = Reply::json(
            "POST",
            "/api/auth/login",
            json!({"error":"synthetic-SECRET-from-server"}),
        );
        reply.status = status;
        let (base, fixture) = http(vec![reply]);
        let mut client = Http::fixture(&base, cancellation());
        let error = client
            .authenticate(
                Auth::Credentials {
                    username: "fixture-user".into(),
                    password: "synthetic-SECRET-password".into(),
                },
                Path::new("unused"),
            )
            .unwrap_err();
        assert!(!error.contains("SECRET"));
        if status == 429 {
            assert!(error.contains("rate limited"));
        }
        fixture.join().unwrap();
    }
}
#[test]
fn auth_cookie_injection_and_missing_cookie_rejected_offline() {
    for value in [
        "",
        "x\r\nInjected: yes",
        "a;b",
        "a b",
        "a,b",
        "a\\b",
        "\"quoted\"",
    ] {
        let jar = Cookies {
            session: value.into(),
            csrf_token: "synthetic".into(),
        };
        assert!(jar.header().is_err());
    }
    let mut jar = cookies();
    jar.csrf_token.clear();
    assert!(jar.header().is_err());
    assert!(cookies().header().unwrap().is_sensitive());
}
#[test]
fn auth_discovery_backend_labels_regions_and_sorting() {
    let servers = flatten_servers(&json!({"servers":{
        "NA":{"9":{"connected":5,"capacity":40},"0":{},"bad":{},"4294967295":{}},
        "EU":{"1":{"connected":3,"capacity":25}},"AS":{"2":{}},"BAD":{"0":{}}
    }}));
    assert_eq!(
        servers.iter().map(|s| s.label.as_str()).collect::<Vec<_>>(),
        ["AS 3", "EU 2", "NA 1", "NA 10"]
    );
    assert_eq!(servers[1].backend_index, 1);
    assert_eq!(servers[1].game_index, 0);
    assert_eq!(servers[1].connected, 3);
    assert_eq!(servers[1].capacity, 25);
    assert_eq!(Region::AS.host(), "evades.io");
    assert_eq!(Region::EU.host(), "eu.evades.io");
    assert!(flatten_servers(&json!({"servers":{}})).is_empty());
    assert!(flatten_servers(&Value::Null).is_empty());
}
#[test]
fn auth_progress_account_profile_url_encoding_and_maps() {
    let (base, fixture) = http(vec![
        Reply::json(
            "GET",
            "/api/account",
            json!({"username":"fixture/user ?#é","isGuest":true}),
        ),
        Reply::json(
            "GET",
            "/api/account/fixture%2Fuser%20%3F%23%C3%A9",
            json!({"stats":{"highest_area_achieved":{"A":12,"B":"7","C":"invalid","D":-1}}}),
        ),
    ]);
    let mut client = Http::fixture(&base, cancellation());
    client.cookies = cookies();
    let mut account = AccountInfo {
        username: String::new(),
        guest: false,
        progress: BTreeMap::new(),
        servers: Vec::new(),
        selected_server_label: "EU 1".into(),
    };
    client.progress(&mut account).unwrap();
    assert_eq!(account.username, "fixture/user ?#é");
    assert!(account.guest);
    assert_eq!(
        account.progress,
        BTreeMap::from([
            ("A".into(), 12),
            ("B".into(), 7),
            ("C".into(), 0),
            ("D".into(), 0)
        ])
    );
    for request in fixture.join().unwrap() {
        assert_eq!(request.method, "GET");
        assert!(request.path.starts_with("/api/account"));
        assert_eq!(
            request.headers["cookie"],
            "session=synthetic-session; csrf_token=synthetic-csrf"
        );
        assert!(!request.headers.contains_key("x-csrf-token"));
    }
    assert_eq!(
        parse_progress(&json!({"highest_area_achieved":{"A":8}})).unwrap()["A"],
        8
    );
    assert_eq!(
        parse_progress(&json!({"stats":null,"highest_area_achieved":{"A":9}})).unwrap()["A"],
        9
    );
}
#[test]
fn auth_http_body_limit_and_redirects_no_follow() {
    let mut reply = Reply::json("GET", "/api/game/list", Value::Null);
    reply.body = "x".repeat(HTTP_BODY_LIMIT as usize + 1);
    let (base, fixture) = http(vec![reply]);
    let mut client = Http::fixture(&base, cancellation());
    assert_eq!(client.servers().unwrap_err(), "HTTPS response too large");
    // The client can close before the server finishes writing its oversized body.
    let _ = fixture.join();
    let mut reply = Reply::json("GET", "/api/game/list", Value::Null);
    reply.status = 302;
    reply
        .headers
        .push(("Location", "https://DO-NOT-CONTACT.invalid/"));
    let (base, fixture) = http(vec![reply]);
    let mut client = Http::fixture(&base, cancellation());
    assert_eq!(client.servers().unwrap_err(), "server discovery failed");
    fixture.join().unwrap();
}
#[test]
fn auth_cancellation_prevents_requests_and_origin_escape() {
    let cancel = cancellation();
    let mut client = Http::fixture("http://127.0.0.1:1", cancel.clone());
    cancel.store(true, Ordering::Release);
    assert_eq!(client.servers().unwrap_err(), "connection cancelled");
    cancel.store(false, Ordering::Release);
    assert_eq!(
        client
            .api("https://DO-NOT-CONTACT.invalid/", None)
            .unwrap_err(),
        "invalid authentication origin"
    );
}
#[cfg(windows)]
#[test]
fn auth_dpapi_session_cache_synthetic_atomic_replace_and_tamper() {
    let dir = std::env::temp_dir().join(format!(
        "evades-native-session-fixture-{}",
        std::process::id()
    ));
    fs::create_dir_all(&dir).unwrap();
    // Only synthetic test cookies in a dedicated temporary directory.
    save_cache(&dir, &cookies()).unwrap();
    let ciphertext = fs::read(dir.join("session.dpapi")).unwrap();
    assert!(
        !ciphertext
            .windows(b"synthetic-session".len())
            .any(|w| w == b"synthetic-session")
    );
    assert_eq!(load_cache(&dir).unwrap().session, "synthetic-session");
    let rotated = Cookies {
        session: "rotated-session".into(),
        csrf_token: "rotated-csrf".into(),
    };
    save_cache(&dir, &rotated).unwrap();
    assert_eq!(load_cache(&dir).unwrap().csrf_token, "rotated-csrf");
    assert!(!dir.join("session.dpapi.tmp").exists());
    let mut broken = fs::read(dir.join("session.dpapi")).unwrap();
    broken[0] ^= 0xff;
    fs::write(dir.join("session.dpapi"), broken).unwrap();
    assert!(load_cache(&dir).is_err());
    fs::write(dir.join("session.dpapi"), vec![0; CACHE_LIMIT as usize + 1]).unwrap();
    assert!(load_cache(&dir).is_err());
    fs::remove_dir_all(dir).unwrap();
}
#[cfg(not(windows))]
#[test]
fn auth_session_cache_non_windows_fails_closed_without_filesystem_access() {
    let dir = Path::new("unused-synthetic-directory");
    assert!(load_cache(dir).err().unwrap().contains("Windows"));
    assert!(save_cache(dir, &cookies()).unwrap_err().contains("Windows"));
    assert!(!dir.exists());
}

#[cfg(windows)]
#[test]
fn auth_cached_dpapi_session_checks_both_cookies_without_login_fallback() {
    let dir = std::env::temp_dir().join(format!(
        "evades-native-cached-auth-fixture-{}",
        std::process::id()
    ));
    save_cache(&dir, &cookies()).unwrap();
    let (base, fixture) = http(vec![Reply::json(
        "POST",
        "/api/auth/check",
        json!({"username":"cached-fixture","isGuest":true}),
    )]);
    let mut client = Http::fixture(&base, cancellation());
    assert_eq!(
        client.authenticate(Auth::Cached, &dir).unwrap(),
        ("cached-fixture".into(), true)
    );
    let requests = fixture.join().unwrap();
    assert_eq!(
        requests[0].headers["cookie"],
        "session=synthetic-session; csrf_token=synthetic-csrf"
    );
    assert_eq!(requests[0].headers["x-csrf-token"], "synthetic-csrf");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn auth_http_unannounced_body_limit_is_enforced() {
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let fixture = std::thread::spawn(move || {
        let mut socket = fixtures::accept(&listener);
        let mut bytes = Vec::new();
        while !bytes.ends_with(b"\r\n\r\n") {
            let mut one = [0];
            socket.read_exact(&mut one).unwrap();
            bytes.push(one[0]);
            assert!(bytes.len() < 64 * 1024);
        }
        socket
            .write_all(b"HTTP/1.1 200 fixture\r\nConnection: close\r\n\r\n")
            .unwrap();
        let _ = socket.write_all(&vec![b'x'; HTTP_BODY_LIMIT as usize + 1]);
    });
    let mut client = Http::fixture(&base, cancellation());
    assert_eq!(client.servers().unwrap_err(), "HTTPS response too large");
    fixture.join().unwrap();
}

#[test]
fn auth_progress_malformed_snapshot_preserves_whole_prior_account() {
    let malformed = [
        json!({}),
        json!(null),
        json!({"stats":{}}),
        json!({"highest_area_achieved":null}),
        json!({"highest_area_achieved":[]}),
        json!({"highest_area_achieved":"invalid"}),
        json!({"stats":{"highest_area_achieved":7}}),
    ];
    let mut replies = vec![
        Reply::json(
            "GET",
            "/api/account",
            json!({"username":"valid-user","isGuest":false}),
        ),
        Reply::json(
            "GET",
            "/api/account/valid-user",
            json!({"stats":{"highest_area_achieved":{"A":12}}}),
        ),
    ];
    for profile in malformed
        .iter()
        .cloned()
        .chain(std::iter::once(json!({"highest_area_achieved":{}})))
    {
        replies.push(Reply::json(
            "GET",
            "/api/account",
            json!({"username":"changed-user","isGuest":true}),
        ));
        replies.push(Reply::json("GET", "/api/account/changed-user", profile));
    }
    let (base, fixture) = http(replies);
    let mut client = Http::fixture(&base, cancellation());
    client.cookies = cookies();
    let mut account = AccountInfo {
        username: "prior-user".into(),
        guest: true,
        progress: BTreeMap::from([("old".into(), 3)]),
        servers: vec![ServerInfo {
            region: Region::EU,
            backend_index: 1,
            game_index: 0,
            label: "EU 2".into(),
            connected: 4,
            capacity: 30,
        }],
        selected_server_label: "EU 2".into(),
    };
    client.progress(&mut account).unwrap();
    assert_eq!(account.username, "valid-user");
    assert!(!account.guest);
    assert_eq!(account.progress["A"], 12);
    let prior = account.clone();
    for _ in malformed {
        assert_eq!(
            client.progress(&mut account).unwrap_err(),
            "account progress unavailable"
        );
        assert_eq!(account, prior);
    }
    // A valid empty object is an authoritative empty map, not a parse failure.
    client.progress(&mut account).unwrap();
    assert_eq!(account.username, "changed-user");
    assert!(account.guest);
    assert!(account.progress.is_empty());
    assert_eq!(account.servers, prior.servers);
    assert_eq!(account.selected_server_label, prior.selected_server_label);
    fixture.join().unwrap();
}

#[cfg(windows)]
#[test]
fn auth_logout_gate_serializes_inflight_commit_and_rejects_later_save() {
    let dir = std::env::temp_dir().join(format!(
        "evades-inflight-logout-fixture-{}",
        std::process::id()
    ));
    let cache = Arc::new(SessionCache::new(dir.clone()));
    let (committed, entered) = crossbeam_channel::bounded(1);
    let (release, wait) = crossbeam_channel::bounded(1);
    let writer_cache = cache.clone();
    let writer = std::thread::spawn(move || {
        // Pause an actual encrypted atomic commit while still holding the same
        // gate that SessionCache::save holds throughout its commit.
        let invalidated = writer_cache.invalidated.lock().unwrap();
        assert!(!*invalidated);
        save_cache(&writer_cache.directory, &cookies()).unwrap();
        committed.send(()).unwrap();
        wait.recv_timeout(Duration::from_secs(3)).unwrap();
        drop(invalidated);
    });
    entered.recv_timeout(Duration::from_secs(3)).unwrap();
    assert!(dir.join("session.dpapi").exists());
    let (done, result) = crossbeam_channel::bounded(1);
    let logout_cache = cache.clone();
    let logout = std::thread::spawn(move || {
        done.send(logout_cache.invalidate()).unwrap();
    });
    assert!(result.recv_timeout(Duration::from_millis(30)).is_err());
    release.send(()).unwrap();
    result
        .recv_timeout(Duration::from_secs(3))
        .unwrap()
        .unwrap();
    writer.join().unwrap();
    logout.join().unwrap();
    assert!(!dir.join("session.dpapi").exists());
    assert!(!dir.join("session.dpapi.tmp").exists());
    assert_eq!(
        cache.save(&cookies()).unwrap_err(),
        "session cache invalidated"
    );
    assert!(!dir.join("session.dpapi").exists());
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn auth_discovery_partial_cookie_allows_followup_get_and_credentials_or_guest_login() {
    for csrf_only in [true, false] {
        for guest in [false, true] {
            let mut discovery = Reply::json("GET", "/api/game/list", json!({"servers":{}}));
            discovery.headers.push((
                "Set-Cookie",
                if csrf_only {
                    "csrf_token=synthetic-bootstrap-csrf==; Secure"
                } else {
                    "session=synthetic-bootstrap-session==; Secure; HttpOnly"
                },
            ));
            let endpoint = if guest {
                "/api/auth/guest"
            } else {
                "/api/auth/login"
            };
            let (base, fixture) = http(vec![
                discovery,
                Reply::json("GET", "/api/game/list", json!({"servers":{}})),
                cookie_reply(endpoint),
            ]);
            let mut client = Http::fixture(&base, cancellation());
            client.servers().unwrap();
            // Partial jars are also legal on GETs before authentication.
            client.servers().unwrap();
            let auth = if guest {
                Auth::Guest
            } else {
                Auth::Credentials {
                    username: "fixture-user".into(),
                    password: "synthetic-password".into(),
                }
            };
            assert_eq!(
                client.authenticate(auth, Path::new("unused")).unwrap().1,
                guest
            );
            client.cookies.validate().unwrap();
            let requests = fixture.join().unwrap();
            assert!(!requests[0].headers.contains_key("cookie"));
            let expected = if csrf_only {
                "csrf_token=synthetic-bootstrap-csrf=="
            } else {
                "session=synthetic-bootstrap-session=="
            };
            assert_eq!(requests[1].headers["cookie"], expected);
            assert!(!requests[1].headers.contains_key("x-csrf-token"));
            assert_eq!(requests[2].headers["cookie"], expected);
            assert_eq!(requests[2].headers["x-requested-with"], "XMLHttpRequest");
            if csrf_only {
                assert_eq!(
                    requests[2].headers["x-csrf-token"],
                    "synthetic-bootstrap-csrf=="
                );
            } else {
                assert!(!requests[2].headers.contains_key("x-csrf-token"));
            }
        }
    }
}

#[test]
fn auth_explicit_raw_cookie_values_preserve_padding_accept_quotes_and_trim_outer_whitespace() {
    for (whitespace, quoted) in [(false, false), (true, false), (false, true), (true, true)] {
        let mut discovery = Reply::json("GET", "/api/game/list", json!({"servers":{}}));
        discovery.headers = vec![
            ("Set-Cookie", "session=synthetic-bootstrap-session; Secure"),
            ("Set-Cookie", "csrf_token=synthetic-bootstrap-csrf; Secure"),
        ];
        let (base, fixture) = http(vec![
            discovery,
            Reply::json(
                "POST",
                "/api/auth/check",
                json!({"username":"fixture-user"}),
            ),
        ]);
        let mut client = Http::fixture(&base, cancellation());
        client.servers().unwrap();
        let session = "c3ludGhldGljLXNlc3Npb24==";
        let csrf = "c3ludGhldGljLWNzcmY=";
        let input = |value: &str| {
            let value = if quoted {
                format!("\"{value}\"")
            } else {
                value.to_owned()
            };
            if whitespace {
                format!(" \t\r\n{value}\r\n \t")
            } else {
                value
            }
        };
        client
            .authenticate(
                Auth::ExplicitCookies {
                    session: input(session),
                    csrf_token: input(csrf),
                },
                Path::new("unused"),
            )
            .unwrap();
        assert_eq!(client.cookies.session, session);
        assert_eq!(client.cookies.csrf_token, csrf);
        let headers = client.headers(true).unwrap();
        assert!(headers[COOKIE].is_sensitive());
        assert!(headers["X-CSRF-Token"].is_sensitive());
        let requests = fixture.join().unwrap();
        assert_eq!(
            requests[1].headers["cookie"],
            format!("session={session}; csrf_token={csrf}")
        );
        assert_eq!(requests[1].headers["x-csrf-token"], csrf);
        assert_eq!(requests[1].body, json!({}));
    }
}

#[test]
fn auth_explicit_incomplete_pair_rejected_without_reusing_bootstrap_cookie() {
    for (session, csrf_token) in [
        ("synthetic-session==", ""),
        ("", "synthetic-csrf="),
        (" \r\n", "\t "),
    ] {
        let mut client = Http::fixture("http://127.0.0.1:1", cancellation());
        client.cookies = cookies();
        assert_eq!(
            client
                .authenticate(
                    Auth::ExplicitCookies {
                        session: session.into(),
                        csrf_token: csrf_token.into()
                    },
                    Path::new("unused")
                )
                .unwrap_err(),
            "both session and CSRF cookies are required"
        );
        // Explicit input replaces both bootstrap fields, rather than silently
        // filling a missing user value from a previous partial/full session.
        assert_eq!(client.cookies.session, session.trim());
        assert_eq!(client.cookies.csrf_token, csrf_token.trim());
    }
}

#[test]
fn auth_partial_jar_allowed_for_http_but_not_success_cache_or_game_header() {
    assert!(Cookies::default().request_header().unwrap().is_none());
    for csrf_only in [true, false] {
        let mut client = Http::fixture("http://127.0.0.1:1", cancellation());
        client.cookies = if csrf_only {
            Cookies {
                session: String::new(),
                csrf_token: "synthetic-csrf=".into(),
            }
        } else {
            Cookies {
                session: "synthetic-session==".into(),
                csrf_token: String::new(),
            }
        };
        for write in [false, true] {
            let headers = client.headers(write).unwrap();
            assert!(headers[COOKIE].is_sensitive());
            assert_eq!(headers.contains_key("X-CSRF-Token"), write && csrf_only);
        }
        assert_eq!(
            client.cookies.header().unwrap_err(),
            "both session and CSRF cookies are required"
        );
        // Cache/game header validation shares the same full-pair check.
        assert_eq!(
            client.cookies.validate().unwrap_err(),
            "both session and CSRF cookies are required"
        );
        let mut reply = Reply::json(
            "POST",
            "/api/auth/guest",
            json!({"username":"fixture-guest"}),
        );
        reply.headers.push((
            "Set-Cookie",
            if csrf_only {
                "csrf_token=synthetic-only-csrf; Secure"
            } else {
                "session=synthetic-only-session; Secure"
            },
        ));
        let (base, fixture) = http(vec![reply]);
        let mut client = Http::fixture(&base, cancellation());
        assert_eq!(
            client
                .authenticate(Auth::Guest, Path::new("unused"))
                .unwrap_err(),
            "both session and CSRF cookies are required"
        );
        fixture.join().unwrap();
    }
}

#[test]
fn auth_cookie_errors_distinguish_missing_from_invalid_and_never_echo_values() {
    let invalid = [
        "synthetic-SECRET\r\nInjected: yes".to_owned(),
        "synthetic-SECRET;extra=1".into(),
        "synthetic-SECRET inside".into(),
        "synthetic-SECRET\ttab".into(),
        "synthetic-SECRET,comma".into(),
        r"synthetic-SECRET\backslash".into(),
        "\"synthetic-SECRET".into(),
        "synthetic-SECRET\"".into(),
        "\"synthetic\"SECRET\"".into(),
        "x".repeat(COOKIE_LIMIT + 1),
    ];
    for value in invalid {
        for bad_csrf in [false, true] {
            let mut client = Http::fixture("http://127.0.0.1:1", cancellation());
            let (session, csrf_token) = if bad_csrf {
                ("synthetic-session".to_owned(), value.clone())
            } else {
                (value.clone(), "synthetic-csrf".to_owned())
            };
            let expected = if bad_csrf {
                "invalid CSRF cookie syntax or size"
            } else {
                "invalid session cookie syntax or size"
            };
            let error = client
                .authenticate(
                    Auth::ExplicitCookies {
                        session,
                        csrf_token,
                    },
                    Path::new("unused"),
                )
                .unwrap_err();
            assert_eq!(error, expected);
            assert!(!error.contains("SECRET"));
            // Explicit normalization may reject before replacing the jar.
            // Construct malformed bootstrap state separately to test headers.
            client.cookies = Cookies {
                session: if bad_csrf {
                    String::new()
                } else {
                    value.clone()
                },
                csrf_token: if bad_csrf {
                    value.clone()
                } else {
                    String::new()
                },
            };
            for write in [false, true] {
                assert_eq!(client.headers(write).unwrap_err(), expected);
            }
        }
    }
    let mut jar = Cookies {
        session: "x".repeat(COOKIE_LIMIT),
        csrf_token: "y".repeat(COOKIE_LIMIT),
    };
    assert!(jar.header().is_ok());
    jar.csrf_token.clear();
    assert!(jar.request_header().unwrap().unwrap().is_sensitive());
}

#[test]
fn auth_login_accepts_rfc6265_quoted_session_with_exact_padding() {
    let mut reply = Reply::json(
        "POST",
        "/api/auth/login",
        json!({"username":"fixture-user"}),
    );
    reply.headers = vec![
        (
            "Set-Cookie",
            concat!(
                "session=\"",
                "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA",
                "QQ==\"; Secure; HttpOnly"
            ),
        ),
        (
            "Set-Cookie",
            "csrf_token=CCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCCC; Secure",
        ),
    ];
    let (base, fixture) = http(vec![reply]);
    let mut client = Http::fixture(&base, cancellation());
    client
        .authenticate(
            Auth::Credentials {
                username: "fixture-user".into(),
                password: "synthetic-password".into(),
            },
            Path::new("unused"),
        )
        .unwrap();
    let session = format!("{}QQ==", "A".repeat(160));
    assert_eq!(session.len() + 2, 166);
    assert_eq!(client.cookies.session, session);
    assert_eq!(client.cookies.csrf_token.len(), 43);
    assert_eq!(
        client.cookies.header().unwrap(),
        format!("session={session}; csrf_token={}", "C".repeat(43))
    );
    fixture.join().unwrap();
}

#[test]
fn auth_set_cookie_rejects_unmatched_embedded_quotes_backslash_and_injection() {
    for cookie in [
        r#"session="synthetic-unmatched; Secure"#,
        r#"session=synthetic-unmatched"; Secure"#,
        r#"session="synthetic-embedded"quote"; Secure"#,
        r#"session="synthetic-back\slash"; Secure"#,
        r#"session="""; Secure"#,
    ] {
        let mut reply = cookie_reply("/api/auth/login");
        reply.headers[0] = ("Set-Cookie", cookie);
        let (base, fixture) = http(vec![reply]);
        let mut client = Http::fixture(&base, cancellation());
        assert_eq!(
            client
                .authenticate(
                    Auth::Credentials {
                        username: "fixture-user".into(),
                        password: "synthetic-password".into()
                    },
                    Path::new("unused")
                )
                .unwrap_err(),
            "invalid authentication cookies"
        );
        fixture.join().unwrap();
    }
    // HeaderValue rejects CRLF before store can observe it; explicit raw-value
    // injection is independently covered by the existing boundary tests.
    assert!(HeaderValue::from_bytes(b"session=synthetic\r\nInjected: yes").is_err());
}

#[test]
fn auth_empty_and_max_age_deletion_clear_cookie_without_malformed_error() {
    for (cookie, clear_session) in [
        (
            "session=; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Path=/",
            true,
        ),
        (r#"session=""; Max-Age=0; Path=/"#, true),
        (r#"session="synthetic-deleted=="; Max-Age=0"#, true),
        ("session=synthetic-deleted; max-age=-1", true),
        ("csrf_token=; Max-Age=0", false),
        (r#"csrf_token=""; Path=/"#, false),
    ] {
        let mut reply = Reply::json("GET", "/api/game/list", json!({"servers":{}}));
        reply.headers.push(("Set-Cookie", cookie));
        let (base, fixture) = http(vec![reply]);
        let mut client = Http::fixture(&base, cancellation());
        client.cookies = cookies();
        client.servers().unwrap();
        assert_eq!(client.cookies.session.is_empty(), clear_session);
        assert_eq!(client.cookies.csrf_token.is_empty(), !clear_session);
        assert_eq!(
            client.cookies.header().unwrap_err(),
            "both session and CSRF cookies are required"
        );
        assert!(client.headers(true).unwrap().contains_key(COOKIE));
        fixture.join().unwrap();
    }
}

#[test]
fn auth_check_deletion_cannot_satisfy_successful_auth_pair_requirement() {
    let mut reply = Reply::json(
        "POST",
        "/api/auth/check",
        json!({"username":"fixture-user"}),
    );
    reply.headers.push(("Set-Cookie", "session=; Max-Age=0"));
    let (base, fixture) = http(vec![reply]);
    let mut client = Http::fixture(&base, cancellation());
    assert_eq!(
        client
            .authenticate(
                Auth::ExplicitCookies {
                    session: "synthetic-session".into(),
                    csrf_token: "synthetic-csrf".into()
                },
                Path::new("unused")
            )
            .unwrap_err(),
        "both session and CSRF cookies are required"
    );
    fixture.join().unwrap();
}

#[test]
fn auth_http200_error_key_rejects_all_auth_routes_and_cannot_save_response_cookies() {
    let dir = std::env::temp_dir().join(format!(
        "evades-auth-error-no-cache-fixture-{}",
        std::process::id()
    ));
    assert!(!dir.exists());
    for error in [
        json!("synthetic-SECRET-remote-error"),
        Value::Null,
        json!(false),
        json!({}),
    ] {
        for route in 0..3 {
            let (path, auth) = match route {
                0 => (
                    "/api/auth/check",
                    Auth::ExplicitCookies {
                        session: "synthetic-existing-session".into(),
                        csrf_token: "synthetic-existing-csrf".into(),
                    },
                ),
                1 => (
                    "/api/auth/login",
                    Auth::Credentials {
                        username: "fixture-user".into(),
                        password: "synthetic-password".into(),
                    },
                ),
                _ => ("/api/auth/guest", Auth::Guest),
            };
            let mut reply = cookie_reply(path);
            reply.body = json!({"username":"fixture-user","error":error}).to_string();
            let (base, fixture) = http(vec![reply]);
            let mut client = Http::fixture(&base, cancellation());
            let message = client.authenticate(auth, &dir).unwrap_err();
            assert_eq!(message, "authentication rejected by server");
            assert!(!message.contains("SECRET"));
            assert!(client.cookies.session.is_empty());
            assert!(client.cookies.csrf_token.is_empty());
            assert!(client.save(&dir).is_err());
            assert!(!dir.exists());
            fixture.join().unwrap();
        }
    }
}

#[test]
fn auth_expired_nonempty_cookie_clears_with_expires_and_invalid_max_age_fallback() {
    for cookie in [
        "session=synthetic-expired==; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
        "session=synthetic-expired==; Max-Age=invalid; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
        "session=synthetic-expired==; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Max-Age=+123",
    ] {
        let mut reply = Reply::json("GET", "/api/game/list", json!({"servers":{}}));
        reply.headers.push(("Set-Cookie", cookie));
        let (base, fixture) = http(vec![reply]);
        let mut client = Http::fixture(&base, cancellation());
        client.cookies = cookies();
        client.servers().unwrap();
        assert!(client.cookies.session.is_empty());
        assert_eq!(client.cookies.csrf_token, "synthetic-csrf");
        fixture.join().unwrap();
    }
}

#[test]
fn auth_valid_positive_max_age_overrides_expired_expires_without_integer_overflow() {
    for cookie in [
        "session=synthetic-current==; Max-Age=3600; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
        "session=synthetic-current==; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Max-Age=3600",
        "session=synthetic-current==; Max-Age=99999999999999999999999999999999; Expires=Thu, 01 Jan 1970 00:00:00 GMT",
    ] {
        let mut reply = Reply::json("GET", "/api/game/list", json!({"servers":{}}));
        reply.headers.push(("Set-Cookie", cookie));
        let (base, fixture) = http(vec![reply]);
        let mut client = Http::fixture(&base, cancellation());
        client.cookies = cookies();
        client.servers().unwrap();
        assert_eq!(client.cookies.session, "synthetic-current==");
        assert!(client.cookies.header().is_ok());
        fixture.join().unwrap();
    }
}
