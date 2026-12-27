use super::*;
use axum::Json;
use companion_core::{
    AuthStore, Config, FileAuthStore, OpenAiResponsesCredentials, OpenAiThinkingLevel,
};
use serde_json::{Value, json};

async fn fetch_picker(router: &Router) -> Value {
    let response = router
        .clone()
        .oneshot(
            Request::post("/v1internal:fetchAvailableModels")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from("{}"))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    serde_json::from_slice(&response.into_body().collect().await.unwrap().to_bytes()).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn openai_responses_picker_routes_only_configured_models_and_reloads_settings() {
    const ID: &str = "team/model-high:tag";
    const SLUG: &str = "openai--team~smodel-high~ctag";
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let host = format!("http://{}", listener.local_addr().unwrap());
    let (tx, mut rx) = mpsc::channel(4);
    let upstream = Router::new().route("/v1internal:fetchAvailableModels", post(|| async {
        Json(json!({"models":{"builtin":{"model":"MODEL_PLACEHOLDER_M1200"}}}))
    })).route("/custom/v1/responses", post(move |headers: HeaderMap, Json(body): Json<Value>| {
        let tx = tx.clone();
        async move {
            tx.send((headers, body)).await.unwrap();
            Json(json!({"id":"resp_test", "model":ID,"status":"completed",
                "output":[{"type":"message","role":"assistant","content":[{"type":"output_text","text":"ok"}]}],
                "usage":{"input_tokens":10,"output_tokens":2,"total_tokens":12}}))
        }
    }));
    tokio::spawn(async move { axum::serve(listener, upstream).await.unwrap() });
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("config.json");
    let mut cfg = Config::from_json_str(
        &json!({
            "cloudcode":{"upstream":host},
            "providers":{"openai_responses":{"base_url":format!("{host}/custom/v1/responses/"),
                "enabled_models":[ID],"thinking_level":"xhigh"}}
        })
        .to_string(),
        &path,
    )
    .unwrap();
    cfg.save_secure(&path).unwrap();
    let auth = FileAuthStore::for_config_path(&path).unwrap();
    let sink = Arc::new(RecordingSink::default());
    let router = build_router(
        ProxyState::from_config_with_options(
            cfg.clone(),
            sink.clone(),
            ProxyStateOptions {
                config_path: Some(path.clone()),
                env_fallback: false,
                ..Default::default()
            },
        )
        .unwrap(),
    );
    let picker_id = format!("companion/{SLUG}");
    assert!(
        fetch_picker(&router).await["models"]
            .get(&picker_id)
            .is_none()
    );
    auth.save_openai_responses(
        &OpenAiResponsesCredentials::parse(
            "synthetic-key",
            &cfg.providers.openai_responses.base_url,
        )
        .unwrap(),
    )
    .unwrap();
    let picker = fetch_picker(&router).await;
    let entry = &picker["models"][&picker_id];
    assert_eq!(entry["modelUrl"], format!("gemini-api://{SLUG}"));
    assert_eq!(entry["displayName"], format!("{ID} (OpenAI Responses)"));
    assert_eq!(
        picker["models"]["builtin"]["model"],
        "MODEL_PLACEHOLDER_M1200"
    );
    let slot = entry["model"]
        .as_str()
        .unwrap()
        .strip_prefix("MODEL_PLACEHOLDER_M")
        .unwrap()
        .parse::<u32>()
        .unwrap();
    assert!((1201..=1299).contains(&slot));

    let generate = |model: &str| {
        router.clone().oneshot(
        Request::post(format!("/v1beta/models/{model}:generateContent"))
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(r#"{"contents":[{"role":"user","parts":[{"text":"test"}]}],"generationConfig":{"thinkingConfig":{"thinkingLevel":"LOW"}}}"#)).unwrap())
    };
    assert_eq!(
        generate("openai--disabled").await.unwrap().status(),
        StatusCode::BAD_REQUEST
    );
    for (level, expected) in [
        (OpenAiThinkingLevel::XHigh, "xhigh"),
        (OpenAiThinkingLevel::None, "none"),
    ] {
        cfg.providers.openai_responses.thinking_level = level;
        cfg.save_secure(&path).unwrap();
        let response = generate(SLUG).await.unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let result: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(result["candidates"][0]["content"]["parts"][0]["text"], "ok");
        let (headers, body) = rx.try_recv().unwrap();
        assert_eq!(headers[header::AUTHORIZATION], "Bearer synthetic-key");
        assert!(!headers.contains_key("chatgpt-account-id"));
        assert_eq!(body["model"], ID);
        assert_eq!(body["reasoning"]["effort"], expected);
        assert_eq!(body["store"], false);
    }
    let events = sink.snapshot();
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].provider, "openai-responses");
    assert_eq!(events[0].model, ID);
    auth.clear_openai_responses().unwrap();
    assert_eq!(
        generate(SLUG).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    assert!(rx.try_recv().is_err());
}
