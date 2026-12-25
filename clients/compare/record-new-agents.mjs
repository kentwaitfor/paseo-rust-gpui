// Writes down what the original app chooses for new agents in random stories, for the tests of
// paseo-composer. That code is in no package, so this needs a clone of
// https://github.com/getpaseo/paseo at the tag v0.22.4.
//
//   node record-new-agents.mjs <clone> [--stories 80] [--seed 1] > ../paseo-composer/tests/original-new-agents.jsonl

import { createRequire, registerHooks } from "node:module";
import { existsSync } from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { parseArgs } from "node:util";

import { randomFrom } from "./played.mjs";

const { positionals, values } = parseArgs({
  allowPositionals: true,
  options: { stories: { type: "string", default: "80" }, seed: { type: "string", default: "1" } },
});
const app = path.join(path.resolve(positionals[0]), "packages/app/src");
const parityURL = new URL("../../parity/package.json", import.meta.url).href;
const parity = createRequire(parityURL);
const protocol = createRequire(parity.resolve("@getpaseo/protocol/daemon-endpoints"));
const zod = pathToFileURL(protocol.resolve("zod")).href;
const TEXTS = {
  "providerSelection.selectModel": "Select model",
  "providerSelection.readiness.initialPromptRequired": "Initial prompt is required",
  "providerSelection.readiness.noProviders": "No available providers on the selected host",
  "providerSelection.readiness.modelDefaultsLoading": "Model defaults are still loading",
  "providerSelection.readiness.noModelAvailable": "No model is available for the selected provider",
  "providerSelection.readiness.workspaceDirectoryNotFound": "Workspace directory not found",
  "providerSelection.readiness.hostDisconnected": "Host is not connected",
};
const i18n = `data:text/javascript,const texts = ${encodeURIComponent(JSON.stringify(TEXTS))}; export const i18n = { t: (key) => texts[key] };`;
registerHooks({
  resolve(name, context, next) {
    if (name.startsWith("@getpaseo/protocol/")) return next(name, { ...context, parentURL: parityURL });
    if (name === "zod") return { url: zod, shortCircuit: true };
    if (name === "@/i18n/i18next") return { url: i18n, shortCircuit: true };
    // Only what it hands on from here is needed.
    if (name === "@/hooks/use-form-preferences") name = "@/create-agent-preferences/preferences";
    const from = name.startsWith("@/") ? path.join(app, name.slice(2)) : name.startsWith(".") && path.resolve(path.dirname(new URL(context.parentURL).pathname), name);
    const file = from && ["", ".ts", ".tsx", "/index.ts"].map((end) => from + end).find((file) => path.extname(file) && existsSync(file));
    return file ? { url: pathToFileURL(file).href, shortCircuit: true } : next(name, context);
  },
});
const load = (file) => import(pathToFileURL(path.join(app, file)).href);
const rules = await load("provider-selection/resolve-agent-form.ts");
const { openAgentForm } = await load("provider-selection/agent-form-store.ts");
const { filterSelectableModels } = await load("provider-selection/model-catalog.ts");
const selection = await load("provider-selection/provider-selection.ts");
const { buildProviderDefinitions } = await load("utils/provider-definitions.ts");
const { applyAgentProfilePreferences, mergeProviderPreferences } = await load("create-agent-preferences/preferences.ts");
const { materializeAgentProfile } = await load("agent-profiles/internal/materialize-profile.ts");
const { validateDraftSubmission } = await load("composer/draft/workspace-tab-core.ts");
const options = await load("agent-controls/draft-options-model.ts");

const random = randomFrom(Number(values.seed));
const pick = (list) => list[Math.floor(random() * list.length)];
const some = (list, chance = 0.6) => list.filter(() => random() < chance);
const maybe = (name, value, chance = 0.6) => (random() < chance ? { [name]: value } : {});

const PROVIDERS = ["one", "two", "three"];
const MODELS = ["small", "large", "old", "default"];
const LEVELS = ["low", "high", "ultracode"];
const MODES = ["ask", "plan", "auto"];

