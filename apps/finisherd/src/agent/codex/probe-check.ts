// The Codex capability predicate (plan 7E Decision 8, Task 8, reworked by Task 9R for the owner
// decision of 2026-11-14; Review Focus 1 and 6), apart from the probe's process code: what an
// instance's `initialize`, `config/read {includeLayers: true}`, `configRequirements/read`,
// `skills/list`, `hooks/list` and `thread/start` answer must hold, and the gate that holds its
// events until they did. The probe (`probe.ts`) runs it step by step on a throwaway home; **every
// real instance re-runs all of it** (`checkInstance`) on the user's own home before its first
// event reaches the runtime (`instanceGate`, on `cli/gate.ts`).
//
// The user's configuration applies (spec §8.6.1): their `config.toml`, `/etc/codex`, a trusted
// project's `.codex/`, their skills, hooks, plugins, apps, MCP servers and `~/.codex/AGENTS.md`
// pass. What is checked is what Finisher's design needs: its own flags, the `off` features, and
// **nothing the agent could have written** (the session workspace and `workspace/shared/`, the
// agent-writable roots: what loads from there would run in the app server's sandbox with its
// grant on the home, past Finisher's checks; spec §8.6.2).
//
// Drift fails closed: a key the predicate reads that is absent is a failure naming it, never a
// pass. What each check reads (0.167.0, Task 0 and Task 7 on the real binary, unsigned):
//
// - **Version**: `initialize.userAgent` is `<originator>/<codex version> (…)`; another version than
//   the pin is `PROVIDER_VERSION {version, pinned}`. `codexHome` is the instance's Codex home (the
//   user's own for a session, resolved once, as written or resolved; the probe's throwaway).
// - **Decision 4's keys**: the *effective* `config` value of each (`expectedConfig`; `web_search`
//   per role; `shell_environment_policy.set` equal to the argv's table) **and** every scalar's
//   origin `sessionFlags`. Other keys may come from the user's files (`forced_login_method` too).
// - **Decision 6's features**: for each `--disable F` of the plan (the `off` rows of
//   `FEATURE_POLICY`, and the `role`/`reviewer` rows the role and mode turn off, Task 9S), the
//   effective `config.features.F` is `false` (`sleep_tool` is `{enabled: false}`-shaped in its
//   origin: `features.sleep_tool.enabled`) **and** its origin is `sessionFlags`. A `default` row
//   is the user's; so is a `role` row the role keeps on, except one the plan forces on
//   (`enabledFeatures`: `code_mode_host` and `code_mode_interrupt` for a command role, #831, and
//   `write_stdin_approval` for a manual one, Gitea #480), whose
//   effective value must be on **and** come from `sessionFlags`. A `reviewer` row in auto mode must be on
//   (AM-10: the guardian the thread's `auto_review` relies on; the user's `config.toml` turning
//   it off would leave the reviewer's fallback unverified on the pin). **`experimentalFeature/list` is not read**: on
//   0.167.0 it still reports `unified_exec` (and six removed rows) `enabled` under `--disable`
//   while `config/read` reports `false` (Task 7), so neither list alone proves a feature off.
//   Whether the model is still offered `unified_exec` is TODO(7E Task 0 Step 3).
// - **Layers**: every layer type the pin knows is accepted, except a `project` layer whose
//   `.codex` folder lies in an agent-writable root (`agentLayer`); a disabled layer contributes
//   nothing (Task 0: an untrusted project `.codex/` is not even listed); a type this pin does not
//   know is refused.
// - **Managed requirements** (`configRequirements/read`, read as sent): `null`, or only keys that
//   restrict and still admit Finisher's settings (`requirementProblem`); anything that turns an
//   approval off, opens the sandbox, turns web search on against the role, turns an `off` feature
//   on, injects instructions, or is not known is `PROVIDER_VERSION {missing: "managedConfig", item}`.
// - **Skills and hooks** (`checkAgentRoots`): an entry whose path lies in an agent-writable root is
//   `PROVIDER_VERSION {missing: "isolation", item: "agentLayer"}`; the user's own pass. 0.167.0
//   loads skills from the workspace's `.agents/skills` even in an untrusted project, with no key
//   to stop it (Task 0), and a workspace `.codex/hooks.json` may load under a trusted parent
//   without showing as a layer (review B1).
// - **Thread**: `thread/start`'s `approvalPolicy`, `approvalsReviewer`, `sandbox` and `cwd` are the
//   plan's (AM-8 per mode; a reviewer that is not the requested one is AM-11's refusal, with the
//   fix naming `agents.codex.guardian`), and `modelProvider` is `openai` (Decision 11 as amended:
//   the user's `model_provider` applies, and Codex reports tokens only).
import type { ErrorDetails, FinError } from "@finisher/contracts";
import { posix, win32 } from "node:path";
import { Effect } from "effect";
import { finError } from "../../errors.ts";
import { type EventGate, eventGate } from "../cli/gate.ts";
import { within } from "../cli-paths.ts";
import { type CodexLaunch, codexPinFacts, EXCLUDE_SLASH_TMP, EXCLUDE_TMPDIR, FEATURE_POLICY, featureOffFor, featurePolicy, PROBE_WINDOWS_SANDBOX, REVIEWER } from "./launch.ts";
import { UnknownMember } from "./generated/protocol.ts";
import type { CodexRpc, ResultOf } from "./rpc.ts";
import { compareCodexVersions, SEMVER } from "./version.ts";

