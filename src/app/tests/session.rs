use super::*;

#[test]
fn two_cookie_fields_submit_directly_without_the_optional_import_parser() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.smoke = None;
    app.auth_mode = AuthMode::Cookies;
    app.cookie_session = "synthetic-session==".into();
    app.cookie_csrf = "synthetic-csrf=".into();
    app.submit_cookie_fields();
    let Some(Auth::ExplicitCookies {
        session,
        csrf_token,
    }) = app.session.pending_auth.as_ref()
    else {
        panic!("Two-field action must queue explicit cookies")
    };
    assert_eq!(session, "synthetic-session==");
    assert_eq!(csrf_token, "synthetic-csrf=");
    assert!(app.cookie_import.is_empty());
    assert_eq!(app.cookie_session, "synthetic-session==");
    assert_eq!(app.cookie_csrf, "synthetic-csrf=");
    assert!(app.session.transport.is_none());
    flush_textures(&ctx);
}

#[test]
fn cookie_fields_trim_boundaries_and_known_names_without_losing_padding() {
    let c = cookie_fields(" \t session= c2Vzc2lvbg== \n", "\r\ncsrf_token=Y3NyZg== \t").unwrap();
    assert_eq!(c.session, "c2Vzc2lvbg==");
    assert_eq!(c.csrf_token, "Y3NyZg==");
    let c = cookie_fields("abc=def==", "csrf==").unwrap();
    assert_eq!(c.session, "abc=def==");
    assert_eq!(c.csrf_token, "csrf==");
    let c = cookie_fields("session=", "csrf_token=").unwrap();
    assert_eq!(c.session, "session=");
    assert_eq!(c.csrf_token, "csrf_token=");
}

#[test]
fn quoted_cookie_fields_submit_unquoted_bodies_without_losing_padding_or_input() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.smoke = None;
    app.cookie_session = " session=\"synthetic-session==\" ".into();
    app.cookie_csrf = "\t\"synthetic-csrf=\"\n".into();
    app.submit_cookie_fields();
    let Some(Auth::ExplicitCookies {
        session,
        csrf_token,
    }) = app.session.pending_auth.as_ref()
    else {
        panic!("Quoted two-field action must queue explicit cookies")
    };
    assert_eq!(session, "synthetic-session==");
    assert_eq!(csrf_token, "synthetic-csrf=");
    assert_eq!(app.cookie_session, " session=\"synthetic-session==\" ");
    assert_eq!(app.cookie_csrf, "\t\"synthetic-csrf=\"\n");
    assert!(app.session.transport.is_none());
    flush_textures(&ctx);
}

#[test]
fn quoted_cookie_header_json_and_browser_values_share_canonical_bodies() {
    let header =
        parse_cookies("Cookie: session=\"synthetic-session==\"; csrf_token=\"synthetic-csrf=\"")
            .unwrap();
    let json =
        serde_json::json!({"session":"\"synthetic-session==\"","csrf_token":"\"synthetic-csrf=\""});
    let imported = parse_cookies(&json.to_string()).unwrap();
    let browser = cookie_values("\"synthetic-session==\"", "\"synthetic-csrf=\"").unwrap();
    for c in [header, imported, browser] {
        assert_eq!(c.session, "synthetic-session==");
        assert_eq!(c.csrf_token, "synthetic-csrf=");
    }
    let literal =
        parse_cookies(r#"{"session":"session=literal==","csrf_token":"csrf_token=literal="}"#)
            .unwrap();
    assert_eq!(literal.session, "session=literal==");
    assert_eq!(literal.csrf_token, "csrf_token=literal=");
}

#[test]
fn malformed_or_internal_cookie_quotes_and_quoted_controls_are_rejected() {
    for raw in [
        "\"unterminated",
        "unterminated\"",
        "\"internal\"quote\"",
        "\"\"",
        "\" space \"",
        "\"a\r\nb\"",
    ] {
        assert!(cookie_fields(raw, "synthetic-csrf=").is_err());
        assert!(cookie_values(raw, "synthetic-csrf=").is_err());
        let exported = serde_json::json!({"session":raw,"csrf_token":"synthetic-csrf="});
        assert!(parse_cookies(&exported.to_string()).is_err());
    }
}

#[test]
fn cookie_preflight_retains_both_fields_on_error_and_never_echoes_values() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.smoke = None;
    app.cookie_session = "synthetic bad; session".into();
    app.cookie_csrf = "synthetic-csrf==".into();
    app.submit_cookie_fields();
    assert!(app.session.pending_auth.is_none());
    assert_eq!(app.cookie_session, "synthetic bad; session");
    assert_eq!(app.cookie_csrf, "synthetic-csrf==");
    assert!(app.status.contains("Invalid session"));
    assert!(!app.status.contains("synthetic"));
    assert!(
        cookie_fields("valid-session", " ")
            .err()
            .unwrap()
            .contains("csrf_token")
    );
    flush_textures(&ctx);
}

