use companion_core::{
    FALLBACK_CODEX_CONTEXT_WINDOW, FALLBACK_CODEX_MAX_OUTPUT_TOKENS, compute_compaction_window,
    find_curated_codex_model,
};
use serde_json::{Value, json};

use super::catalog::apply_compaction_window_override;
use super::icons::{ModelIconFamily, model_icon_details_json};

/// Codex and API-key Responses models share capabilities, not routes or credentials.
pub(super) fn openai_model_details(
    model_id: &str,
    enum_name: &str,
    display_name: &str,
    model_url: String,
    supports_thinking: bool,
    thinking_level: Option<i32>,
) -> Value {
    let curated = find_curated_codex_model(model_id);
    let max_tokens = curated.map_or(FALLBACK_CODEX_CONTEXT_WINDOW, |m| m.context_window);
    let max_output_tokens =
        curated.map_or(FALLBACK_CODEX_MAX_OUTPUT_TOKENS, |m| m.max_output_tokens);
    let compaction_window = curated.map_or_else(
        || compute_compaction_window(max_tokens, max_output_tokens),
        |m| m.compaction_window,
    );
    let mut details = json!({
        "model": enum_name,
        "displayName": display_name,
        "modelUrl": model_url,
        "maxTokens": max_tokens,
        "maxOutputTokens": max_output_tokens,
        "supportsThinking": supports_thinking,
        "supportsThoughtCirculation": true,
        "supportsImages": true,
        "supportsVideo": false,
        "supportsPdf": false,
        "supportedMimeTypes": {"text/plain": true, "image/png": true, "image/jpeg": true, "image/webp": true},
        "apiProvider": "API_PROVIDER_GOOGLE_GEMINI",
        "modelProvider": "MODEL_PROVIDER_GOOGLE",
        "toolFormatterType": "TOOL_FORMATTER_TYPE_NONE",
        "iconDetails": model_icon_details_json(ModelIconFamily::OpenAi),
        "quotaInfo": {"remainingFraction": 1.0}
    });
    if let Some(level) = thinking_level {
        details["thinkingLevel"] = json!(level);
    }
    if let Some(map) = details.as_object_mut() {
        apply_compaction_window_override(map, None, compaction_window);
    }
    details
}