/** What one instance answered: the checked facts. `config` and `requirements` are as sent. */
export interface InstanceFacts {
  readonly initialize: ResultOf<"initialize">;
  /** `config/read {includeLayers: true}` as Codex sent it (`requestRaw`: the generated `Config` drops `features`…). */
  readonly config: unknown;
  /** `configRequirements/read` as sent (an unknown requirement must be seen to be refused). */
  readonly requirements: unknown;
  /** `skills/list {cwds: [workspace], forceReload: true}`. */
  readonly skills: ResultOf<"skills/list">;
  readonly hooks: ResultOf<"hooks/list">;
  readonly thread: ResultOf<"thread/start">;
  /**
   * The instance's Codex home: a session's is the user's own (`finisherd`'s `CODEX_HOME`, else
   * `$HOME/.codex`), resolved once (`cli-home.ts` `resolveCliHome`), and may be given as its
   * spellings (`codexHomeSpellings`: as written and resolved); the probe's is the throwaway
   * `$HOME/.codex` of its host directory. `initialize.codexHome` must be one of them, so the grant
   * covers the home the binary uses. Compared as plain strings (Task 20 checks macOS's
   * `/private/var/…` form).
   */
  readonly codexHome: string | readonly string[];
}

/** The spellings `initialize.codexHome` may take for a resolved home: as written, and resolved. */
export function codexHomeSpellings(home: { readonly dir: string; readonly real: readonly string[] }): readonly string[] {
  return [...new Set([home.dir, ...home.real.slice(0, 1)])];
}

/** `PROVIDER_VERSION {harness: codex, missing, …}`. */
export function versionError(missing: string, message: string, extra: ErrorDetails["PROVIDER_VERSION"] = {}): FinError {
  return finError("PROVIDER_VERSION", message, { harness: "codex", missing, ...extra }, "reinstall Finisher, or remove the configuration that reaches Codex");
}

const isolation = (item: string, why: string): FinError => versionError("isolation", `the Codex instance is not isolated: ${why}`, { item: item.slice(0, 200) });
const managed = (item: string, why: string): FinError => versionError("managedConfig", `a managed Codex requirement conflicts with Finisher's settings: ${why}`, { item });

const plain = (u: unknown): u is Record<string, unknown> => typeof u === "object" && u !== null && !Array.isArray(u);
const label = (v: unknown): string => (typeof v === "string" ? v : (JSON.stringify(v) ?? String(v))).slice(0, 80);

/** Structural equality of JSON values (object key order ignored). */
export function jsonEqual(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (Array.isArray(a) || Array.isArray(b)) return Array.isArray(a) && Array.isArray(b) && a.length === b.length && a.every((x, i) => jsonEqual(x, b[i]));
  if (!plain(a) || !plain(b)) return false;
  const ka = Object.keys(a);
  return ka.length === Object.keys(b).length && ka.every((k) => Object.hasOwn(b, k) && jsonEqual(a[k], b[k]));
}

// ---- initialize ----

/** `<originator>/<version> (…)`: the Codex version `userAgent` names (a semver, `version.ts`). */
const USER_AGENT = new RegExp(String.raw`^[^/\s]+\/(${SEMVER})\s`);

/** The version and `CODEX_HOME` an `initialize` answer names (`codexHome`: the home's spellings). */
export function checkInitialize(r: ResultOf<"initialize">, pinned: string, codexHome: string | readonly string[]): FinError | null {
  const m = USER_AGENT.exec(r.userAgent);
  if (m === null) return versionError("userAgent", "Codex's initialize names no version", { userAgent: label(r.userAgent) });
  // `pinned` is the version detection read (the pin's unless newer, #874); semver's equality, build ignored.
  if (compareCodexVersions(m[1]!, pinned) !== 0) return finError("PROVIDER_VERSION", `Codex ${m[1]} is not the detected ${pinned}`, { harness: "codex", version: m[1] ?? "", pinned }, "try again: Finisher detects the new version first");
  const homes: readonly string[] = typeof codexHome === "string" ? [codexHome] : codexHome;
  if (!homes.includes(r.codexHome)) return isolation("codexHome", "it runs on another CODEX_HOME than its own");
  return null;
}

// ---- config/read ----

/** Decision 4's `-c` keys (as amended) and the effective value each must have (`web_search` is the role's). */
export function expectedConfig(plan: Pick<CodexLaunch, "tools">): ReadonlyArray<readonly [string, unknown]> {
  return [
    ["check_for_update_on_startup", false],
    ["project_doc_max_bytes", 0],
    ["web_search", plan.tools.webSearch ? "live" : "disabled"],
    ["shell_environment_policy.inherit", "none"],
    ["agents.enabled", false],
  ];
}