const model = (provider) => (id) => ({
  provider,
  id,
  label: id.toUpperCase(),
  ...maybe("aliases", [`${id}-1`], 0.4),
  ...maybe("isSelectable", false, 0.1),
  ...maybe("isDefault", true, 0.3),
  ...maybe("thinkingOptions", some(LEVELS).map((id) => ({ id, label: id, ...maybe("metadata", { replacesThinkingOptionId: "ultracode" }, 0.1) })), 0.8),
  ...maybe("defaultThinkingOptionId", pick(LEVELS), 0.5),
});
const entry = (provider) => ({
  provider,
  status: pick(["ready", "ready", "ready", "loading", "error", "unavailable"]),
  enabled: random() < 0.9,
  ...maybe("models", some(MODELS).map(model(provider)), 0.9),
  ...maybe("modes", some(MODES).map((id) => ({ id, label: id })), 0.9),
  ...maybe("defaultModeId", pick([...MODES, null]), 0.6),
});
const reference = () => pick([...MODELS, "large-1", "gone"]);
const optionValues = () => ({ ...maybe("fast", pick([true, false]), 0.4), ...maybe("tier", pick(["x", "y", "", 7]), 0.4), ...maybe("ultracode", true, 0.3), ...maybe("raw", { deep: 1 }, 0.2) });
const lastUsed = () => ({
  ...maybe("provider", pick(PROVIDERS), 0.8),
  ...maybe("providerPreferences", Object.fromEntries(some(PROVIDERS).map((provider) => [provider, {
    ...maybe("model", reference()),
    ...maybe("mode", pick([...MODES, "gone"])),
    ...maybe("thinkingByModel", Object.fromEntries(some([...MODELS, "large-1"]).map((id) => [id, pick([...LEVELS, "gone"])]))),
    ...maybe("options", optionValues()),
  }])), 0.9),
});
const start = () => ({
  provider: pick(PROVIDERS),
  modeId: pick([...MODES, "gone", null]),
  model: pick([reference(), null]),
  thinkingOptionId: pick([...LEVELS, "gone", null]),
  ...maybe("systemPrompt", " be short ", 0.3),
});
const profile = () => ({
  id: "p",
  name: "P",
  provider: pick(PROVIDERS),
  ...maybe("model", pick([reference(), " "])),
  ...maybe("modeId", pick([...MODES, "gone", ""])),
  ...maybe("thinkingOptionId", pick([...LEVELS, "gone"])),
  ...maybe("options", { ...optionValues(), ...maybe("fast", null, 0.2) }),
  ...maybe("systemPrompt", " be quick ", 0.4),
});
const answer = () => ({
  controls: [
    ...some(["fast", "ultracode"], 0.6).map((key) => ({ type: "toggle", key, label: key })),
    ...some(["tier"], 0.6).map((key) => ({ type: "select", key, label: key, choices: [{ value: "x", label: "X" }] })),
  ],
  options: optionValues(),
});