#[test]
fn blank_optional_cookie_import_does_not_replace_or_validate_the_two_fields() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.cookie_session = "synthetic-session==".into();
    app.cookie_csrf = "synthetic-csrf=".into();
    app.parse_manual_cookies();
    assert!(app.status.contains("import box"));
    assert!(!app.status.contains("both"));
    assert_eq!(app.cookie_session, "synthetic-session==");
    assert_eq!(app.cookie_csrf, "synthetic-csrf=");
    flush_textures(&ctx);
}

#[test]
fn lowercase_cookie_header_import_preserves_padded_values() {
    let c =
        parse_cookies(" cookie: session=synthetic-session==; csrf_token=synthetic-csrf= ").unwrap();
    assert_eq!(c.session, "synthetic-session==");
    assert_eq!(c.csrf_token, "synthetic-csrf=");
}

#[test]
fn menu_server_numbers_are_one_based_while_backend_indices_stay_zero_based() {
    assert_eq!(server_number(0), 1);
    assert_eq!(server_index(1), 0);
    for index in [0, 1, 17, 99] {
        assert_eq!(server_index(server_number(index)), index);
    }
    let (mut app, ctx, _dir) = synthetic_app();
    app.config.server = 0;
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| app.server_picker(ui));
    output.textures_delta.clear();
    assert_eq!(app.config.server, 0);
    assert_eq!(server_number(app.config.server), 1);
}

#[test]
fn focused_credentials_and_cookie_fields_accept_synthetic_paste_events() {
    let (mut app, ctx, _dir) = synthetic_app();
    paste_into_menu(&mut app, &ctx, "login-username", "SyntheticUser");
    assert_eq!(app.username, "SyntheticUser");
    paste_into_menu(&mut app, &ctx, "login-password", "synthetic-password");
    assert_eq!(app.password, "synthetic-password");
    app.auth_mode = AuthMode::Cookies;
    paste_into_menu(
        &mut app,
        &ctx,
        "login-cookie-session",
        "synthetic-session==",
    );
    assert_eq!(app.cookie_session, "synthetic-session==");
    paste_into_menu(&mut app, &ctx, "login-cookie-csrf", "synthetic-csrf=");
    assert_eq!(app.cookie_csrf, "synthetic-csrf=");
    assert!(app.session.transport.is_none());
    assert!(app.session.pending_auth.is_none());
}

#[test]
fn menu_username_and_cookie_fields_bound_synthetic_paste_lengths() {
    let (mut app, ctx, _dir) = synthetic_app();
    paste_into_menu(&mut app, &ctx, "login-username", &"U".repeat(300));
    assert_eq!(app.username.len(), 256);
    app.auth_mode = AuthMode::Cookies;
    paste_into_menu(&mut app, &ctx, "login-cookie-session", &"s".repeat(17000));
    assert_eq!(app.cookie_session.len(), 16384);
    assert!(cookie_fields(&"s".repeat(16385), "synthetic-csrf").is_err());
}

#[test]
fn failed_reconnect_chain_preserves_resume_until_third_attempt_succeeds() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.smoke = None;
    app.phase = Phase::Playing;
    app.config.game.insert("reconnection".into(), true.into());
    app.summary.level = 12;
    for attempt in 1..=3 {
        app.connection_lost("synthetic interruption".into(), f64::from(attempt));
        assert!(app.phase == Phase::Login);
        assert!(app.resume_play);
        assert_eq!(app.reconnect_attempts, attempt as u8);
        assert!(matches!(app.session.pending_auth, Some(Auth::Cached)));
        assert_eq!(app.summary.level, 12);
        assert!(app.session.transport.is_none());
    }
    app.session.pending_auth = None; // Simulate admission, without creating a network worker.
    app.finish_handshake();
    assert!(app.phase == Phase::Playing);
    assert!(!app.resume_play);
    assert!(app.session.handshake);
    flush_textures(&ctx);
}

