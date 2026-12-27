use std::sync::atomic::Ordering;

use companion_core::{MemoryAuthStore, OpenAiResponsesCredentials};
use serde_json::json;

use super::*;
use crate::{spawn_instant_connect_fail_https_server, translate_gemini_to_responses_request};

const SLUG: &str = "openai--team~smodel~ctag";

fn config() -> OpenAiResponsesConfig {
    OpenAiResponsesConfig {
        enabled_models: vec!["team/model:tag".into(), "gpt-5".into()],
        ..Default::default()
    }
}

#[test]
fn only_enabled_openai_ids_are_routable_without_effort_variants() {
    let mut dialect = OpenAiResponsesDialect {
        config: config(),
        store: Arc::new(MemoryAuthStore::new()),
    };
    for slug in [
        "codex--gpt-5",
        "gpt-5",
        "openai--other",
        "openai--gpt-5~ehigh",
    ] {
        assert!(
            matches!(
                dialect.resolve_model(slug),
                Err(ProviderError::InvalidPath(_))
            ),
            "{slug}"
        );
    }
    dialect.config.enabled_models.clear();
    assert!(dialect.resolve_model(SLUG).is_err());
}

#[test]
fn configured_effort_overrides_gemini_without_changing_the_upstream_model() {
    let mut dialect = OpenAiResponsesDialect {
        config: config(),
        store: Arc::new(MemoryAuthStore::new()),
    };
    for (setting, inbound, expected) in [
        ("auto", None, None),
        ("auto", Some("HIGH"), Some("high")),
        ("none", Some("HIGH"), Some("none")),
        ("minimal", Some("HIGH"), Some("minimal")),
        ("low", Some("HIGH"), Some("low")),
        ("medium", Some("HIGH"), Some("medium")),
        ("high", Some("OFF"), Some("high")),
        ("xhigh", None, Some("xhigh")),
    ] {
        dialect.config.thinking_level = serde_json::from_value(json!(setting)).unwrap();
        let mut request = json!({"contents":[{"parts":[{"text":"ping"}]}]});
        if let Some(level) = inbound {
            request["generationConfig"] = json!({"thinkingConfig":{"thinkingLevel":level}});
        }
        let translated = translate_gemini_to_responses_request(
            &dialect,
            &dialect.resolve_model(SLUG).unwrap(),
            &serde_json::to_vec(&request).unwrap(),
            false,
            Some("session"),
        )
        .unwrap();
        assert_eq!(translated["model"], "team/model:tag");
        assert_eq!(translated["store"], false);
        assert_eq!(translated["stream"], false);
        assert!(translated.get("prompt_cache_key").is_none());
        assert_eq!(
            translated.get("reasoning").cloned(),
            expected.map(|effort| json!({"effort":effort}))
        );
    }
}

#[tokio::test]
async fn auth_follows_key_rotation_but_never_crosses_endpoint_boundaries() {
    let store = Arc::new(MemoryAuthStore::new());
    let config = OpenAiResponsesConfig {
        base_url: "https://example.com/team/v1/responses/".into(),
        ..config()
    };
    let provider = OpenAiResponsesProvider::from_config_and_auth_store(
        &config,
        store.clone(),
        Arc::new(WakeDetector::new()),
    )
    .unwrap();
    assert_eq!(provider.name(), "openai-responses");
    assert_eq!(provider.config(), &config);
    assert!(!provider.is_configured().await);
    let dialect = provider.adapter.dialect();
    for key in ["sk-test-initial", "sk-test-replacement"] {
        let creds = OpenAiResponsesCredentials::parse(key, "https://example.com/team/v1").unwrap();
        store.save_openai_responses(&creds).unwrap();
        assert!(provider.is_configured().await);
        let auth = dialect.prepare_auth(Some("session"), false).await.unwrap();
        assert_eq!(auth.headers.len(), 1);
        assert_eq!(auth.headers[0].0, header::AUTHORIZATION);
        assert_eq!(auth.headers[0].1, format!("Bearer {key}"));
        assert!(auth.headers[0].1.is_sensitive());
    }
    let foreign =
        OpenAiResponsesCredentials::parse("sk-test-other", "https://example.com/other/v1").unwrap();
    store.save_openai_responses(&foreign).unwrap();
    assert!(!provider.is_configured().await);
    assert!(matches!(
        dialect.prepare_auth(None, false).await,
        Err(ProviderError::NotAuthenticated(_))
    ));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_connect_is_not_retried() {
    let (base_url, attempts, server) = spawn_instant_connect_fail_https_server().await;
    let store = Arc::new(MemoryAuthStore::new());
    store
        .save_openai_responses(&OpenAiResponsesCredentials::parse("sk-test", &base_url).unwrap())
        .unwrap();
    let provider = OpenAiResponsesProvider::from_config_and_auth_store(
        &OpenAiResponsesConfig {
            base_url,
            ..config()
        },
        store,
        Arc::new(WakeDetector::new()),
    )
    .unwrap();
    let result = provider
        .forward_gemini(ForwardRequest {
            path_and_query: format!("/v1beta/models/{SLUG}:generateContent"),
            body: "{}".into(),
            content_type: None,
            api_key_override: None,
            conversation_id: None,
        })
        .await;
    server.abort();
    assert!(matches!(result, Err(ProviderError::Upstream(_))));
    assert_eq!(attempts.load(Ordering::SeqCst), 1);
}