/** What the hooks of the original do with the parts that are above. */
class Draft {
  constructor(initial, seed, preferences) {
    this.initial = initial;
    this.preferences = preferences;
    this.isConnected = true;
    this.form = openAgentForm(() => ({
      selectableProviders: this.definitions(rules.SELECTABLE_PROVIDER_STATUSES),
      models: new Map((this.entries ?? []).map((entry) => [entry.provider, filterSelectableModels(entry.models ?? [])])),
      providerPreferences: (provider) => this.preferences.providerPreferences?.[provider],
    }));
    this.options = options.openDraftOptions({ provider: null, seed, currentProvider: () => this.state.provider });
  }
  get state() {
    return this.form.getState().form;
  }
  definitions(statuses) {
    return rules.buildProviderDefinitionMapForStatuses({ snapshotEntries: this.entries, providerDefinitions: buildProviderDefinitions(this.entries), statuses });
  }
  update(provider, updates) {
    this.preferences = mergeProviderPreferences({ preferences: this.preferences, provider, updates });
  }
  settle() {
    this.form.dispatch({
      type: "INPUTS_CHANGED",
      serverId: "s",
      isVisible: true,
      isCreateFlow: true,
      isPreferencesLoading: false,
      hasSnapshot: this.entries !== undefined,
      initialValues: this.initial,
      preferences: this.preferences,
      providerModelsByProvider: new Map((this.entries ?? []).map((entry) => [entry.provider, entry.status === "ready" ? filterSelectableModels(entry.models ?? []) : null])),
      allowedProviderMap: this.definitions(rules.RESOLVABLE_PROVIDER_STATUSES),
    });
    this.options.observeProvider(this.state.provider);
    this.options.setRemembered(this.preferences.providerPreferences?.[this.state.provider ?? ""]?.options ?? {});
  }
  get entry() {
    return this.entries?.find((entry) => entry.provider === this.state.provider);
  }
  get models() {
    return filterSelectableModels(this.entry?.models ?? null) ?? [];
  }
  get isLoading() {
    const status = this.entry?.status;
    const isPending = this.form.getState().resolution.status === "pending";
    return this.isConnected && status !== "error" && status !== "unavailable" && (isPending || this.entries === undefined || status === "loading");
  }
  get effective() {
    const { provider, modeId, model, thinkingOptionId } = this.state;
    const chosen = { provider, modeId, modelId: model, thinkingOptionId, modeOptions: this.entry?.modes ?? [], availableModels: this.models };
    const modelId = selection.resolveEffectiveComposerModelId(chosen);
    return { modelId, modeId: selection.resolveEffectiveComposerModeId(chosen, this.isLoading), thinkingOptionId: selection.resolveEffectiveComposerThinkingOptionId(chosen, modelId) };
  }
  get question() {
    return options.draftControlsRequest(this.options.getState(), { provider: this.state.provider, cwd: "/repo", ...this.effective });
  }
  // The original takes the same options in another order for others, and asks again. The daemon says
  // the same to both.
  get key() {
    return JSON.stringify(this.question, (_, value) => (value?.constructor === Object ? Object.fromEntries(Object.entries(value).sort()) : value));
  }
  act(step) {
    const { provider, model } = this.state;
    if ("providers" in step) this.entries = step.providers;
    if ("connected" in step) this.isConnected = step.connected;
    if (step.pick && this.form.setProviderAndModel(step.pick.provider, step.pick.model)) {
      const listed = filterSelectableModels(this.entry.models ?? []);
      this.update(step.pick.provider, { model: step.pick.model.trim() || rules.resolveDefaultModelId(listed) || undefined });
    }
    if (step.profile) this.apply(materializeAgentProfile(step.profile));
    if (step.mode && provider) {
      this.form.dispatch({ type: "SET_MODE_FROM_USER", modeId: step.mode });
      this.update(provider, { mode: step.mode });
    }
    if (step.thinking && provider) {
      const kept = this.effective.thinkingOptionId === "ultracode" ? this.options.retainResolvedOption("ultracode", this.key) : undefined;
      this.form.dispatch({ type: "SET_THINKING_OPTION_FROM_USER", thinkingOptionId: step.thinking });
      if (model) this.update(provider, { thinkingByModel: { [model]: step.thinking }, options: kept });
    }
    if (step.option && provider) {
      const [key, value] = step.option;
      this.options.setOption(key, value);
      this.update(provider, { options: { [key]: value } });
    }
    if (step.answer) this.options.applyResolved({ provider, requestKey: this.key, ...step.answer });
    if (step.remember && provider) {
      const id = rules.resolveEffectiveModel(this.models, model)?.id ?? model;
      const { modeId, thinkingOptionId } = this.state;
      this.update(provider, { model: id || undefined, mode: modeId || undefined, ...(id && thinkingOptionId ? { thinkingByModel: { [id]: thinkingOptionId } } : {}) });
    }
  }
  // The list only has profiles whose provider works.
  apply(profile) {
    const providerDef = this.definitions(rules.SELECTABLE_PROVIDER_STATUSES).get(profile.provider);
    if (!providerDef) return;
    const previous = this.state.provider;
    const modes = (id) => this.entries.find((entry) => entry.provider === id)?.modes ?? [];
    this.form.dispatch({
      type: "APPLY_PROFILE_FROM_USER",
      ...profile,
      providerDef,
      providerModels: filterSelectableModels(this.entries.find((entry) => entry.provider === profile.provider).models ?? []),
      providerPrefs: this.preferences.providerPreferences?.[profile.provider],
    });
    const { model, modeId, thinkingOptionId } = this.state;
    this.preferences = applyAgentProfilePreferences({
      preferences: this.preferences,
      previousProvider: previous,
      previousProviderModeIds: previous ? modes(previous).map((mode) => mode.id) : [],
      provider: profile.provider,
      modelId: model,
      modeId,
      thinkingOptionId,
      options: profile.options,
    });
    this.options.applyProfile(profile);
  }
  get commands() {
    const { provider, modeId, model, thinkingOptionId } = this.state;
    const chosen = { provider, modeId, modelId: model, thinkingOptionId, modeOptions: this.entry?.modes ?? [], availableModels: this.models };
    const { modelId, thinkingOptionId: level } = this.effective;
    return selection.buildDraftCommandTarget({ selection: chosen, cwd: "/repo", effectiveModelId: modelId, effectiveThinkingOptionId: level, providerOptions: options.ownDraftOptions(this.options.getState()) }).config ?? null;
  }
  get now() {
    const { provider, systemPrompt } = this.state;
    const own = options.ownDraftOptions(this.options.getState());
    const shown = options.viewDraftOptions(this.options.getState(), { provider, requestKey: this.key });
    const problem = validateDraftSubmission({
      text: "go",
      allowsEmptyAutoSubmit: false,
      composerState: {
        providerDefinitions: buildProviderDefinitions(this.entries),
        selectedProvider: provider,
        isModelLoading: this.isLoading,
        effectiveModelId: this.effective.modelId,
        availableModels: this.models,
      },
      autoSubmitConfig: null,
      workspaceDirectory: "/repo",
      isConnected: this.isConnected,
    });
    const { modelId, modeId, thinkingOptionId } = this.effective;
    return {
      agent: { provider: provider ?? "", model: modelId, mode: modeId, thinking: thinkingOptionId, systemPrompt, options: own ?? {} },
      shown: shown?.options ?? {},
      commands: this.commands,
      problem,
      last: this.preferences,
    };
  }
}

