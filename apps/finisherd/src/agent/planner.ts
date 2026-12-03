// `agent.session.start`'s step 1 (plan 7A Decision 15.1; sub-project 7 §4.4, §4.7, §6.1, §6.2):
// what the session will be, before anything is made.
//
// - **Role** (`editor` by default) and **mode** (the role's default, at most its ceiling;
//   `MODE_INVALID`). A role is named by its qualified id, or by a short name §4.4's steps 5 and 6
//   resolve (8J Task 9, `definitions/roles.ts`): a pack's role narrows its mode as a host file's.
// - **Harness** (`builtin` by default): one registered on this server (`HARNESS_UNKNOWN`; the
//   `fake` harness exists only in test builds with `FIN_TEST_HOOKS=1`).
// - **Preset and model** for the built-in agent: `openrouter` by default, the model an
//   OpenRouter id (`<maker>/<model>`, `MODEL_UNKNOWN` otherwise; `{reason: noTools}` for a
//   listed model without tool calls) with the project's key or the server's default
//   (`PROVIDER_AUTH`); `local` needs the owner's endpoint (`PROVIDER_UNAVAILABLE`) and a model
//   the server lists, a known open-weight family or one the owner describes (`MODEL_UNKNOWN`).
//   The price is the runtime's check (`PRICING_UNKNOWN`). OpenRouter's listing is refreshed
//   first when it is a day old (best effort: the cache stands when the network does not).
// - **Model default**: the role's per harness (`roleModel`); the CLI harnesses (7D, 7E) read the
//   same field, and the CLI lists its own models, so a bundled role names none for them.
// - **Tools**: the role's allow-set rides on the plan (7D builds `--disallowedTools` from it).
// - **Budget**: the role's, which the starter may lower or fill in.
// - **A child** (7B Decision 17, `parent` given): its role must be in the parent role's
//   `spawn.roles`, checked now (`ROLE_UNKNOWN` otherwise, also with no role named); its mode at most the
//   parent's and the role's ceiling (`MODE_INVALID`; the default is the role's, lowered to the
//   parent's); its harness and preset the parent's unless given. An agent's child runs on the
//   same harness and provider as its parent (readiness audit AGENT-6, `childReach`, against the
//   plan's provider: `INVALID_REQUEST {reason: childHarness|childProvider}`); a person present
//   at the call (`options.personPresent`, #624) may name any. Its budget here is the role's,
//   lowered by the request; the runtime carves it from the parent's (Task 7, `carve.ts`).
import { actsForAgent, type Harness, type Mode, type Principal, type Session, type Weights } from "@finisher/contracts";
import { finError, finErrorRaw } from "../errors.ts";
import type { Catalogue } from "./catalogue/catalogue.ts";
import { OPENROUTER_ID } from "./catalogue/prices.ts";
import { accountChanged } from "./cli/account.ts";
import { type ClaudeAccess, claudeModelOffered } from "./claude/models.ts";
import { type CodexAccess, codexListDefault, codexModelListed, unsupportedAccount } from "./codex/models.ts";
import { BUNDLED_DEFAULT_ROLE } from "../plugins/bundled-packs.ts";
import type { Viewer } from "./definitions/pack-content.ts";
import { RoleCatalogue } from "./definitions/roles.ts";
import { budgetFor, MODE_RANK, type Role, roleModel } from "./roles.ts";
import { harnessUnknown, type PlanOptions, pricingUnknown, type SessionPlan, type SessionPlanner, type StartRequest } from "./runtime-deps.ts";
import type { LocalEndpoint } from "./settings.ts";

export interface PlannerDeps {
  /** The role catalogue, or the host's role files alone. */
  readonly roles: RoleCatalogue | ReadonlyMap<string, Role>;
  readonly catalogue: Pick<Catalogue, "describe">;
  /** The harnesses this server runs. */
  readonly harnesses: () => ReadonlySet<Harness>;
  /** Whether an OpenRouter key would be found for the project (its own, else the server's). */
  readonly hasKey: (projectId: string) => boolean;
  readonly local: () => LocalEndpoint | undefined;
  /** The models the local server lists; rejects when it does not answer. */
  readonly localModels: (endpoint: LocalEndpoint) => Promise<readonly string[]>;
  /** Refreshes OpenRouter's listing when it is stale; never rejects. */
  readonly refreshListing?: () => Promise<void>;
  /**
   * Claude Code's discovered models (`claude/models.ts`), or `undefined` when the harness is not
   * usable here (not installed, or `agents.claudeCode.enabled` off): then `HARNESS_UNKNOWN`.
   * Below the floor: `PROVIDER_VERSION`; an unconfirmed account change: `PROVIDER_ACCOUNT_CHANGED`.
   */
  readonly claude?: () => Promise<ClaudeAccess>;
  /**
   * Codex's discovered models and account (`codex/models.ts`), or `undefined` when the harness is
   * not usable here (not installed, or `agents.codex.enabled` off): then `HARNESS_UNKNOWN`.
   */
  readonly codex?: () => Promise<CodexAccess>;
}

