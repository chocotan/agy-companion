use super::*;

fn patch(fields: Value) -> SaveSettingsArgs {
    serde_json::from_value(json!({"providers": {"openai_responses": fields}}))
        .expect("settings patch")
}

fn provider(snapshot: &SettingsSnapshot) -> Value {
    serde_json::to_value(&snapshot.config.providers).unwrap()["openai_responses"].take()
}

#[tokio::test]
async fn openai_responses_save_binds_keys_and_redacts_all_snapshots() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("config.json");
    config_with_port(free_closed_port().await)
        .save_secure(&path)
        .unwrap();
    let server = isolated_ui_server(&tmp, path.clone());
    let key = "sk-test-responses-private-1234";
    let args = patch(json!({
        "api_key": {"set": key}, "base_url": "https://example.org/v1/responses/",
        "enabled_models": ["team/model:tag"], "thinking_level": "high", "timeout_secs": 123
    }));
    assert!(!format!("{args:?}").contains(key));
    let saved = server
        .save_settings_snapshot(args, None)
        .await
        .expect("configure");
    let expected = json!({
        "api_key_configured": true, "api_key_hint": companion_core::api_key_hint(Some(key)),
        "base_url": "https://example.org/v1", "enabled_models": ["team/model:tag"],
        "thinking_level": "high", "timeout_secs": 123
    });
    let loaded = server.get_settings_snapshot(None).await.unwrap();
    for snapshot in [saved, loaded] {
        assert_eq!(provider(&snapshot), expected);
        assert!(!serde_json::to_string(&snapshot).unwrap().contains(key));
    }
    assert!(!fs::read_to_string(&path).unwrap().contains(key));
    let old_auth = server.auth_store.load_openai_responses().unwrap().unwrap();
    assert!(old_auth.matches_base_url("https://example.org/v1"));
    let paused = server
        .save_settings_snapshot(
            patch(json!({
                "base_url": "https://example.org/v1/", "enabled_models": []
            })),
            None,
        )
        .await
        .unwrap();
    assert_eq!(provider(&paused)["api_key_configured"], true);
    assert_eq!(provider(&paused)["enabled_models"], json!([]));
    assert_eq!(
        server.auth_store.load_openai_responses().unwrap().unwrap(),
        old_auth
    );

    let new_url = "https://other.example.org/v1";
    let old_config = fs::read(&path).unwrap();
    for invalid in [
        json!({"base_url": new_url}),
        json!({"base_url": new_url, "api_key": {"set": "invalid\nkey"}}),
        json!({"base_url": "http://example.org", "api_key": {"set": key}}),
        json!({"timeout_secs": 0, "api_key": "clear"}),
    ] {
        let args = serde_json::from_value(json!({"providers": {
            "openai_responses": invalid,
            "gemini": {"api_key": {"set": "AIzaSyOtherSettings0001"}}
        }}))
        .unwrap();
        let err = server.save_settings_snapshot(args, None).await.unwrap_err();
        assert!(!err.contains(key) && !err.contains("invalid\nkey"));
        assert_eq!(fs::read(&path).unwrap(), old_config);
        assert_eq!(
            server.auth_store.load_openai_responses().unwrap().unwrap(),
            old_auth
        );
        assert!(server.auth_store.load_gemini().unwrap().is_none());
    }
    let rotated = server
        .save_settings_snapshot(
            patch(json!({
                "base_url": new_url, "api_key": {"set": "sk-test-responses-rotated-5678"}
            })),
            None,
        )
        .await
        .unwrap();
    let rotated = provider(&rotated);
    assert_eq!(rotated["base_url"], new_url);
    assert_eq!(rotated["api_key_configured"], true);
    assert_eq!(rotated["api_key_hint"], "sk-t...5678");

    // A config edited by another process cannot inherit the old key or its hint.
    fs::write(&path, old_config).unwrap();
    let stale = provider(&server.get_settings_snapshot(None).await.unwrap());
    assert_eq!(stale["api_key_configured"], false);
    assert!(stale["api_key_hint"].is_null());
    assert!(
        server
            .save_settings_snapshot(patch(json!({"base_url": new_url})), None)
            .await
            .is_err()
    );
    let cleared = server
        .save_settings_snapshot(
            patch(json!({
                "base_url": new_url, "api_key": "clear"
            })),
            None,
        )
        .await
        .unwrap();
    assert_eq!(provider(&cleared)["api_key_configured"], false);
    assert!(provider(&cleared)["api_key_hint"].is_null());
    assert!(server.auth_store.load_openai_responses().unwrap().is_none());
}

#[tokio::test]
async fn openai_responses_corrupt_auth_blocks_unrelated_writes_but_can_be_cleared() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("config.json");
    config_with_port(free_closed_port().await)
        .save_secure(&path)
        .unwrap();
    let server = isolated_ui_server(&tmp, path.clone());
    let auth = FileAuthStore::for_config_path(&path).unwrap();
    fs::create_dir_all(auth.auth_dir().unwrap()).unwrap();
    let secret = "sk-test-invalid-binding-1234";
    write_raw_secure(
        &auth.openai_responses_path(),
        &json!({
            "base_url": "http://example.org", "api_key": secret
        })
        .to_string(),
    );
    let err = server.get_settings_snapshot(None).await.unwrap_err();
    assert!(!err.contains(secret));
    let args = serde_json::from_value(json!({"providers": {
        "gemini": {"api_key": {"set": "AIzaSyOtherSettings0001"}}
    }}))
    .unwrap();
    assert!(server.save_settings_snapshot(args, None).await.is_err());
    assert!(auth.load_gemini().unwrap().is_none());
    server
        .save_settings_snapshot(patch(json!({"api_key": "clear"})), None)
        .await
        .unwrap();
    assert!(!auth.openai_responses_path().exists());
}