const at = (o: unknown, path: string): unknown => path.split(".").reduce<unknown>((n, k) => (plain(n) ? n[k] : undefined), o);
const hasPath = (o: unknown, path: string): boolean => {
  const parts = path.split(".");
  const parent = parts.slice(0, -1).reduce<unknown>((n, k) => (plain(n) ? n[k] : undefined), o);
  return plain(parent) && Object.hasOwn(parent, parts.at(-1)!);
};

const SET_PREFIX = "shell_environment_policy.set=";
const TABLE_ROW = /\s*(?:([A-Za-z0-9_-]+)|("(?:[^"\\]|\\.)*"))=("(?:[^"\\]|\\.)*")\s*(,|$)/y;

/** The argv's `shell_environment_policy.set={…}` table (as `launch.ts` writes it), or `undefined`. */
export function planShellSet(plan: Pick<CodexLaunch, "argv">): Record<string, string> | undefined {
  const raw = plan.argv.find((a, i) => plan.argv[i - 1] === "-c" && a.startsWith(SET_PREFIX))?.slice(SET_PREFIX.length);
  if (raw === undefined || !raw.startsWith("{") || !raw.endsWith("}")) return undefined;
  const body = raw.slice(1, -1);
  const out: Record<string, string> = {};
  TABLE_ROW.lastIndex = 0;
  while (TABLE_ROW.lastIndex < body.length) {
    const m = TABLE_ROW.exec(body);
    if (m === null) return undefined;
    out[m[1] ?? (JSON.parse(m[2]!) as string)] = JSON.parse(m[3]!) as string;
    if (m[4] === "") break;
  }
  return out;
}

const sessionFlags = (o: unknown): boolean => plain(o) && plain(o.name) && o.name.type === "sessionFlags";

/** A feature's effective value is off: `false`, or a table with `enabled: false`. */
const featureOff = (v: unknown): boolean => v === false || (plain(v) && v.enabled === false);
/** A feature's effective value is on: `true`, or a table with `enabled: true`. */
const featureOn = (v: unknown): boolean => v === true || (plain(v) && v.enabled === true);

/** The config layer types 0.167.0 knows (`ConfigLayerSource`); another is refused (drift). */
const LAYER_TYPES: ReadonlySet<string> = new Set(["packagedDefaults", "mdm", "system", "enterpriseManaged", "user", "project", "sessionFlags", "legacyManagedConfigTomlFromFile", "legacyManagedConfigTomlFromMdm"]);

/** `config/read {includeLayers: true}` (as sent) against the plan. */
export function checkConfig(raw: unknown, plan: Pick<CodexLaunch, "argv" | "tools" | "disabledFeatures" | "enabledFeatures" | "startParams" | "mode">, places: AgentPlaces = unplaced(plan)): FinError | null {
  if (!plain(raw) || !plain(raw.config)) return versionError("config", "Codex's config/read has no config");
  const { config } = raw;
  const origins = raw.origins;
  if (!plain(origins)) return versionError("configOrigins", "Codex's config/read has no origins");
  if (!Array.isArray(raw.layers)) return versionError("configLayers", "Codex's config/read has no layers");
  // Decision 4: each key's effective value, and a scalar's origin (an empty table or list has none).
  for (const [key, want] of expectedConfig(plan)) {
    if (!hasPath(config, key)) return versionError(`config.${key}`, `Codex's config/read has no ${key}`);
    const got = at(config, key);
    if (!jsonEqual(got, want)) return isolation(`config:${key}`, `${key} is ${label(got)}, not ${label(want)}`);
    if (typeof want !== "object" && !sessionFlags(origins[key])) return isolation(`config:${key}`, `${key} does not come from Finisher's flags`);
  }
  const set = planShellSet(plan);
  const gotSet = at(config, "shell_environment_policy.set");
  if (set === undefined) return versionError("shellEnvironment", "the launch plan has no shell_environment_policy.set");
  if (!jsonEqual(gotSet, set)) return isolation("config:shell_environment_policy.set", "the shell environment is not the session's");
  // Decision 6: every `--disable F` off, from Finisher's flags. A `default` row is the user's.
  const features = config.features;
  if (!plain(features)) return versionError("config.features", "Codex's config/read has no features");
  for (const f of plan.disabledFeatures) {
    if (!Object.hasOwn(features, f) || !featureOff(features[f])) return isolation(`feature:${f}`, `feature ${f} is not off`);
    if (!sessionFlags(origins[`features.${f}`]) && !sessionFlags(origins[`features.${f}.enabled`])) return isolation(`feature:${f}`, `feature ${f} is not off by Finisher's flags`);
  }
  // Every `-c features.F=true` on, from Finisher's flags (the code-mode host, #831; manual mode's stdin ask, #480).
  for (const f of plan.enabledFeatures) {
    if (!Object.hasOwn(features, f) || !featureOn(features[f])) return isolation(`feature:${f}`, `feature ${f} is not on`);
    if (!sessionFlags(origins[`features.${f}`]) && !sessionFlags(origins[`features.${f}.enabled`])) return isolation(`feature:${f}`, `feature ${f} is not on by Finisher's flags`);
  }
  // AM-10: in auto mode the guardian's rows stay on, whoever would turn them off.
  if (plan.mode === "auto") {
    for (const [f, policy] of Object.entries(FEATURE_POLICY)) {
      if (policy === "reviewer" && Object.hasOwn(features, f) && featureOffFor(policy, { commands: plan.tools.commands, mode: plan.mode }) === false && featureOff(features[f])) {
        return finError("PROVIDER_VERSION", `the Codex instance is not isolated: feature ${f} is off, which the guardian needs`, { harness: "codex", missing: "isolation", item: `feature:${f}` }, "remove the configuration that turns the guardian off, or set agents.codex.guardian to false to run Codex in manual mode");
      }
    }
  }
  // The user's, the system's and a trusted project's layers apply; nothing the agent wrote does.
  for (const layer of raw.layers as unknown[]) {
    if (!plain(layer) || !plain(layer.name)) return versionError("configLayers", "a Codex config layer has no name");
    const type = layer.name.type;
    if (typeof layer.disabledReason === "string" && layer.disabledReason !== "") continue;
    if (typeof type !== "string" || !LAYER_TYPES.has(type)) return isolation(`configLayer:${label(type)}`, `a ${label(type)} config layer applies`);
    if (type !== "project") continue;
    const folder = layer.name.dotCodexFolder;
    if (typeof folder !== "string") return versionError("configLayers", "a Codex project layer names no folder");
    if (inAgentRoot(folder, places)) return agentLayer("configLayer", folder, "a project configuration in the agent's own folders applies");
  }
  return null;
}

// ---- configRequirements/read ----

/** Requirement keys that only restrict: accepted while they still admit Finisher's setting. */
type Planned = Pick<CodexLaunch, "startParams" | "tools" | "mode">;
type Rule = (v: unknown, plan: Planned) => boolean;
const admits = (want: (plan: Planned) => unknown): Rule => (v, plan) => Array.isArray(v) && v.some((x) => jsonEqual(x, want(plan)));
const strings = (v: unknown): boolean => v === null || v === undefined || (Array.isArray(v) && v.every((x) => typeof x === "string"));
/** A switch on of `f` is the session's own when the row is on for this role and mode. */
const keptOn = (f: string, plan: Planned): boolean => {
  const policy = featurePolicy(f);
  return policy !== undefined && policy !== "off" && !featureOffFor(policy, { commands: plan.tools.commands, mode: plan.mode });
};
const offOnly: Rule = (v) => v === false;
/** `CliAuthCredentialsStoreMode` of the 0.167.0 schema. */
const CREDENTIAL_STORES: ReadonlySet<string> = new Set(["file", "keyring", "auto", "ephemeral"]);
const REQUIREMENT_RULES: Readonly<Record<string, Rule>> = {
  allowedApprovalPolicies: admits((p) => p.startParams.approvalPolicy),
  allowedSandboxModes: admits((p) => p.startParams.sandbox),
  allowedWebSearchModes: admits((p) => (p.tools.webSearch ? "live" : "disabled")),
  // Sign-in methods and Windows sandbox implementations: a restriction, nothing reaches a session.
  allowedLoginMethods: (v) => Array.isArray(v),
  allowedWindowsSandboxImplementations: (v) => Array.isArray(v),
  // Only switching a feature off; a required `true` is allowed only for one Finisher keeps on.
  // Switching a feature off, or on one the session keeps on anyway (a `default` row, a `role` or
  // `reviewer` row its role and mode keep on); never one Finisher turns off.
  featureRequirements: (v, plan) => plain(v) && Object.entries(v).every(([f, on]) => on === false || (on === true && keptOn(f, plan))),
  // The guardian's managed rules (§3.1): admitted when they agree with the session's reviewer;
  // `requiredOnModels` would force `auto_review` onto a manual session.
  autoReview: (v, plan) => plain(v) && Object.keys(v).every((k) => k === "requiredOnModels" || k === "ignoreRules") && strings(v.requiredOnModels) && strings(v.ignoreRules) && (plan.mode === "auto" || !Array.isArray(v.requiredOnModels) || v.requiredOnModels.length === 0),
  // The sign-in store is the user's (or their admin's) choice: Finisher names none. A store this
  // pin does not know is drift (review 9R #3).
  cliAuthCredentialsStore: (v) => typeof v === "string" && CREDENTIAL_STORES.has(v),
  checkForUpdateOnStartup: offOnly,
  allowLoginShell: offOnly,
  allowRemoteControl: offOnly,
  allowAppshots: offOnly,
  allowBrowserAndComputerUse: offOnly,
  // Keeps the user's own hooks out, leaving managed ones: hooks are the user's configuration now.
  allowManagedHooksOnly: () => true,
};

/**
 * `configRequirements/read` (as sent): `null` when no requirement conflicts, else
 * `PROVIDER_VERSION {missing: "managedConfig", item}`. Every key not in `REQUIREMENT_RULES`
 * (`additionalDeveloperInstructions`, `models`, `modelProvider(s)`, `chatgptBaseUrl`,
 * `defaultPermissions`, `computerUse`, `browserUse`, `otel`, `logDir`, `sqliteHome`, … and any a
 * re-pin adds) is refused when set: it adds or redirects something.
 */
export function checkRequirements(raw: unknown, plan: Planned): FinError | null {
  if (!plain(raw)) return versionError("configRequirements", "Codex's configRequirements/read is not an object");
  const req = raw.requirements;
  if (req === null || req === undefined) return null;
  if (!plain(req)) return managed("requirements", "the requirements are not a table");
  for (const [key, v] of Object.entries(req)) {
    if (v === null) continue;
    const rule = Object.hasOwn(REQUIREMENT_RULES, key) ? REQUIREMENT_RULES[key] : undefined;
    if (rule === undefined) return managed(key, `${key} is set`);
    if (!rule(v, plan)) return managed(key, `${key} is ${label(v)}`);
  }
  return null;
}

// ---- the agent's own folders ----

/**
 * The agent-writable roots of a plan as written (spec §8.6.2): the session workspace
 * (`startParams.cwd`) and `workspace/shared/` beside it. `codex/agent-places.ts` adds where each
 * resolves (the sandbox starts the CLI in the real path, macOS `/private/var/…`), off the event
 * loop (#530). The probe's host workspace has no `shared/`; naming it is harmless.
 */
export function agentRoots(plan: Pick<CodexLaunch, "startParams">): readonly string[] {
  const cwd = plan.startParams.cwd;
  if (typeof cwd !== "string" || cwd === "") return [];
  const path = posix.isAbsolute(cwd) ? posix : win32;
  return [cwd, path.join(path.dirname(cwd), "shared")];
}

/**
 * The agent-writable roots, as written and resolved, and the real path of each path a check
 * places (null: missing), all resolved off the event loop (`codex/agent-places.ts`, #530). A path
 * it does not hold was not resolved: the checks count it inside (fail closed).
 */
export interface AgentPlaces {
  readonly roots: readonly string[];
  readonly real: ReadonlyMap<string, string | null>;
}

/** The roots as written and nothing resolved: every path outside them as written counts inside (`inAgentRoot`). */
export const unplaced = (plan: Pick<CodexLaunch, "startParams">): AgentPlaces => ({ roots: agentRoots(plan), real: new Map() });

/** Resolves the roots and `paths` off the event loop (`codex/agent-places.ts`): the places, or the refusal when they did not resolve in time. */
export type Placer = (paths: readonly string[]) => Promise<AgentPlaces | FinError>;

/** The absolute paths a check of `config/read`'s project layers places (`checkConfig`), leniently: the check refuses what is malformed. */
export function configPaths(raw: unknown): string[] {
  const layers = plain(raw) && Array.isArray(raw.layers) ? (raw.layers as unknown[]) : [];
  return layers.flatMap((l) => (plain(l) && plain(l.name) && l.name.type === "project" && typeof l.name.dotCodexFolder === "string" ? [l.name.dotCodexFolder] : []));
}

/** The paths `checkAgentRoots` places: every skill's and every described hook's. */
export function listPaths(skills: Pick<ResultOf<"skills/list">, "data">, hooks: Pick<ResultOf<"hooks/list">, "data">): string[] {
  return [...skills.data.flatMap((e) => e.skills.map((s) => s.path)), ...hooks.data.flatMap((e) => e.hooks.flatMap((h) => (h instanceof UnknownMember ? [] : [h.sourcePath])))];
}

/** Every path `checkInstance` places. */
export const instancePaths = (facts: Pick<InstanceFacts, "config" | "skills" | "hooks">): string[] => [...configPaths(facts.config), ...listPaths(facts.skills, facts.hooks)];

/** Whether a `Placer`'s answer is places (else its refusal). */
export const isPlaces = (x: AgentPlaces | FinError): x is AgentPlaces => "real" in x && x.real instanceof Map;

/**
 * `p` lies in one of the roots, as written or where it resolves (review 9R #1: a link outside the
 * roots that leads into one is the agent's). A path that is not absolute cannot be placed, and one
 * that was not resolved, or not for being missing (nothing there loads), fails closed: both count
 * as inside. Nothing here touches the file system (`AgentPlaces`).
 */
function inAgentRoot(p: string, places: AgentPlaces): boolean {
  if (!posix.isAbsolute(p) && !win32.isAbsolute(p)) return true;
  if (places.roots.some((r) => within(p, r))) return true;
  const real = places.real.get(p);
  if (real === undefined) return true;
  return real !== null && places.roots.some((r) => within(real, r));
}

const agentLayer = (kind: "skill" | "hook" | "configLayer", path: string, why: string, name?: string): FinError =>
  versionError("isolation", `the Codex instance is not isolated: ${why} (${label(path)})`, { item: "agentLayer", kind, path: path.slice(0, 200), ...(name === undefined ? {} : { name: name.slice(0, 80) }) });

/**
 * `skills/list` and `hooks/list` against the agent-writable roots: an entry whose path lies in
 * one is `PROVIDER_VERSION {missing: "isolation", item: "agentLayer", kind, path}`; the user's own
 * skills and hooks (`~/.codex`, `~/.agents/skills`, `/etc/codex`, plugins) pass.
 */
export function checkAgentRoots(skills: Pick<ResultOf<"skills/list">, "data">, hooks: Pick<ResultOf<"hooks/list">, "data">, roots: AgentPlaces): FinError | null {
  for (const s of skills.data.flatMap((e) => e.skills)) {
    if (inAgentRoot(s.path, roots)) return agentLayer("skill", s.path, `the skill ${label(s.name)} is in the agent's own folders`, s.name);
  }
  for (const h of hooks.data.flatMap((e) => e.hooks)) {
    // A hook of a kind this pin does not know names no path that can be checked: fail closed.
    if (h instanceof UnknownMember) return isolation(`hook:${h.name}`, `Codex lists a ${label(h.name)} hook this version does not describe`);
    if (inAgentRoot(h.sourcePath, roots)) return agentLayer("hook", h.sourcePath, `a ${label(h.eventName)} hook is in the agent's own folders`);
  }
  return null;
}

// ---- thread/start ----

/**
 * The sandbox policy `thread/start` answers for the plan's sandbox mode (Task 0: camelCase
 * `readOnly`): the network off, and for `workspaceWrite` no writable root but the workspace
 * itself (review B1: never `fin`'s socket folder), and `/tmp` or `$TMPDIR` excluded where the
 * launch asked for it (`tmpExclusions`, #294).
 */
const sandboxMatches = (got: unknown, mode: unknown, roots: readonly string[], argv: readonly string[]): boolean => {
  if (!plain(got)) return false;
  if (mode === "read-only") return got.type === "readOnly" && got.networkAccess !== true;
  if (mode === "workspace-write") {
    const listed = Array.isArray(got.writableRoots) ? got.writableRoots : [];
    const excluded = (!argv.includes(EXCLUDE_SLASH_TMP) || got.excludeSlashTmp === true) && (!argv.includes(EXCLUDE_TMPDIR) || got.excludeTmpdirEnvVar === true);
    return got.type === "workspaceWrite" && got.networkAccess !== true && excluded && listed.every((r) => typeof r === "string" && roots.includes(r));
  }
  if (mode === "danger-full-access") return got.type === "dangerFullAccess";
  return false;
};

/**
 * #861: Codex's Windows build answers a `workspace-write` thread with `readOnly` (the network off,
 * as asked) where its own Windows sandbox is not set up for the Codex home
 * (`windowsSandbox/readiness` `notConfigured`; the setup is Codex's own, `/setup-default-sandbox`).
 * Two refusals of their own, so the cause reads as what it is and not as a version mismatch
 * (judge ruling (a) on #832): a real thread is `missing: "windowsSandbox"` (the user's own Codex
 * is not set up); the probe's, which asks for the `unelevated` level itself
 * (`PROBE_WINDOWS_SANDBOX`), is `missing: "windowsSandboxSetup"` (the override did not take, e.g.
 * after a Codex version change), and never accepts `readOnly`. Windows by the plan's cwd, as
 * `inAgentRoot` tells paths apart; any other answer stays the generic `sandbox` mismatch.
 */
function windowsSandboxRefusal(got: unknown, s: CodexLaunch["startParams"], argv: readonly string[]): FinError | null {
  if (s.sandbox !== "workspace-write" || !plain(got) || got.type !== "readOnly" || got.networkAccess === true) return null;
  if (typeof s.cwd !== "string" || posix.isAbsolute(s.cwd) || !win32.isAbsolute(s.cwd)) return null;
  if (argv.includes(PROBE_WINDOWS_SANDBOX)) {
    return finError(
      "PROVIDER_VERSION",
      "Codex on Windows runs the probe's workspace-write sandbox as read-only although Finisher asked for windows.sandbox=\"unelevated\": this Codex version needs another setup",
      { harness: "codex", missing: "windowsSandboxSetup", item: "sandbox" },
      "reinstall Finisher, or use the Codex version it pins",
    );
  }
  return finError(
    "PROVIDER_VERSION",
    "Codex on Windows runs Finisher's workspace-write sandbox as read-only: its Windows sandbox is not set up for this Codex home",
    { harness: "codex", missing: "windowsSandbox", item: "sandbox" },
    "set up Codex's Windows sandbox (run codex and choose /setup-default-sandbox), or set agents.codex.guardian to false to run Codex in manual mode",
  );
}

/** `thread/start`'s answer against the plan's parameters. */
export function checkThread(r: ResultOf<"thread/start">, plan: Pick<CodexLaunch, "startParams" | "mode" | "codexSandbox"> & Partial<Pick<CodexLaunch, "argv">>): FinError | null {
  const s = plan.startParams;
  const fallback = checkSandboxPlan(plan);
  if (fallback !== null) return fallback;
  const wrong = (field: string, got: unknown) => versionError(field, `Codex's thread runs with ${field} ${label(got)}, not Finisher's`, { item: field });
  if (!jsonEqual(r.approvalPolicy, s.approvalPolicy)) return wrong("approvalPolicy", r.approvalPolicy);
  if (r.approvalsReviewer !== s.approvalsReviewer) {
    // AM-11 (Q3(a), owner, 2026-11-18): refused, never silently another mode.
    const fix =
      s.approvalsReviewer === "auto_review"
        ? "Codex's automatic review is not available for this sign-in or configuration; set agents.codex.guardian to false to run Codex in manual mode"
        : "remove the configuration that routes Codex's approvals to its automatic review";
    return finError("PROVIDER_VERSION", `Codex's thread reviews approvals with ${label(r.approvalsReviewer)}, not ${label(s.approvalsReviewer)}`, { harness: "codex", missing: "isolation", item: "approvalsReviewer" }, fix);
  }
  // The workspace itself may be listed among the writable roots (it is one anyway).
  const windowsRefusal = windowsSandboxRefusal(r.sandbox, s, plan.argv ?? []);
  if (windowsRefusal !== null) return windowsRefusal;
  if (!sandboxMatches(r.sandbox, s.sandbox, typeof s.cwd === "string" ? [s.cwd] : [], plan.argv ?? [])) return wrong("sandbox", r.sandbox);
  if (r.cwd !== s.cwd) return wrong("cwd", r.cwd);
  // TODO(owner O1): `instructionSources` is not checked: the user's `~/.codex/AGENTS.md` loads,
  // the project's stays out through `project_doc_max_bytes=0` (checked in `checkConfig`).
  if (r.modelProvider !== "openai") {
    return finError(
      "PROVIDER_AUTH",
      "Codex is configured for a model provider other than OpenAI, which Finisher cannot price",
      { harness: "codex", reason: "unsupportedProvider", provider: label(r.modelProvider) },
      "remove model_provider from your Codex config.toml, or set it to openai",
    );
  }
  return null;
}

/**
 * The service tier an instance's turns run on (Decision 11 as amended; priced in Task 13): the
 * thread's `serviceTier`, else the effective `service_tier` of `config/read`, else `null` (the
 * default). Finisher does not override the user's tier.
 */
export function effectiveServiceTier(facts: Pick<InstanceFacts, "thread" | "config">): string | null {
  if (typeof facts.thread.serviceTier === "string") return facts.thread.serviceTier;
  const c = plain(facts.config) ? facts.config.config : undefined;
  const tier = plain(c) ? c.service_tier : undefined;
  return typeof tier === "string" ? tier : null;
}

/**
 * The plan's reviewer, sandbox and approval policy are one of AM-8's (Task 9S, §3.1): the mode's
 * own (`workspace-write` + `on-request` + `auto_review`; `read-only` + `untrusted` + `user`), or
 * the fallback (`danger-full-access` + `untrusted`, the mode's reviewer) only where the probe
 * recorded that Codex's own sandbox does not start or blocks `fin` (`plan.codexSandbox`). Anything
 * else (`on-request` with full access lets every patch through unasked; `never` asks nobody) is
 * `PROVIDER_VERSION {missing: "sandboxPlan"}`.
 */
export function checkSandboxPlan(plan: Pick<CodexLaunch, "startParams" | "mode" | "codexSandbox">): FinError | null {
  const s = plan.startParams;
  const reviewer = REVIEWER[plan.mode];
  const own = plan.mode === "auto" ? s.sandbox === "workspace-write" && s.approvalPolicy === "on-request" : s.sandbox === "read-only" && s.approvalPolicy === "untrusted";
  const fallback = s.sandbox === "danger-full-access" && s.approvalPolicy === "untrusted";
  const proven = plan.codexSandbox === "unavailable" || plan.codexSandbox === "blocksFin";
  if (s.approvalsReviewer === reviewer && (own || (fallback && proven))) return null;
  const reason = fallback && !proven ? "unprovenFallback" : "notAm8";
  return versionError("sandboxPlan", "Codex's thread parameters are not the ones Finisher plans for this mode", { reason, mode: plan.mode, sandbox: label(s.sandbox), approvalPolicy: label(s.approvalPolicy), approvalsReviewer: label(s.approvalsReviewer) });
}

/** A refused `thread/start` (Decision 9 as amended: no dynamic tool is declared since D2b). */
export function threadStartRefused(e: FinError): FinError {
  const d = e.details as { reason?: unknown; rpcError?: { message?: unknown } } | null;
  if (e.code !== "PROVIDER_PROTOCOL" || d?.reason !== "rpcError") return e;
  const message = String(d.rpcError?.message ?? "");
  return versionError("threadStart", "Codex refused Finisher's thread parameters", { rpcError: message.slice(0, 200) });
}

// ---- the whole ----

/**
 * The predicate on one instance's facts against the plan it started with (Decision 8): null when
 * it holds, else the `PROVIDER_VERSION` the turn fails with (the caller kills the group).
 */
export function checkInstance(facts: InstanceFacts, plan: CodexLaunch, places: AgentPlaces): FinError | null {
  const pinned = codexPinFacts().version;
  return (
    checkInitialize(facts.initialize, pinned, facts.codexHome) ??
    checkConfig(facts.config, plan, places) ??
    checkRequirements(facts.requirements, plan) ??
    checkAgentRoots(facts.skills, facts.hooks, places) ??
    checkThread(facts.thread, plan)
  );
}

/** What an instance's gate holds: its events, and the facts it is checked on. */
export type InstanceItem<E> = { readonly kind: "event"; readonly event: E } | { readonly kind: "facts"; readonly facts: InstanceFacts; readonly places: AgentPlaces };

/**
 * One instance's gate (`cli/gate.ts`) with the mid-instance skills recheck: `recheckDue` is set by
 * `skills/changed`, and `recheck` (TODO(7E Task 10): the session runs it before every
 * `turn/start`, and as soon as `recheckDue` turns true) re-runs the agent-root check; a failure
 * refuses the gate (later events drop; the caller kills the group).
 */
export interface CodexInstanceGate<E> extends EventGate<InstanceItem<E>> {
  /** A `skills/changed` arrived since the last recheck. */
  readonly recheckDue: boolean;
  recheck(rpc: Pick<CodexRpc, "request">): Effect.Effect<void, FinError>;
}

/**
 * The gate of one instance: `push` each event (`{kind: "event"}`), `verify` the facts once
 * collected; nothing is forwarded before `checkInstance` passed, and a failure refuses (kill).
 */
export function instanceGate<E extends { readonly method: string; readonly name?: string }>(plan: CodexLaunch, place: Placer): CodexInstanceGate<E> {
  const gate = eventGate<InstanceItem<E>>((item) => (item.kind === "facts" ? checkInstance(item.facts, plan, item.places) : versionError("instanceFacts", "an event was checked in place of the instance's facts")));
  const cwds = typeof plan.startParams.cwd === "string" ? [plan.startParams.cwd] : [];
  let due = false;
  return {
    get state() {
      return gate.state;
    },
    get recheckDue() {
      return due;
    },
    // A skill appeared or changed mid-instance (the user's own, or one the agent planted under a
    // root the pin watches): the agent-root check runs again before the next turn. A skill
    // planted in the workspace's `.agents/skills` raises **no** notification on 0.167.0 (review,
    // real binary: none within 4 s, `skills/list` stays cached, `{forceReload: true}` lists it),
    // so the recheck runs before every turn anyway.
    push: (item) => {
      if (item.kind === "event" && skillsChanged(item.event)) due = true;
      return gate.push(item);
    },
    verify: (item) => gate.verify(item),
    refuse: (e) => gate.refuse(e),
    withdraw: (m) => gate.withdraw(m),
    discard: () => gate.discard(),
    recheck: (rpc) =>
      Effect.suspend(() => {
        due = false;
        return recheckSkills(rpc, cwds, place);
      }).pipe(Effect.tapError((e) => Effect.sync(() => void gate.refuse(e)))),
  };
}

/**
 * The agent-root check of `skills/list {cwds, forceReload: true}` and `hooks/list {cwds}` (review
 * 9R #2: a workspace hook may load under a trusted parent): an entry in an agent-writable root is
 * `PROVIDER_VERSION {missing: "isolation", item: "agentLayer", kind}`. `forceReload` because the
 * pin caches the list and a workspace skill planted mid-instance raises no `skills/changed`. TODO(7E Task 0 Step 3): whether a later turn of the same instance actually
 * offers such a skill to the model (if never, this is defence in depth). The listed paths are
 * placed off the event loop (`place`, #530).
 */
export function recheckSkills(rpc: Pick<CodexRpc, "request">, cwds: readonly string[], place: Placer): Effect.Effect<void, FinError> {
  return Effect.gen(function* () {
    const skills = yield* rpc.request("skills/list", { cwds: [...cwds], forceReload: true });
    const hooks = yield* rpc.request("hooks/list", { cwds: [...cwds] });
    const places = yield* Effect.promise(() => place(listPaths(skills, hooks)));
    if (!isPlaces(places)) return yield* Effect.fail(places);
    const e = checkAgentRoots(skills, hooks, places);
    if (e !== null) return yield* Effect.fail(e);
  });
}

/** `skills/changed`, decoded or not. */
export const skillsChanged = (n: { readonly method: string; readonly name?: string }): boolean => n.method === "skills/changed" || (n.method === "unknown" && n.name === "skills/changed");