const LOCAL_ID = /^[^\s\u0000-\u001f/\\][^\s\u0000-\u001f]{0,199}$/;

function modelUnknown(model: string | undefined, reason: string, fix: string): never {
  throw finError("MODEL_UNKNOWN", model === undefined ? "no model was named and the role has no default" : `${model} is not a model this session can use`, { ...(model === undefined ? {} : { model }), reason }, fix);
}

export function sessionPlanner(deps: PlannerDeps): SessionPlanner {
  const roles = RoleCatalogue.of(deps.roles);
  return {
    async plan(req: StartRequest, by: Principal, parent?: Session, options?: PlanOptions): Promise<SessionPlan> {
      // fc §2.3: an agent or MCP caller, or a call from an agent's process, sees no developer pack's role (`definitions/roles.ts`).
      const viewer = { agent: actsForAgent(by) || options?.agentCaller === true };
      const roleName = req.role ?? (parent === undefined ? BUNDLED_DEFAULT_ROLE : "");
      const role = parent === undefined ? roles.resolve(roleName, viewer) : childRole(roles, parent, roleName, viewer);
      const mode = req.mode ?? (parent === undefined ? role.defaultMode : lower(role.defaultMode, parent.mode));
      if (parent !== undefined && MODE_RANK[mode] > MODE_RANK[parent.mode]) {
        throw finError("MODE_INVALID", `a child works in its parent's ${parent.mode} mode at most`, { mode, parentMode: parent.mode, role: role.name }, `spawn it in ${parent.mode} mode or below`);
      }
      if (MODE_RANK[mode] > MODE_RANK[role.modeCeiling]) {
        throw finError("MODE_INVALID", `the ${role.name} role works in ${role.modeCeiling} mode at most`, { mode, ceiling: role.modeCeiling, role: role.name }, `start it in ${role.modeCeiling} mode or below`);
      }
      const harness = req.harness ?? parent?.harness ?? "builtin";
      // The plan's provider, decided once: the plan below and a child's check both use it.
      const provider = harness === "claudeCode" ? "anthropic" : harness === "codex" ? "openai" : harness === "fake" || (req.provider ?? (parent?.provider === "local" ? "local" : "openrouter")) === "local" ? "local" : "openrouter";
      // A child's reach first: whether another harness is installed is no business of an agent's child.
      // A person present may choose another (#624: never the principal's kind alone).
      if (parent !== undefined && options?.personPresent !== true) childReach(parent, harness, provider);
      if (!deps.harnesses().has(harness)) harnessUnknown(harness);
      const budget = budgetFor(role, req.budget);
      const base = { harness, role: role.name, mode, budget, tools: role.tools.allow, roleRecord: { id: role.id, sha256: role.sha256, critic: role.critic === true }, roleRules: role.rules };
      if (harness === "fake") {
        // Tests only: no model, no key, priced as local (nothing is charged).
        return { ...base, provider, model: req.model ?? "fake", weights: "unknown" };
      }
      if (harness === "claudeCode") return { ...base, provider, ...(await claudeModel(deps, req.model ?? roleModel(role, harness))) };
      if (harness === "codex") return { ...base, provider, ...(await codexModel(deps, req.model ?? roleModel(role, harness))) };
      if (harness !== "builtin") harnessUnknown(harness);
      if (provider === "local") return { ...base, provider, ...(await localModel(deps, req.model ?? roleModel(role, harness, "local"))) };
      const model = req.model ?? roleModel(role, harness, "openrouter");
      if (model === undefined || !OPENROUTER_ID.test(model)) {
        modelUnknown(model, model === undefined ? "noDefault" : "notOpenrouterId", "name an OpenRouter model id such as anthropic/claude-sonnet-5.5, or use --provider local");
      }
      if (!deps.hasKey(req.projectId)) {
        throw finError("PROVIDER_AUTH", "no OpenRouter key is set for this project or the server", { provider: "openrouter" }, "a person sets one with `finisherd provider key set openrouter` (the key on stdin)");
      }
      await deps.refreshListing?.();
      const info = deps.catalogue.describe("openrouter", model);
      if ((info.source === "openrouter" || info.source === "settings") && !info.capabilities.tools) {
        modelUnknown(model, "noTools", "pick a model that supports tool calls");
      }
      return { ...base, provider: "openrouter", model, weights: info.weights as Weights };
    },
  };
}