#[test]
fn failed_reconnect_chain_exhausts_three_attempts_into_actionable_results() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.smoke = None;
    app.phase = Phase::Playing;
    app.config.game.insert("reconnection".into(), true.into());
    for attempt in 0..4 {
        app.connection_lost("synthetic interruption".into(), f64::from(attempt));
    }
    assert!(app.phase == Phase::Results);
    assert!(!app.resume_play);
    assert_eq!(app.reconnect_attempts, 3);
    assert!(app.session.pending_auth.is_none());
    assert!(app.status.contains("Play again"));
    assert!(app.session.transport.is_none());
    flush_textures(&ctx);
}

#[test]
fn rejected_reconnect_handshake_does_not_leave_a_stale_login_retry() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.phase = Phase::Login;
    app.resume_play = true;
    app.handshake_failed("Synthetic rejection: reconnect or log out");
    assert!(app.phase == Phase::Results);
    assert!(!app.resume_play);
    assert!(!app.session.handshake);
    flush_textures(&ctx);
}

#[test]
#[cfg(windows)]
fn successful_unremembered_login_forgets_only_that_synthetic_account() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.smoke = None;
    app.remember = false;
    let selected = SavedLogin {
        username: "synthetic-selected".into(),
        password: "test-only-selected".into(),
    };
    let other = SavedLogin {
        username: "synthetic-other".into(),
        password: "test-only-other".into(),
    };
    let store = CredentialStore::new(app.paths.clone());
    store.remember(&other.username, &other.password).unwrap();
    store
        .remember(&selected.username, &selected.password)
        .unwrap();
    app.accounts = vec![selected.clone(), other.clone()];
    app.complete_credential_login(&selected);
    let saved = store.load().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].username, other.username);
    assert_eq!(app.accounts.len(), 1);
    assert_eq!(app.accounts[0].username, other.username);
    flush_textures(&ctx);
}

#[test]
fn uncapped_frame_deadline_never_waits_and_explicit_cap_is_authoritative() {
    let start = Instant::now();
    let now = start + Duration::from_millis(1);
    assert_eq!(next_ui_start(Some(start), Duration::ZERO, now), now);
    assert_eq!(next_ui_start(None, Duration::from_secs(1), now), now);
    let config = Config {
        fps_limit: 30,
        game: BTreeMap::from([("unlock_fps".into(), true.into())]),
        ..Default::default()
    };
    assert_eq!(frame_delay(&config), Duration::from_secs_f64(1. / 30.));
    assert_eq!(frame_delay(&Config::default()), Duration::ZERO);
}

#[test]
fn smoke_actions_cannot_spawn_browser_read_cookie_file_or_mutate_credentials() {
    let (mut app, ctx, dir) = synthetic_app();
    let credentials = dir.path().join("credentials.dpapi");
    let session = dir.path().join("session.dpapi");
    let settings = dir.path().join("settings.json");
    let cookie = dir.path().join("cookies.json");
    std::fs::write(&credentials, b"synthetic accounts unchanged").unwrap();
    std::fs::write(&session, b"synthetic cache unchanged").unwrap();
    std::fs::write(&settings, b"synthetic preferences unchanged").unwrap();
    std::fs::write(
        &cookie,
        br#"{"session":"synthetic session","csrf_token":"synthetic csrf"}"#,
    )
    .unwrap();
    app.consent = true;
    app.browser = usize::MAX; // A broken early guard fails before any real extraction.
    app.cookie_file = cookie.to_string_lossy().into_owned();
    app.username = "synthetic".into();
    app.password = "test-only".into();
    app.accounts.push(SavedLogin {
        username: app.username.clone(),
        password: app.password.clone(),
    });
    app.import_browser_session();
    assert!(app.browser_result.is_none());
    app.import_cookie_file();
    assert!(app.cookie_import.is_empty());
    assert!(app.cookie_session.is_empty());
    assert!(app.cookie_csrf.is_empty());
    app.cookie_session = "synthetic-session==".into();
    app.cookie_csrf = "synthetic-csrf=".into();
    app.submit_cookie_fields();
    assert!(app.session.pending_auth.is_none());
    assert_eq!(app.cookie_session, "synthetic-session==");
    app.forget_saved_accounts(false);
    app.forget_saved_accounts(true);
    assert_eq!(app.accounts.len(), 1);
    assert_eq!(app.password, "test-only");
    let login = SavedLogin {
        username: app.username.clone(),
        password: app.password.clone(),
    };
    app.remember = true;
    app.complete_credential_login(&login);
    app.remember = false;
    app.complete_credential_login(&login);
    assert_eq!(app.accounts.len(), 1);
    app.sign_in();
    app.connect(Auth::Cached);
    app.poll_network(1.);
    assert!(app.session.transport.is_none());
    assert!(app.session.pending_auth.is_none());
    assert!(app.pending_login.is_none());
    assert!(app.save_config());
    app.logout();
    eframe::App::on_exit(&mut app, None);
    assert_eq!(
        std::fs::read(credentials).unwrap(),
        b"synthetic accounts unchanged"
    );
    assert_eq!(
        std::fs::read(session).unwrap(),
        b"synthetic cache unchanged"
    );
    assert_eq!(
        std::fs::read(settings).unwrap(),
        b"synthetic preferences unchanged"
    );
    flush_textures(&ctx);
}

