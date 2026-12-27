import assert from "node:assert/strict";
import { test, type TestContext } from "node:test";
import { setImmediate } from "node:timers/promises";
import { mountApp } from "../src/app.ts";
import { parseSettingsSnapshot } from "../src/decoders.ts";
import { formatModelLabel, formatProviderBadge, formatProviderFullName, getModelListPrice } from "../src/pricing.ts";
import { chooseInitialTab } from "../src/state.ts";
import type { SettingsSnapshot } from "../src/types.ts";
import { FakeEvent, installFakeDom, type FakeElement } from "./fake_dom.ts";
import { loadFixture } from "./helpers/fixtures.ts";

const defaults = {
  base_url: "https://api.openai.com/v1",
  enabled_models: [],
  thinking_level: "auto",
  timeout_secs: 900,
  api_key_configured: false,
  api_key_hint: null,
};
const configured = {
  ...defaults,
  base_url: "https://example.test/v1",
  enabled_models: ["team/Model:tag", "gpt-6.3-astra"],
  thinking_level: "high",
  api_key_configured: true,
  api_key_hint: "sk-…1234",
};

function snapshot(provider?: unknown) {
  const raw = loadFixture<SettingsSnapshot>("settings_snapshot_day0_offline.json");
  return { ...raw, config: { ...raw.config, providers: { ...raw.config.providers, openai_responses: provider } } };
}

test("Responses defaults when omitted, decodes only redacted fields and rejects malformed settings", () => {
  assert.deepEqual(parseSettingsSnapshot(snapshot())?.config.providers.openai_responses, defaults);
  const parsed = parseSettingsSnapshot(snapshot({ ...configured, api_key: "never-retain" }));
  assert.ok(parsed);
  assert.deepEqual(parsed.config.providers.openai_responses, configured);
  assert.equal(chooseInitialTab(parsed), "monitor");
  for (const invalid of [
    { thinking_level: "max" }, { enabled_models: [42] }, { enabled_models: ["a b"] },
    { enabled_models: ["a/./b"] }, { enabled_models: ["a//b"] }, { enabled_models: ["a..b"] },
    { timeout_secs: 0 }, { api_key_configured: "yes" }, { base_url: null },
  ]) {
    assert.equal(parseSettingsSnapshot(snapshot({ ...configured, ...invalid })), null);
  }
});

test("Monitor and Usage distinguish Responses from Codex, decode slugs and strip the picker suffix", () => {
  const provider = "openai-responses";
  assert.equal(formatProviderBadge(provider, "proxy"), "OpenAI Responses");
  assert.equal(formatProviderFullName(provider), "OpenAI Responses");
  assert.equal(formatModelLabel("openai--team~sModel~ctag", []), "team/Model:tag");
  assert.equal(formatModelLabel("team/Model:tag", [], "Team (OpenAI Responses)", provider), "Team");
  assert.equal(formatModelLabel("ocgo-my-model", [], null, provider), "ocgo-my-model");
  assert.deepEqual(getModelListPrice("openai--gpt-6.3-astra"), getModelListPrice("gpt-6.3-astra"));
  assert.equal(getModelListPrice("team/Model:tag", provider), null);
});

async function mountPanel(t: TestContext, initial?: unknown) {
  const env = installFakeDom();
  const root = env.document.createElement("div");
  root.id = "app";
  env.document.body.append(root);
  const hostEvents = env.document.createElement("div");
  Object.assign(env.window, {
    location: new URL("https://example.test/?token=fake-sidecar-token"),
    addEventListener: hostEvents.addEventListener.bind(hostEvents),
  });
  let current = initial;
  const saves: unknown[] = [];
  let pending = Promise.withResolvers<Response>();
  t.mock.method(globalThis, "fetch", async (path: string, init?: RequestInit) => {
    if (path === "/_api/get_opencode_go") {
      return Response.json({ api_key_configured: false, enabled_models: [], supported_models: [] });
    }
    if (path === "/_api/get_settings") return Response.json(snapshot(current));
    assert.equal(path, "/_api/save_settings");
    saves.push(JSON.parse(String(init?.body)));
    return pending.promise;
  });
  const mounted = mountApp();
  t.after(() => { mounted?.destroy(); env.teardown(); });
  await setImmediate();
  root.querySelector("#tab-settings")!.click();
  const card = root.querySelector('[data-provider="openai-responses"]');
  assert.ok(card);
  const button = (label: string) => card.querySelectorAll("button").find((b) => b.textContent === label)!;
  return {
    root, card, button, saves,
    key: card.querySelector("#openai-responses-api-key")!,
    url: card.querySelector("#openai-responses-base-url")!,
    models: card.querySelector("textarea")!,
    thinking: card.querySelector("select")!,
    async poll(provider: unknown) {
      current = provider;
      env.flushTimers();
      await setImmediate();
    },
    async failed() {
      pending.resolve(Response.json({ error: "Save failed" }, { status: 400 }));
      pending = Promise.withResolvers<Response>();
      await setImmediate();
    },
    async saved(provider: unknown) {
      current = provider;
      pending.resolve(Response.json(snapshot(current)));
      pending = Promise.withResolvers<Response>();
      await setImmediate();
    },
  };
}