/**
 * A child an agent starts (readiness audit AGENT-6, spec §6.3): the same harness and provider as
 * its parent (`provider` is the plan's), so a session cannot start one that sends project data
 * elsewhere or spends money nobody chose. A CLI's child is therefore never built-in. A person
 * starting a child is not bound by it.
 */
function childReach(parent: Session, harness: Harness, provider: string): void {
  const same = `the same harness and provider as its parent (${parent.harness} on ${parent.provider})`;
  const fix = (other: string) => `spawn it with the same harness and provider as the parent (name neither), or ask a person to start ${other}`;
  if (harness !== parent.harness) {
    throw finError("INVALID_REQUEST", `a child runs on ${same}, not on ${harness}`, { field: "harness", reason: "childHarness", harness, parentHarness: parent.harness }, fix(`a ${harness} session`));
  }
  if (provider !== parent.provider) {
    throw finError("INVALID_REQUEST", `a child runs on ${same}, not on ${provider}`, { field: "provider", reason: "childProvider", provider, parentProvider: parent.provider }, fix(`one on ${provider}`));
  }
}

const lower = (a: Mode, b: Mode): Mode => (MODE_RANK[a] <= MODE_RANK[b] ? a : b);

/** The role `name` of `parent`'s child: `ROLE_UNKNOWN` unless `parent`'s role may spawn it and it is here (7B Decision 17). */
function childRole(roles: RoleCatalogue, parent: Session, name: string, viewer: Viewer): Role {
  const { role } = roles.ofSession(parent);
  if (role !== undefined) return roles.child(role, name, viewer);
  // The parent's own role is not here any more (its pack removed or disabled): it spawns nothing.
  throw finError("ROLE_UNKNOWN", `a ${parent.role} session's role is not available, so it spawns no children`, { role: name, parentRole: parent.role, roles: [] }, "ask a person to start the child");
}

/** Claude Code's model: a discovered `value` (`default`, an alias) or a `resolvedModel`; its weights are closed. */
async function claudeModel(deps: PlannerDeps, model: string | undefined): Promise<{ model: string; weights: Weights }> {
  const access = await deps.claude?.();
  if (access === undefined) harnessUnknown("claudeCode");
  if ("tooOld" in access) {
    const { version, floor } = access.tooOld;
    throw finError("PROVIDER_VERSION", `Claude Code${version === undefined ? "" : ` ${version}`} is older than ${floor}, the oldest this Finisher supports`, { harness: "claudeCode", ...(version === undefined ? {} : { version }), floor }, `update Claude Code to ${floor} or later`);
  }
  if ("accountChanged" in access) throw accountChanged(access.accountChanged.accountHash);
  const { models } = access;
  if (model === undefined || !claudeModelOffered(models, model)) {
    throw finError(
      "MODEL_UNKNOWN",
      model === undefined ? "no model was named and the role has no default" : `${model} is not a model the installed Claude Code offers`,
      { harness: "claudeCode", ...(model === undefined ? {} : { model }), reason: model === undefined ? "noDefault" : "notOffered" },
      `use one of: ${["default", ...models.map((m) => m.id)].filter((x, i, a) => a.indexOf(x) === i).join(", ")}`,
    );
  }
  return { model, weights: "closed" };
}