#[tokio::test]
async fn openai_responses_key_write_failure_rolls_back_other_providers() {
    use companion_core::{CodexCredentials, CoreError, OllamaCredentials, OpenRouterCredentials};

    // Keep AuthStore's unsupported OpenAI Responses write, with working older providers.
    struct LegacyStore(MemoryAuthStore);
    impl AuthStore for LegacyStore {
        fn auth_dir(&self) -> Option<&Path> {
            self.0.auth_dir()
        }
        fn load_gemini(&self) -> Result<Option<GeminiCredentials>, CoreError> {
            self.0.load_gemini()
        }
        fn save_gemini(&self, creds: &GeminiCredentials) -> Result<(), CoreError> {
            self.0.save_gemini(creds)
        }
        fn clear_gemini(&self) -> Result<(), CoreError> {
            self.0.clear_gemini()
        }
        fn load_codex(&self) -> Result<Option<CodexCredentials>, CoreError> {
            self.0.load_codex()
        }
        fn save_codex(&self, creds: &CodexCredentials) -> Result<(), CoreError> {
            self.0.save_codex(creds)
        }
        fn clear_codex(&self) -> Result<(), CoreError> {
            self.0.clear_codex()
        }
        fn load_ollama(&self) -> Result<Option<OllamaCredentials>, CoreError> {
            self.0.load_ollama()
        }
        fn save_ollama(&self, creds: &OllamaCredentials) -> Result<(), CoreError> {
            self.0.save_ollama(creds)
        }
        fn clear_ollama(&self) -> Result<(), CoreError> {
            self.0.clear_ollama()
        }
        fn load_openrouter(&self) -> Result<Option<OpenRouterCredentials>, CoreError> {
            self.0.load_openrouter()
        }
        fn save_openrouter(&self, creds: &OpenRouterCredentials) -> Result<(), CoreError> {
            self.0.save_openrouter(creds)
        }
        fn clear_openrouter(&self) -> Result<(), CoreError> {
            self.0.clear_openrouter()
        }
    }

    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("config.json");
    let mut cfg = config_with_port(free_closed_port().await);
    cfg.usage_dir = Some(tmp.path().join("usage"));
    cfg.save_secure(&path).unwrap();
    let store = Arc::new(LegacyStore(MemoryAuthStore::new()));
    let old_ollama = OllamaCredentials::parse("ollama-before-1234").unwrap();
    let old_openrouter = OpenRouterCredentials::parse("sk-or-before-1234").unwrap();
    store.save_ollama(&old_ollama).unwrap();
    store.save_openrouter(&old_openrouter).unwrap();
    let server = isolated_ui_server_with(&tmp, path, |opts| {
        opts.auth_store_override = Some(store.clone());
    });
    for mut providers in [
        json!({}),
        json!({
            "ollama": {"api_key": "clear"},
            "openrouter": {"api_key": {"set": "sk-or-after-5678"}}
        }),
    ] {
        providers["gemini"] = json!({"api_key": {"set": "AIzaSyOtherSettings0001"}});
        providers["openai_responses"] = json!({"api_key": {"set": "sk-test-responses-1234"}});
        let args = serde_json::from_value(json!({"providers": providers})).unwrap();
        let err = server.save_settings_snapshot(args, None).await.unwrap_err();
        assert!(err.contains("OpenAI Responses"));
        assert!(store.load_gemini().unwrap().is_none());
        assert_eq!(store.load_ollama().unwrap().as_ref(), Some(&old_ollama));
        assert_eq!(
            store.load_openrouter().unwrap().as_ref(),
            Some(&old_openrouter)
        );
    }
}

#[cfg(unix)]
#[tokio::test]
async fn openai_responses_config_write_failure_restores_bound_key() {
    let tmp = TempDir::new().unwrap();
    let path = tmp.path().join("config.json");
    config_with_port(free_closed_port().await)
        .save_secure(&path)
        .unwrap();
    let server = isolated_ui_server(&tmp, path);
    server
        .save_settings_snapshot(
            patch(json!({"api_key": {"set": "sk-test-responses-old-1234"}})),
            None,
        )
        .await
        .unwrap();
    let original = server.auth_store.load_openai_responses().unwrap().unwrap();
    for key in [json!({"set": "sk-test-responses-new-5678"}), json!("clear")] {
        // The auth directory stays writable, but atomic config replacement must fail.
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o500)).unwrap();
        let result = server
            .save_settings_snapshot(
                patch(json!({
                    "api_key": key, "base_url": "https://other.example.org/v1"
                })),
                None,
            )
            .await;
        fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o700)).unwrap();
        assert!(result.is_err());
        assert_eq!(
            server.auth_store.load_openai_responses().unwrap().unwrap(),
            original
        );
    }
}
