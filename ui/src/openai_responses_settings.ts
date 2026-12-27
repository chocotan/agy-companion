import { DEFAULT_OPENAI_RESPONSES_CONFIG } from "./catalogs.ts";
import { el } from "./dom.ts";
import { isResponsesModelId, THINKING_LEVELS } from "./openai_responses_decoders.ts";
import type { ProviderActionSet } from "./provider_actions.ts";
import { createApiKeySection } from "./provider_card.ts";
import { validateApiKey, validateUpstreamBaseUrl } from "./provider_validation.ts";
import type { AppState, InlineFeedback, OpenAIResponsesSettingsPatch } from "./types.ts";

function endpointRoot(url: string): string {
  const trimmed = url.replace(/\/+$/, "");
  const root = trimmed.replace(/\/responses$/, "");
  return root.includes("://") ? root.replace(/\/+$/, "") : trimmed;
}

export function createOpenAIResponsesCard(save: ProviderActionSet["saveOpenAIResponses"]) {
  const fields = el("div");
  const url = el("input", "inp mono");
  url.id = "openai-responses-base-url";
  url.type = "url";
  url.spellcheck = false;
  url.autocomplete = "off";
  const models = el("textarea", "inp mono");
  models.id = "openai-responses-models";
  models.rows = 2;
  models.spellcheck = false;
  models.placeholder = "gpt-6.3-astra";
  const thinking = el("select", "inp");
  thinking.id = "openai-responses-thinking-level";
  for (const level of THINKING_LEVELS) {
    const option = el("option", null, level === "auto" ? "Auto · Follow request" : level);
    option.value = level;
    thinking.append(option);
  }
  const label = (id: string, text: string) => {
    const node = el("label", "field-lbl", text);
    node.setAttribute("for", id);
    return node;
  };
  const hint = (field: HTMLElement, text: string) => {
    const node = el("div", "status-line", text);
    node.id = `${field.id}-hint`;
    field.setAttribute("aria-describedby", node.id);
    return node;
  };
  fields.append(
    label(url.id, "Base URL"), url,
    hint(url, "Use a trusted endpoint. It receives your key and prompts."),
    label(models.id, "Enabled models"), models,
    hint(models, "Up to 100 IDs, one per line or comma-separated. Leave empty to pause."),
    label(thinking.id, "Thinking level · All models"), thinking,
  );

  let current = DEFAULT_OPENAI_RESPONSES_CONFIG;
  let dirty = false;
  let clearConfirmOpen = false;
  let canCall = false;
  let writeBusy = false;
  let saving = false;
  let feedback: InlineFeedback | null = null;

  const key = createApiKeySection({
    provider: "openai-responses",
    title: "OpenAI Responses",
    inputId: "openai-responses-api-key",
    inputLabel: "OpenAI Responses API key",
    unconfiguredPlaceholder: "Paste API key",
    replacePlaceholder: "Leave blank to keep key",
    confirmClearPrompt: "Remove stored OpenAI Responses API key?",
    configuredFallbackText: "Configured",
    getKeyVisibility: "when-unconfigured",
    feedbackTarget: "status-line",
    fieldsBeforeKey: fields,
    onDraftChange: edited,
    onCancelKeyEdit: () => {
      dirty = false;
      key.clearKeyInputDom();
      edited();
    },
    onSaveKey: submit,
    onToggleClearConfirm: () => {
      key.clearKeyInputDom();
      feedback = null;
      clearConfirmOpen = !clearConfirmOpen;
      render();
    },
    onCancelClear: edited,
    onClearKey: () => commit({ api_key: "clear" }),
  });

  function edited(): void {
    feedback = null;
    clearConfirmOpen = false;
    for (const input of [url, models, thinking]) input.removeAttribute("aria-invalid");
    render();
  }
  fields.addEventListener("input", () => {
    dirty = true;
    edited();
  });

  function invalid(text: string, field?: HTMLElement): void {
    feedback = { tone: "err", text };
    key.setFeedbackDom(feedback);
    if (field) {
      field.setAttribute("aria-invalid", "true");
      field.focus();
    } else {
      key.focusKeyInput();
    }
  }

  function submit(): void {
    const base_url = url.value.trim();
    const urlError = validateUpstreamBaseUrl(base_url);
    if (urlError) return invalid(urlError, url);
    const root = endpointRoot(base_url);
    if (endpointRoot(root) !== root) return invalid("Include /responses only once.", url);
    const enabled_models = [...new Set(models.value.split(/[,\n]/).map((id) => id.trim()).filter(Boolean))];
    if (enabled_models.length > 100) return invalid("Enter at most 100 model IDs.", models);
    if (!enabled_models.every(isResponsesModelId)) {
      return invalid("Use 1–128 letters, digits or . _ - / : per ID. Avoid .., empty path segments and long runs of separators.", models);
    }
    const thinking_level = THINKING_LEVELS.find((level) => level === thinking.value);
    if (!thinking_level) return invalid("Select a thinking level.", thinking);
    const draft = key.getDraftValue().trim();
    if (!draft && current.api_key_configured && root !== endpointRoot(current.base_url)) {
      return invalid("Re-enter or clear the API key before changing the endpoint.");
    }
    const patch: OpenAIResponsesSettingsPatch = { base_url, enabled_models, thinking_level };
    if (draft) {
      const error = validateApiKey(draft, "openai-responses");
      if (error) return invalid(error);
      patch.api_key = { set: draft };
    }
    commit(patch);
  }

  function commit(patch: OpenAIResponsesSettingsPatch): void {
    feedback = null;
    save(patch, (error) => {
      if (error !== null) {
        feedback = { tone: "err", text: error };
        return;
      }
      if (patch.api_key !== "clear") dirty = false;
      clearConfirmOpen = false;
      key.clearKeyInputDom();
    });
  }

  function render(): void {
    // Keep the whole draft together: a poll must never change the destination of a typed key.
    const draft = key.getDraftValue();
    if (!dirty && !draft) {
      url.value = current.base_url;
      models.value = current.enabled_models.join("\n");
      thinking.value = current.thinking_level;
    }
    const disabled = !canCall || writeBusy || clearConfirmOpen;
    url.disabled = models.disabled = thinking.disabled = disabled;
    key.update({
      configured: current.api_key_configured,
      apiKeyHint: current.api_key_hint,
      keyEditOpen: !clearConfirmOpen,
      clearConfirmOpen,
      canCall,
      writeBusy,
      saving: saving && !clearConfirmOpen,
      clearing: saving && clearConfirmOpen,
      testing: false,
      inputDisabled: disabled,
      cancelEditDisabled: disabled,
      draft,
      feedback,
    });
    key.setSaveAndTestDisabled(disabled || (!dirty && !draft.trim()), true);
  }

  return {
    root: key.root,
    clearKeyInputDom: () => {
      key.clearKeyInputDom();
      clearConfirmOpen = false;
    },
    update: (state: AppState, busy: boolean) => {
      current = state.snapshot?.config.providers.openai_responses ?? DEFAULT_OPENAI_RESPONSES_CONFIG;
      canCall = state.connected && !state.standalone && state.snapshot !== null &&
        state.sidecarStatus !== "session_expired" && state.sidecarStatus !== "disconnected";
      writeBusy = busy;
      saving = state.openaiResponsesBusy === true;
      render();
    },
  };
}