/**
 * Codex's model: a listed `model` or `id`, else the role's default, else the list's `isDefault`;
 * its weights are closed. A ChatGPT plan needs no price; an API key needs one (OpenRouter's
 * `openai/<model>` or the owner's `agents.models` entry): `PRICING_UNKNOWN` otherwise. Any other
 * account type is refused (detection refuses it too). Nothing discovered yet accepts a named id
 * (the app-server's own error is the answer then, as for Claude Code); with no model named, the
 * capability probe runs first and seeds the list (#834: a fresh server's first session). Its
 * failure is the answer: the session's open would meet the same probe.
 */
async function codexModel(deps: PlannerDeps, named: string | undefined): Promise<{ model: string; weights: Weights }> {
  const access = await deps.codex?.();
  if (access === undefined) harnessUnknown("codex");
  if ("versionMismatch" in access) {
    const { version, message, fix } = access.versionMismatch;
    throw finError("PROVIDER_VERSION", message ?? `Codex${version === undefined ? "" : ` ${version}`} is not a version this Finisher runs`, { harness: "codex", ...(version === undefined ? {} : { version }) }, fix ?? "update Codex to the version this Finisher is tested with (`npm install -g @openai/codex`)");
  }
  if ("accountChanged" in access) throw accountChanged(access.accountChanged.accountHash, "codex");
  if ("refused" in access) throw finErrorRaw(access.refused.code, access.refused.message, { harness: "codex" }, access.refused.fix);
  if ("signedOut" in access) {
    throw finError("PROVIDER_AUTH", "Codex is not signed in (or its account could not be read), so no session can start", { harness: "codex", reason: "signedOut" }, "sign in with the commands `finisherd provider signin codex` prints");
  }
  const { authMethod } = access;
  if (authMethod === undefined) throw finError("PROVIDER_AUTH", "Codex's account type is unknown", { harness: "codex", reason: "signedOut" }, "sign in with the commands `finisherd provider signin codex` prints");
  if (authMethod !== "chatgpt" && authMethod !== "apiKey") throw unsupportedAccount(authMethod);
  const models = named === undefined && access.seed !== undefined ? await access.seed() : access.models;
  const asked = named ?? codexListDefault(models);
  // The `model` turn/start takes: an entry's `id` plans as its `model`.
  const model = asked === undefined ? undefined : (models.find((m) => m.id === asked || m.alias === asked)?.id ?? asked);
  if (model === undefined || model === "" || (models.length > 0 && !codexModelListed(models, model))) {
    throw finError(
      "MODEL_UNKNOWN",
      model === undefined ? "no model was named and the role has no default" : `${model} is not a model the bundled Codex offers this account`,
      { harness: "codex", ...(model === undefined ? {} : { model: asked ?? model }), reason: model === undefined ? "noDefault" : "notOffered" },
      models.length === 0 ? "name a model with --model" : `use one of: ${models.map((m) => m.id).join(", ")}`,
    );
  }
  // Anything but a plan is charged by token price, and a plan whose money the owner charges needs one.
  if (authMethod !== "chatgpt" || access.chargePlanMoney === true) {
    await deps.refreshListing?.();
    if (deps.catalogue.describe("openai", model).price === undefined) throw pricingUnknown("openai", model);
  }
  return { model, weights: "closed" };
}

async function localModel(deps: PlannerDeps, model: string | undefined): Promise<{ model: string; weights: Weights }> {
  const endpoint = deps.local();
  if (endpoint === undefined) {
    throw finError("PROVIDER_UNAVAILABLE", "no local model endpoint is set", { provider: "local", reason: "notConfigured" }, "a person sets one with `finisherd provider local set <ollama|lmstudio|url>`");
  }
  if (model === undefined || !LOCAL_ID.test(model)) modelUnknown(model, model === undefined ? "noDefault" : "badName", "name the model with --model (`finisherd provider local test` lists the server's)");
  const info = deps.catalogue.describe("local", model);
  // A local model is never closed: a known family is open, anything else unknown.
  const weights: Weights = info.weights === "open" ? "open" : "unknown";
  if (info.source === "settings" || info.source === "family") return { model, weights };
  let listed: readonly string[];
  try {
    listed = await deps.localModels(endpoint);
  } catch {
    throw finError("PROVIDER_UNAVAILABLE", "the local model server does not answer", { provider: "local", reason: "unreachable" }, "start the model server, then try again (`finisherd provider local test`)");
  }
  if (!listed.includes(model)) modelUnknown(model, "notListed", "name a model the local server lists (`finisherd provider local test`), or describe it in agents.models");
  return { model, weights };
}