#[test]
fn credential_cache_scopes_are_opaque_exact_and_independent_of_password_or_remember() {
    let (mut app, ctx, dir) = synthetic_app();
    app.smoke = None;
    assert_eq!(app.session_cache_dir, dir.path());
    app.remember = false;
    let username = "../SyntheticUser\\private:名";
    app.connect(Auth::Credentials {
        username: username.into(),
        password: "synthetic-password-secret".into(),
    });
    let account_a = app.session_cache_dir.clone();
    assert_eq!(account_a.parent().unwrap(), dir.path().join("sessions"));
    let key = account_a.file_name().unwrap().to_str().unwrap();
    assert_eq!(key.len(), 64);
    assert!(
        key.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
    );
    assert!(!account_a.to_string_lossy().contains("SyntheticUser"));
    assert!(
        !account_a
            .to_string_lossy()
            .contains("synthetic-password-secret")
    );
    app.remember = true;
    app.connect(Auth::Credentials {
        username: username.into(),
        password: "different-password".into(),
    });
    assert_eq!(app.session_cache_dir, account_a);
    let mut scopes = std::collections::HashSet::new();
    scopes.insert(account_a.clone());
    for other in [
        "SyntheticUser",
        "syntheticuser",
        " SyntheticUser",
        "SyntheticUser ",
    ] {
        app.connect(Auth::Credentials {
            username: other.into(),
            password: "test-only".into(),
        });
        assert!(scopes.insert(app.session_cache_dir.clone()));
    }
    let account_b = app.session_cache_dir.clone();
    app.connect(Auth::Credentials {
        username: "SyntheticUser".into(),
        password: "test-only".into(),
    });
    assert_ne!(app.session_cache_dir, account_b);
    assert!(app.session.transport.is_none()); // No poll/open: all tests stay offline.
    assert!(!dir.path().join("sessions").exists()); // Selection alone does no disk I/O.
    flush_textures(&ctx);
}

#[test]
fn local_network_isolates_cache_and_reconnect_from_official_profile() {
    let (mut app,ctx,dir)=synthetic_app();
    app.smoke=None;
    app.session_cache_dir=dir.path().join("sessions/official-test");
    let official=app.session_cache_dir.clone();
    app.select_local_network(true);
    assert_eq!(app.session_cache_dir,dir.path().join("sessions/local"));
    app.connect(Auth::Cached);
    assert!(matches!(app.session.pending_auth,Some(Auth::Local)));
    app.select_local_network(false);
    assert!(app.local_network,"network selection must be locked while connecting");
    app.restore_pending_auth();
    app.close_transport();
    app.select_local_network(false);
    assert_eq!(app.session_cache_dir,official);
    app.connect(Auth::Cached);
    assert!(matches!(app.session.pending_auth,Some(Auth::Cached)));
    flush_textures(&ctx);
}

