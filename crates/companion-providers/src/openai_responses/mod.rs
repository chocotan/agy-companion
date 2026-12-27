use std::sync::Arc;
use std::time::Duration;

use companion_core::{
    AuthStore, OpenAiResponsesConfig, ProviderId, WakeDetector, parse_routing_slug,
};
use http::header::{self, HeaderValue};

use crate::{
    BoxFuture, ForwardRequest, ForwardResponse, PreparedRequestAuth, ProviderAdapter,
    ProviderError, ResolvedResponsesModel, ResponsesAdapter, ResponsesDialect,
};

#[cfg(test)]
mod tests;

#[derive(Clone)]
struct OpenAiResponsesDialect {
    config: OpenAiResponsesConfig,
    store: Arc<dyn AuthStore>,
}

impl ResponsesDialect for OpenAiResponsesDialect {
    type AuthContext = ();

    fn provider_name(&self) -> &'static str {
        ProviderId::OpenAiResponses.db_provider()
    }

    fn provider_display_name(&self) -> &'static str {
        "OpenAI Responses"
    }

    fn resolve_model(&self, url_model: &str) -> Result<ResolvedResponsesModel, ProviderError> {
        let routed = parse_routing_slug(url_model)
            .ok()
            .filter(|routed| {
                routed.target.provider == ProviderId::OpenAiResponses
                    && routed.effort.is_none()
                    && self
                        .config
                        .enabled_models
                        .contains(&routed.target.upstream_model)
            })
            .ok_or_else(|| {
                ProviderError::InvalidPath("unsupported OpenAI Responses model".into())
            })?;
        let effort = self.config.thinking_level.as_str();
        Ok(ResolvedResponsesModel {
            upstream_model: routed.target.upstream_model.clone(),
            canonical_model: routed.target.upstream_model,
            effort_override: (effort != "auto").then(|| effort.to_owned()),
            disable_reasoning: false,
        })
    }

    fn prepare_auth<'a>(
        &'a self,
        _session_id: Option<&'a str>,
        _force_refresh: bool,
    ) -> BoxFuture<'a, Result<PreparedRequestAuth, ProviderError>> {
        Box::pin(async move {
            let store = Arc::clone(&self.store);
            let creds = tokio::task::spawn_blocking(move || store.load_openai_responses())
                .await
                .map_err(|_| {
                    ProviderError::AuthStore("OpenAI Responses key lookup task failed".into())
                })?
                .map_err(|_| {
                    ProviderError::AuthStore("could not load OpenAI Responses key".into())
                })?
                .filter(|creds| creds.matches_base_url(&self.config.base_url))
                .ok_or_else(|| {
                    ProviderError::NotAuthenticated(
                        "OpenAI Responses API key is not configured for this endpoint".into(),
                    )
                })?;
            let key = creds.api_key.expose();
            let mut bearer = HeaderValue::from_str(&format!("Bearer {key}")).map_err(|_| {
                ProviderError::InvalidConfig("invalid OpenAI Responses API key".into())
            })?;
            bearer.set_sensitive(true);
            Ok(PreparedRequestAuth {
                headers: vec![(header::AUTHORIZATION, bearer)],
                context: (),
            })
        })
    }

    fn supports_transport_retries(&self) -> bool {
        false
    }
}

/// API-key Responses provider, independent of ChatGPT Codex sessions.
#[derive(Clone, Debug)]
pub struct OpenAiResponsesProvider {
    adapter: ResponsesAdapter<OpenAiResponsesDialect>,
}

impl OpenAiResponsesProvider {
    pub fn from_config_and_auth_store(
        config: &OpenAiResponsesConfig,
        store: Arc<dyn AuthStore>,
        wake_detector: Arc<WakeDetector>,
    ) -> Result<Self, ProviderError> {
        let dialect = OpenAiResponsesDialect {
            config: config.clone(),
            store,
        };
        let adapter = ResponsesAdapter::new(
            &config.base_url,
            dialect,
            Duration::from_secs(config.timeout_secs),
            wake_detector,
        )?;
        Ok(Self { adapter })
    }

    pub fn config(&self) -> &OpenAiResponsesConfig {
        &self.adapter.dialect().config
    }

    /// Checks the current endpoint-bound key locally, without an upstream probe.
    pub async fn is_configured(&self) -> bool {
        self.health_check().await.is_ok()
    }
}

impl ProviderAdapter for OpenAiResponsesProvider {
    fn name(&self) -> &'static str {
        self.adapter.name()
    }

    fn forward_gemini(
        &self,
        req: ForwardRequest,
    ) -> BoxFuture<'_, Result<ForwardResponse, ProviderError>> {
        self.adapter.forward_gemini(req)
    }

    fn health_check(&self) -> BoxFuture<'_, Result<(), ProviderError>> {
        self.adapter.health_check()
    }
}
