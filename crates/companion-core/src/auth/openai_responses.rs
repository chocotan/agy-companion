use std::path::Path;

use serde::{Deserialize, Serialize};

use super::{
    AUTH_SCHEMA_VERSION, ApiKeyLabels, CoreError, SecretString, default_auth_schema_version,
    parse_bearer_api_key, validate_bearer_api_key,
};
use crate::config::openai_responses_root;
use crate::validation::PROXY_PLACEHOLDER_API_KEY;

pub const OPENAI_RESPONSES_AUTH_FILENAME: &str = "openai-responses.json";
const KEY_LABELS: ApiKeyLabels = ApiKeyLabels {
    field: "OpenAI Responses API key",
    product: "OpenAI Responses API key",
};

/// The endpoint is part of the credential, not inferred from the current config on load.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct OpenAiResponsesCredentials {
    pub schema_version: u32,
    pub api_key: SecretString,
    base_url: String,
}

impl OpenAiResponsesCredentials {
    pub fn parse(raw: &str, base_url: &str) -> Result<Self, CoreError> {
        Ok(Self {
            schema_version: AUTH_SCHEMA_VERSION,
            api_key: parse_bearer_api_key(raw, KEY_LABELS)?,
            base_url: openai_responses_root(base_url)?.to_owned(),
        })
    }

    pub fn validate(&self) -> Result<(), CoreError> {
        validate_bearer_api_key(self.schema_version, &self.api_key, KEY_LABELS)
    }

    pub fn matches_base_url(&self, base_url: &str) -> bool {
        openai_responses_root(base_url).is_ok_and(|root| root == self.base_url)
    }

    pub fn api_key_hint(&self) -> Option<String> {
        crate::redaction::api_key_hint(Some(self.api_key.expose()))
    }

    pub fn from_json_str(raw: &str, path: &Path) -> Result<Option<Self>, CoreError> {
        #[derive(Deserialize)]
        struct Stored {
            #[serde(default = "default_auth_schema_version")]
            schema_version: u32,
            api_key: Option<String>,
            base_url: Option<String>,
        }
        let stored: Stored = serde_json::from_str(raw).map_err(|err| CoreError::ParseAuth {
            path: path.to_path_buf(),
            line: err.line(),
            column: err.column(),
        })?;
        if stored.schema_version != AUTH_SCHEMA_VERSION {
            return Err(CoreError::UnsupportedAuthSchemaVersion {
                found: stored.schema_version,
                supported: AUTH_SCHEMA_VERSION,
            });
        }
        let Some(key) = stored.api_key else {
            return Ok(None);
        };
        if matches!(key.trim_matches(' '), "" | PROXY_PLACEHOLDER_API_KEY) {
            return Ok(None);
        }
        let base_url = stored
            .base_url
            .ok_or_else(|| CoreError::InvalidAuthCredentials {
                reason: "OpenAI Responses API key has no endpoint binding".into(),
            })?;
        Self::parse(&key, &base_url).map(Some)
    }
}