#[test]
fn cached_connect_retains_profile_across_reconnect_and_server_changes() {
    let (mut app, ctx, dir) = synthetic_app();
    app.smoke = None;
    app.connect(Auth::Cached);
    assert_eq!(app.session_cache_dir, dir.path());
    app.connect(Auth::Credentials {
        username: "SyntheticAccountA".into(),
        password: "test-only".into(),
    });
    let selected = app.session_cache_dir.clone();
    app.config.server = 7;
    app.config.region = "US".into();
    app.connect(Auth::Cached);
    assert_eq!(app.session_cache_dir, selected);
    app.phase = Phase::Playing;
    app.config.game.insert("reconnection".into(), true.into());
    app.connection_lost("synthetic interruption".into(), 1.);
    assert!(matches!(app.session.pending_auth, Some(Auth::Cached)));
    assert_eq!(app.session_cache_dir, selected);
    app.close_transport(); // Teardown/Back does not change the cache selection.
    assert_eq!(app.session_cache_dir, selected);
    app.connect(Auth::Guest);
    let guest = app.session_cache_dir.clone();
    assert_eq!(guest, dir.path().join("sessions").join("guest"));
    assert_ne!(guest, selected);
    app.connect(Auth::Cached);
    assert_eq!(app.session_cache_dir, guest);
    app.connect(Auth::ExplicitCookies {
        session: "synthetic-session".into(),
        csrf_token: "synthetic-csrf".into(),
    });
    assert_eq!(app.session_cache_dir, dir.path());
    flush_textures(&ctx);
}

#[test]
fn logout_removes_selected_profile_and_temp_without_touching_other_profiles_or_root() {
    let (mut app, ctx, dir) = synthetic_app();
    app.smoke = None;
    app.connect(Auth::Credentials {
        username: "SyntheticAccountA".into(),
        password: "test-only".into(),
    });
    let account_a = app.session_cache_dir.clone();
    app.connect(Auth::Credentials {
        username: "SyntheticAccountB".into(),
        password: "test-only".into(),
    });
    let account_b = app.session_cache_dir.clone();
    for scope in [&account_a, &account_b, &dir.path().to_path_buf()] {
        std::fs::create_dir_all(scope).unwrap();
        for name in ["session.dpapi", "session.dpapi.tmp", "unrelated.txt"] {
            std::fs::write(scope.join(name), b"synthetic unchanged").unwrap();
        }
    }
    app.logout();
    assert!(!account_b.join("session.dpapi").exists());
    assert!(!account_b.join("session.dpapi.tmp").exists());
    assert!(account_b.join("unrelated.txt").exists());
    for scope in [&account_a, &dir.path().to_path_buf()] {
        for name in ["session.dpapi", "session.dpapi.tmp", "unrelated.txt"] {
            assert_eq!(
                std::fs::read(scope.join(name)).unwrap(),
                b"synthetic unchanged"
            );
        }
    }
    assert_eq!(app.session_cache_dir, account_b);
    app.remove_session().unwrap(); // Missing cache/temp is idempotent.
    flush_textures(&ctx);
}

#[test]
fn switched_selection_logout_cleans_selected_scope_without_worker_and_detach_clears_active() {
    let (mut app, ctx, dir) = synthetic_app();
    app.smoke = None;
    app.connect(Auth::Credentials {
        username: "SyntheticAccountA".into(),
        password: "test-only".into(),
    });
    let old_scope = app.session_cache_dir.clone();
    // Model the recorded scope of a retained worker, without spawning networking.
    app.active_session_cache_dir = Some(old_scope.clone());
    app.connect(Auth::Credentials {
        username: "SyntheticAccountB".into(),
        password: "test-only".into(),
    });
    assert_eq!(app.active_session_cache_dir.as_ref(), Some(&old_scope));
    let selected_scope = app.session_cache_dir.clone();
    std::fs::create_dir_all(&selected_scope).unwrap();
    for name in ["session.dpapi", "session.dpapi.tmp"] {
        std::fs::write(selected_scope.join(name), b"synthetic selected cache").unwrap();
    }
    app.logout();
    assert!(app.session.pending_auth.is_none());
    assert!(!selected_scope.join("session.dpapi").exists());
    assert!(!selected_scope.join("session.dpapi.tmp").exists());
    assert_eq!(app.session_cache_dir, selected_scope);
    app.connection_lost("synthetic detached".into(), 1.);
    assert!(app.active_session_cache_dir.is_none());
    assert_eq!(app.session_cache_dir, selected_scope);
    assert!(!dir.path().join("session.dpapi").exists());
    flush_textures(&ctx);
}

#[test]
fn session_cleanup_attempts_temp_even_when_primary_cannot_be_removed() {
    let (mut app, ctx, dir) = synthetic_app();
    app.smoke = None;
    std::fs::create_dir(dir.path().join("session.dpapi")).unwrap();
    std::fs::write(dir.path().join("session.dpapi.tmp"), b"synthetic temp").unwrap();
    assert!(app.remove_session().is_err());
    assert!(dir.path().join("session.dpapi").is_dir());
    assert!(!dir.path().join("session.dpapi.tmp").exists());
    flush_textures(&ctx);
}

