use std::collections::HashSet;

use serde::{Deserialize, Serialize};

use super::{CoreError, DEFAULT_TIMEOUT_SECS, validate_upstream_url};
use crate::models::{CanonicalModelRef, ProviderId, try_encode_routing_slug};

pub const DEFAULT_OPENAI_RESPONSES_BASE_URL: &str = "https://api.openai.com/v1";
const MAX_ENABLED_MODELS: usize = 100;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OpenAiThinkingLevel {
    #[default]
    Auto,
    None,
    Minimal,
    Low,
    Medium,
    High,
    XHigh,
}

impl OpenAiThinkingLevel {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::None => "none",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct OpenAiResponsesConfig {
    pub base_url: String,
    pub enabled_models: Vec<String>,
    pub thinking_level: OpenAiThinkingLevel,
    pub timeout_secs: u64,
}

impl Default for OpenAiResponsesConfig {
    fn default() -> Self {
        Self {
            base_url: DEFAULT_OPENAI_RESPONSES_BASE_URL.into(),
            enabled_models: Vec::new(),
            thinking_level: OpenAiThinkingLevel::Auto,
            timeout_secs: DEFAULT_TIMEOUT_SECS,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OpenAiResponsesConfigPatch {
    pub base_url: Option<String>,
    pub enabled_models: Option<Vec<String>>,
    pub thinking_level: Option<OpenAiThinkingLevel>,
    pub timeout_secs: Option<u64>,
}

/// Treat `/responses` as an optional path suffix, never as a hostname.
pub(crate) fn openai_responses_root(raw: &str) -> Result<&str, CoreError> {
    fn strip_endpoint(url: &str) -> Option<&str> {
        url.strip_suffix("/responses")
            .filter(|base| base.contains("://"))
    }
    validate_upstream_url(raw)?;
    let url = raw.trim_end_matches('/');
    let Some(root) = strip_endpoint(url) else {
        return Ok(url);
    };
    let root = root.trim_end_matches('/');
    if strip_endpoint(root).is_some() {
        return Err(CoreError::InvalidBaseUrl {
            reason: "repeated /responses endpoint".into(),
        });
    }
    Ok(root)
}

impl OpenAiResponsesConfig {
    pub fn is_default(&self) -> bool {
        *self == Self::default()
    }

    pub(super) fn normalize(&mut self) -> Result<(), CoreError> {
        self.base_url
            .truncate(openai_responses_root(&self.base_url)?.len());
        let mut seen = HashSet::new();
        let mut models = Vec::new();
        for raw in &self.enabled_models {
            let id = raw.trim_matches(' ');
            if seen.insert(id) {
                Self::validate_model_count(seen.len())?;
                models.push(id.to_owned());
            }
        }
        self.enabled_models = models;
        Ok(())
    }

    fn validate_model_count(count: usize) -> Result<(), CoreError> {
        if count > MAX_ENABLED_MODELS {
            return Err(CoreError::InvalidModel {
                reason: format!(
                    "openai_responses supports at most {MAX_ENABLED_MODELS} enabled models"
                ),
            });
        }
        Ok(())
    }

    pub fn validate(&self) -> Result<(), CoreError> {
        openai_responses_root(&self.base_url)?;
        if self.timeout_secs == 0 {
            return Err(CoreError::InvalidTimeout);
        }
        Self::validate_model_count(self.enabled_models.len())?;
        for model in &self.enabled_models {
            let target = CanonicalModelRef {
                provider: ProviderId::OpenAiResponses,
                upstream_model: model.clone(),
            };
            try_encode_routing_slug(&target, None).map_err(|error| CoreError::InvalidModel {
                reason: error.to_string(),
            })?;
        }
        Ok(())
    }

    pub(super) fn apply_patch(
        &mut self,
        patch: OpenAiResponsesConfigPatch,
    ) -> Result<(), CoreError> {
        if let Some(url) = patch.base_url {
            self.base_url = url.trim_matches(' ').to_owned();
        }
        if let Some(models) = patch.enabled_models {
            self.enabled_models = models;
        }
        if let Some(level) = patch.thinking_level {
            self.thinking_level = level;
        }
        if let Some(timeout) = patch.timeout_secs {
            self.timeout_secs = timeout;
        }
        self.normalize()
    }
}
