---
status: canonical
last_verified: 2026-12-27
---

# OpenAI Responses (API key)

This provider is separate from ChatGPT Codex. It uses the shared Responses adapter, including Gemini request translation, tool calls, unary and SSE output and usage accounting. There is no OAuth, Codex account header, catalog discovery, quota probe or fallback to another provider.

## Settings and trust boundary

`save_settings` accepts `providers.openai_responses` with the usual API key patch and these non-secret fields:

| Field | Default | Contract |
| --- | --- | --- |
| `base_url` | `https://api.openai.com/v1` | API root including any deployment path. A trailing `/responses` is optional. Append `/responses` once; HTTPS except loopback, no redirects, credentials, query or fragment. |
| `enabled_models` | `[]` | Up to 100 user-supplied model IDs in first-seen order. Empty pauses this provider. |
| `thinking_level` | `auto` | Follow the incoming thinking configuration; `none`, `minimal`, `low`, `medium`, `high` or `xhigh` instead force `reasoning.effort` for all enabled models. Availability depends on the upstream model. |
| `timeout_secs` | `900` | Positive upstream timeout. |

The key is bound to the normalized base URL in owner-only `auth/openai-responses.json`, never in `config.json`. Enter a new key or clear the current one when changing endpoints. A mismatched key cannot authorize a request, even during a hot reload. Only key presence and a masked hint may reach the panel. Requests use Bearer authorization and `store: false`; the chosen upstream still receives conversation data and controls its own retention policy.

## Routing

With a matching key, each configured model gets a distinct `(OpenAI Responses)` picker entry in the `M1200..=M1299` band. The [canonical codec](../decisions/0003-canonical-model-routing-slug.md) gives `team/model:tag` the wire ID `openai--team~smodel~ctag`. Only configured model IDs are routable. No additional thinking variants are generated; changing the level does not change model identity. Usage is attributed to `openai-responses` and the bare upstream ID, including when that ID also exists in Codex.