#[test]
fn logout_removes_only_own_session_cache_not_saved_accounts() {
    let (mut app, ctx, dir) = synthetic_app();
    app.smoke = None; // Explicitly exercise normal logout against temporary fixtures only.
    std::fs::write(dir.path().join("session.dpapi"), b"synthetic cache").unwrap();
    std::fs::write(dir.path().join("credentials.dpapi"), b"synthetic accounts").unwrap();
    app.logout();
    assert!(!dir.path().join("session.dpapi").exists());
    assert_eq!(
        std::fs::read(dir.path().join("credentials.dpapi")).unwrap(),
        b"synthetic accounts"
    );
    assert!(app.phase == Phase::Login);
    flush_textures(&ctx);
}

#[test]
fn busy_timeout_restores_exact_manual_authentication_not_cached_fallback() {
    let (mut app, ctx, _dir) = synthetic_app();
    app.session.pending_auth = Some(Auth::ExplicitCookies {
        session: "synthetic session".into(),
        csrf_token: "synthetic csrf".into(),
    });
    app.restore_pending_auth();
    assert_eq!(app.cookie_session, "synthetic session");
    assert_eq!(app.cookie_csrf, "synthetic csrf");
    assert!(app.session.pending_auth.is_none());
    app.session.pending_auth = Some(Auth::Credentials {
        username: "synthetic user".into(),
        password: "synthetic password".into(),
    });
    app.restore_pending_auth();
    assert_eq!(app.username, "synthetic user");
    assert_eq!(app.password, "synthetic password");
    flush_textures(&ctx);
}

#[test]
fn rate_limited_handshake_keeps_waiting_not_frame_decoding() {
    assert_eq!(
        handshake_result("Rate limited. Retry soon"),
        Handshake::RateLimited
    );
    assert_eq!(handshake_result(""), Handshake::Ready);
    assert_eq!(handshake_result("Rejected"), Handshake::Rejected);
}

#[test]
fn manual_cookie_import_accepts_exact_names_and_equals_in_values() {
    let c = parse_cookies("Cookie: session=abc==; csrf_token=token; unrelated=no").unwrap();
    assert_eq!(c.session, "abc==");
    assert_eq!(c.csrf_token, "token");
    let c = parse_cookies(r#"{"session":"manual","csrf_token":"csrf"}"#).unwrap();
    assert_eq!(c.session, "manual");
}

#[test]
fn manual_cookie_export_filters_unrelated_domains() {
    let text = r#"[{"domain":"example.org","name":"session","value":"wrong"},{"domain":".evades.io","name":"session","value":"right"},{"domain":"evades.io","name":"csrf_token","value":"csrf"}]"#;
    assert_eq!(parse_cookies(text).unwrap().session, "right");
    assert!(parse_cookies(r#"[{"domain":"not-evades.io","name":"session","value":"no"},{"name":"csrf_token","value":"csrf"}]"#).is_err());
}

#[test]
fn cookie_import_rejects_missing_injection_and_oversize() {
    assert!(parse_cookies("session=alone").is_err());
    assert!(parse_cookies("session=abc\r\nAuthorization: bad; csrf_token=x").is_err());
    assert!(parse_cookies(&"x".repeat(65537)).is_err());
}

#[test]
fn server_command_is_one_based_and_strict() {
    assert_eq!(parse_server("eu 2", &[]), Some(("EU".into(), 1)));
    for invalid in ["EU 0", "NA", "XX 1", "EU 1 extra", "EU -1", "AS 101"] {
        assert_eq!(parse_server(invalid, &[]), None);
    }
}

#[test]
fn busy_retry_keeps_authentication_variant_and_values() {
    let original = Auth::ExplicitCookies {
        session: "synthetic-session".into(),
        csrf_token: "synthetic-csrf".into(),
    };
    assert!(
        matches!(copy_auth(&original),Auth::ExplicitCookies{session,csrf_token} if session=="synthetic-session"&&csrf_token=="synthetic-csrf")
    );
    let original = Auth::Credentials {
        username: "synthetic".into(),
        password: "test-only".into(),
    };
    assert!(
        matches!(copy_auth(&original),Auth::Credentials{username,password} if username=="synthetic"&&password=="test-only")
    );
    assert!(matches!(copy_auth(&Auth::Guest), Auth::Guest));
    assert!(matches!(copy_auth(&Auth::Cached), Auth::Cached));
}