function step(draft) {
  const kind = pick(["providers", "providers", "connected", "pick", "pick", "mode", "thinking", "thinking", "option", "option", "answer", "answer", "answer", "remember", "profile", "profile"]);
  switch (kind) {
    case "providers":
      return { providers: some(PROVIDERS, 0.9).map(entry) };
    case "connected":
      return { connected: !draft.isConnected };
    case "pick":
      return { pick: { provider: pick(PROVIDERS), model: pick([...MODELS, "large-1", ""]) } };
    case "mode":
      return { mode: pick(MODES) };
    case "thinking":
      return { thinking: pick(LEVELS) };
    case "profile":
      return { profile: profile() };
    case "option":
      return { option: pick([["fast", true], ["fast", false], ["fast", null], ["tier", "y"], ["raw", null], ["ultracode", false]]) };
    case "answer":
      return draft.isConnected && draft.question ? { answer: answer() } : { connected: true };
    default:
      return { remember: true };
  }
}

for (let story = 0; story < Number(values.stories); story++) {
  const initial = random() < 0.4 ? start() : undefined;
  const seed = initial ? optionValues() : {};
  const last = lastUsed();
  const draft = new Draft(initial, seed, last);
  draft.settle();
  const steps = [];
  for (let at = 0; at < 12; at++) {
    const next = step(draft);
    draft.act(next);
    draft.settle();
    steps.push({ ...next, now: draft.now });
  }
  console.log(JSON.stringify({ start: initial, seed, last, steps }));
}
