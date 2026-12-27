import { PLACEHOLDER_API_KEY } from "./catalogs.ts";

export function validateApiKey(
  raw: string,
  provider: "gemini" | "ollama" | "openrouter" | "openai-responses" = "gemini",
): string | null {
  const trimmed = raw.trim();
  const label = {
    gemini: "Gemini", ollama: "Ollama", openrouter: "OpenRouter", "openai-responses": "OpenAI Responses",
  }[provider];
  if (!trimmed) {
    if (provider === "gemini") return "Paste a Google AI Studio API key first.";
    return `Paste an ${label} API key first.`;
  }
  if (trimmed.toLowerCase() === PLACEHOLDER_API_KEY) {
    return `Placeholder key cannot be saved. Paste a real ${label} API key.`;
  }
  if (!/^[\x21-\x7e]+$/.test(trimmed)) {
    return "API key must contain printable ASCII characters with no spaces.";
  }
  return null;
}

/** Client-side feedback only; the sidecar enforces the full upstream URL policy. */
export function validateUpstreamBaseUrl(raw: string): string | null {
  const trimmed = raw.trim();
  if (!trimmed) return "Enter a server URL.";
  if (/[^\x21-\x7e]|\\/.test(trimmed)) {
    return "Server URL must use printable ASCII without spaces or backslashes.";
  }
  if (/[?#]/.test(trimmed)) return "Server URL must not include query parameters or fragments.";
  const parts = /^https?:\/\/([^/]+)(\/.*)?$/i.exec(trimmed);
  if (!parts || !URL.canParse(trimmed)) {
    return "Enter a valid URL starting with http:// (localhost) or https://.";
  }
  const [, authority, path = "/"] = parts;
  if (authority.includes("@")) return "Server URL must not contain embedded credentials.";
  if (/:(?:0\d*)?$/.test(authority)) return "Use a port between 1 and 65535 without leading zeros.";
  const parsed = new URL(trimmed);
  if (parsed.protocol === "http:" && !/^(?:127\.0\.0\.1|localhost)(?::\d+)?$/i.test(authority)) {
    return "Remote servers must use https:// (http:// is allowed only on localhost / 127.0.0.1).";
  }
  if (parsed.pathname !== path) return "Remove dot segments and special characters from the URL path.";
  return null;
}