function edit(field: FakeElement, text: string) {
  field.value = text;
  field.dispatchEvent(new FakeEvent("input", { bubbles: true }));
}

test("one save covers drafts across polls, locks other writes, then allows pausing without resending the key", async (t) => {
  const { root, card, key, url, models, thinking, button, saves, poll, saved } = await mountPanel(t);
  assert.equal(url.value, defaults.base_url);
  assert.equal(thinking.value, "auto");
  assert.equal(key.type, "password");
  assert.equal(button("Test"), undefined);
  edit(url, "https://example.test/v1/responses");
  edit(models, "team/Model:tag, gpt-6.3-astra\nteam/Model:tag");
  edit(thinking, "high");
  edit(key, "  fake-key  ");
  await poll(undefined);
  const save = button("Save");
  save.click();
  assert.deepEqual(saves, [{ providers: { openai_responses: {
    base_url: "https://example.test/v1/responses", enabled_models: configured.enabled_models,
    thinking_level: "high", api_key: { set: "fake-key" },
  } } }]);
  assert.ok(save.disabled && key.disabled && url.disabled && models.disabled && thinking.disabled);
  assert.ok(root.querySelector('[data-provider="codex"] button')!.disabled);
  await saved(configured);
  assert.equal(url.value, configured.base_url);
  assert.equal(key.value, "");
  assert.ok(card.textContent.includes(configured.api_key_hint));
  assert.ok(!card.textContent.includes("fake-key"));
  edit(url, `${configured.base_url}/responses/`);
  edit(models, "");
  save.click();
  assert.deepEqual(saves[1], { providers: { openai_responses: {
    base_url: `${configured.base_url}/responses/`, enabled_models: [], thinking_level: "high",
  } } });
  await saved({ ...configured, enabled_models: [] });
  assert.equal(models.value, "");
});

test("rejects invalid IDs and silent key transfers, wipes replacement on clear and external removal", async (t) => {
  const { root, card, key, url, models, button, saves, poll, saved } = await mountPanel(t, configured);
  for (const invalid of ["a?b", "a/./b", "/a", "a/", "a//b", "a..b", "m".repeat(129), ":".repeat(128),
    Array.from({ length: 101 }, (_, i) => `a${i}`).join("\n")]) {
    edit(models, invalid);
    button("Save").click();
    assert.equal(models.getAttribute("aria-invalid"), "true");
  }
  edit(models, "new-model");
  edit(url, "https://different.example.test/v1");
  button("Save").click();
  assert.match(card.querySelector('.status-line.err[role="status"]')!.textContent, /key/i);
  assert.deepEqual(saves, []);
  edit(key, "replacement");
  button("Clear").click();
  assert.equal(key.value, "");
  const confirm = card.querySelector(".confirm-row")!;
  assert.equal(confirm.hidden, false);
  confirm.querySelectorAll("button").find((b) => b.textContent === "Cancel")!.click();
  assert.ok(confirm.hidden && !url.disabled && !key.disabled);
  assert.equal(models.value, "new-model");
  button("Clear").click();
  assert.deepEqual(saves, []);
  button("Confirm clear").click();
  assert.deepEqual(saves, [{ providers: { openai_responses: { api_key: "clear" } } }]);
  await saved({ ...configured, api_key_configured: false, api_key_hint: undefined });
  assert.ok(confirm.hidden && !key.disabled && button("Clear").hidden);
  assert.equal(url.value, "https://different.example.test/v1");
  await poll(configured);
  edit(key, "replacement");
  root.querySelector("#tab-monitor")!.click();
  await poll(undefined);
  assert.equal(key.value, "");
});

test("only trusted URL forms can be saved; failed key rotation preserves its intended destination", async (t) => {
  const { card, key, url, models, button, saves, poll, failed } = await mountPanel(t, configured);
  edit(key, "replacement");
  for (const invalid of ["http://remote.test", "http://127.1", "https://user@remote.test/v1",
    "https://remote.test/a/../v1", "https://remote.test/v1/responses/responses"]) {
    edit(url, invalid);
    button("Save").click();
    assert.equal(url.getAttribute("aria-invalid"), "true", invalid);
  }
  assert.deepEqual(saves, []);
  edit(url, "http://127.0.0.1:8080/v1");
  button("Save").click();
  assert.deepEqual(saves, [{ providers: { openai_responses: {
    base_url: url.value, enabled_models: configured.enabled_models,
    thinking_level: "high", api_key: { set: "replacement" },
  } } }]);
  await failed();
  await poll(configured);
  assert.equal(card.querySelector('.status-line.err[role="status"]')?.textContent, "Save failed");
  assert.equal(key.value, "replacement");
  assert.equal(url.value, "http://127.0.0.1:8080/v1");
  assert.equal(button("Save").disabled, false);
  button("Cancel").click();
  assert.equal(url.value, configured.base_url);
  assert.equal(models.value, configured.enabled_models.join("\n"));
  assert.equal(key.value, "");
  assert.ok(button("Save").disabled);
});
