import { DEFAULT_OPENAI_RESPONSES_CONFIG } from "./catalogs.ts";
import { asNullableString, isRecord } from "./decoder_primitives.ts";
import type { OpenAIResponsesThinkingLevel, RedactedOpenAIResponsesConfig } from "./types.ts";

export const THINKING_LEVELS: readonly OpenAIResponsesThinkingLevel[] = [
  "auto", "none", "minimal", "low", "medium", "high", "xhigh",
];

export function isResponsesModelId(id: unknown): id is string {
  return typeof id === "string" && /^[A-Za-z0-9._:/-]{1,128}$/.test(id) &&
    !id.includes("..") && id.split("/").every((part) => part !== "" && part !== ".") &&
    "openai--".length + id.replaceAll("/", "~s").replaceAll(":", "~c").length <= 256;
}

export function parseRedactedOpenAIResponsesConfig(raw: unknown): RedactedOpenAIResponsesConfig | null {
  if (raw === undefined) return { ...DEFAULT_OPENAI_RESPONSES_CONFIG, enabled_models: [] };
  if (!isRecord(raw)) return null;
  const { base_url, enabled_models, api_key_configured, timeout_secs } = raw;
  const thinking_level = THINKING_LEVELS.find((level) => level === raw.thinking_level);
  const api_key_hint = asNullableString(raw.api_key_hint ?? null);
  if (
    typeof base_url !== "string" || !base_url.trim() ||
    !Array.isArray(enabled_models) || enabled_models.length > 100 || !enabled_models.every(isResponsesModelId) ||
    typeof api_key_configured !== "boolean" || api_key_hint === undefined ||
    typeof timeout_secs !== "number" || !Number.isSafeInteger(timeout_secs) || timeout_secs <= 0 ||
    !thinking_level
  ) return null;
  return { base_url, enabled_models, thinking_level, timeout_secs, api_key_configured, api_key_hint };
}
