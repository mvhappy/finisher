// The agent runtime as `main.ts` builds it (plan 7A Task 12; the 6b, 8b, 10 and 6b-fix notes):
// after the core and the project registry, before the transports serve.
//
// - Settings: `agents.*` (`settings.ts`); the catalogue with the owner's `agents.models` and
//   OpenRouter's cached listing (`<server-data>/agents/openrouter-models.json`), priced through
//   `cataloguePricing` (a non-local model without a price cannot start).
// - Secrets: the file `SecretStore` (none on Windows before 5B) behind `ModelGateway`, whose
//   grants and refusals are audited as `grant`.
// - Adapters: the built-in loop (`BuiltinAdapter` on `LocalModelGateway`, which holds both presets' clients, `nodes` for resume,
//   `index` for its write/read split) and its tools under `tools.builtin` (its workspace tools
//   decided by the provider permissions first, `builtin/workspace-rules.ts`); the scripted `fake`
//   harness only in a test-hooks build run with `FIN_TEST_HOOKS=1`.
// - The runtime gets the core's journal (Task 10) and boots (crash recovery, the outbox, the
//   credential reconcile, then its timers) before the transports serve; it closes on shutdown.
import { join } from "node:path";
import type { Harness, Node, ProviderInfo, Session } from "@finisher/contracts";
import { REGISTRY } from "@finisher/contracts/registry";
import { Context, Effect, type Scope } from "effect";
import { finError } from "../errors.ts";
import type { Audit } from "../control/audit.ts";
import type { ControlStore } from "../control/db.ts";
import type { RenderHooks } from "../media/render-hooks.ts";
import type { SecretBox } from "../secrets/box.ts";
import { grantAuditRow, LocalModelGateway, type RunningSessions } from "../secrets/gateway.ts";
import { heldFramesRoots } from "../media/held-frames.ts";
import { ruledFrameReader } from "./builtin/frame-rules.ts";
import { FileSecretStore, type SecretStore } from "../secrets/store.ts";
import type { ProviderAdapter } from "./adapter.ts";
import { AgentAdmin, listLocalModels } from "./admin.ts";
import { AgentApprovals, approvalKey } from "./approvals.ts";
import { type GrantPort, grantPort, type LiftPort } from "./grant-port.ts";
import { liftPort } from "./lift-record.ts";
import { type AutoMergeTriggerOptions, autoMergeTrigger, registryProjects } from "./auto-merge.ts";
import { type ProviderPermissions, providerPermissions, shellToolsOf } from "./permissions.ts";
import { ProviderRequests } from "./provider-requests.ts";
import { portableNowOf, remember } from "./remember.ts";
import type { RootRegistry } from "./portable-roots.ts";
import { checkBundleTopics, guideTopics } from "./definitions/skills.ts";
import { BUNDLED_TOPICS } from "./guide.ts";
import { sessionEnvironment } from "./session-environment.ts";
import { localClient, type ModelClient, openrouterClient } from "./builtin/compat.ts";
import { finIndex } from "./builtin/fin-tool.ts";
import { indexOf, ShellAttribution } from "./cli/attribution.ts";
import { ToolCallSource } from "./tool-call.ts";
import { BuiltinAdapter } from "./builtin/loop.ts";
import { builtinExecutor } from "./builtin/workspace-rules.ts";
import { BUNDLED_CATALOGUE, Catalogue } from "./catalogue/catalogue.ts";
import { OpenRouterPrices } from "./catalogue/prices.ts";
import type { AgentCore } from "./core.ts";
import type { BranchRegistry } from "./credentials.ts";
import { type RollbackRegistry, Rollbacks } from "./rollback.ts";
import { FakeAdapter, type FakeScript } from "./fake.ts";
import { fakeAllowed, fakeScriptsOf } from "./fake-scripts.ts";
import { sessionPlanner } from "./planner.ts";
import type { PackContent } from "./definitions/pack-content.ts";
import { pluginPackContent } from "./definitions/plugin-pack-content.ts";
import { type KindGated, kindGated } from "./definitions/kind-gate.ts";
import { RoleCatalogue } from "./definitions/roles.ts";
import { checkBundleNames } from "./definitions/prompts.ts";
import { loadBundled } from "./saved-prompts.ts";
import { BUNDLED_ROLES, type Role } from "./roles.ts";
import { Runtime } from "./runtime.ts";
import { cataloguePricing, type Pricing, type SessionEnvironment, type ToolExecutor } from "./runtime-deps.ts";
import { HookConfig } from "../hooks/config.ts";
import { buildHooks, type HookServeOptions, type HooksWiring, PluginLayer } from "../hooks/wiring.ts";
import { pluginHooksOf } from "../jobs/kinds/plugin.hook.ts";
import { jobDoneHooks } from "../hooks/jobs.ts";
import { reviewHooks } from "../hooks/review.ts";
import type { JobEngine } from "../jobs/api.ts";
import { pluginRecordsFor } from "../plugins/agent-access.ts";
import { commandNamesOf, pluginNames } from "../plugins/command-names.ts";
import type { PluginRecords } from "./rules-plugin-holds.ts";
import { liveInvokers } from "../plugins/host/rights.ts";
import { type CommandNaming, commandNaming } from "./command-of.ts";
import { LayeredRules } from "./rules.ts";
import { RuleStore } from "./rule-store.ts";
import type { AclBroker } from "../sandbox/broker.ts";
import { type LoginPathResolver, loginPathResolver, pushLoginPathWarningSource } from "../sandbox/login-path.ts";
import { HERMETIC_SEARCH, hermeticClis } from "./cli/hermetic.ts";
import { pushLoginHomesSource } from "./cli-home-choice.ts";
import { ClaudeCodeAdapter } from "./claude/adapter.ts";
import { toolRuleCount } from "./claude/auto.ts";
import { claudeProviderInfo } from "./claude/detect.ts";
import { claudeSearch } from "./claude/locate.ts";
import { CLAUDE_CODE_RESIDUALS, type ClaudeCodeResidual, residualStartWarnings } from "./claude/residuals.ts";
import { CodexAdapter } from "./codex/adapter.ts";
import { codexProviderInfo } from "./codex/detect.ts";
import { codexSearch } from "./codex/locate.ts";
import { type CodexAccess, CodexModelCache, codexAccess, sharedSeed, withCodexPricing } from "./codex/models.ts";
import { codexProbeWiring } from "./codex/probe-wiring.ts";
import { remainingIn } from "./claude/usage.ts";
import { type ClaudeAccess, ClaudeModelCache, claudeAccess, withClaudePricing } from "./claude/models.ts";
import { type SessionSandboxDeps, sessionSandboxes } from "./sandbox.ts";
import { launcherServer } from "./sandbox-input.ts";
import { claudeBashSandbox, claudeCodeSettings, codexGuardian, codexSettings, framesOffAnywhere, framesPolicy, readAgentSettings, resolveFinPath } from "./settings.ts";
import type { AgentStore } from "./store.ts";
import { liveWriters, recordedWriters, reviewPort } from "./review-link.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import type { Journal } from "@finisher/fin-node";
import { journalReviewVerdicts, registryEngine, startReviews } from "../reviews/service.ts";
import { AgentLookup } from "./store-lookup.ts";
import { UnconfinedSessions } from "../media/vetted.ts";
import { realPathNative } from "../real-path.ts";

/** `serve`'s agent options (tests). */
export interface AgentServeOptions {
  /** The `fake` harness's scripts: used only when the fake is allowed (`fakeAllowed`). */
  readonly fakeScripts?: readonly FakeScript[];
  /**
   * Every request the wiring makes itself: the local server's `GET /models` and OpenRouter's
   * model list (tests: a loopback-only fetch, so no test reaches the network).
   */
  readonly fetch?: typeof fetch;
  readonly roles?: ReadonlyMap<string, Role>;
  /** Tests (8J Task 10): the enabled packs' roles, prompts and skills, in place of the manifest-backed content. */
  readonly packContent?: PackContent;
  /** The runtime's hourly sweep and budget check (default on). */
  readonly timers?: boolean;
  /** A test's crash point: runs after a one-time grant was consumed, before the handler (7B Task 5). */
  readonly afterGrantConsumed?: (sessionId: string, idem: string) => Promise<void>;
  /** Tests (7B Task 6): the fake's tool runner, a pause in a spawn, the stop grace. */
  readonly fakeTools?: ToolExecutor;
  readonly afterChildOpened?: (childId: string) => Promise<void>;
  readonly stopGraceMs?: number;
  /** Another `fin-sandbox-exec` for sessions (tests: one that fails as the launcher does). */
  readonly sandboxLauncher?: string;
  /** The user's login `PATH` (default: read from their login shell, `loginPathResolver`; tests). */
  readonly loginPath?: () => Promise<string | undefined>;
  /** Tests (7B Task 12): the `auto` merge trigger's availability, verdicts and observer. */
  readonly autoMerge?: AutoMergeTriggerOptions;
  /** Tests (7F Task 4): the hook processes' sandbox status or launcher. */
  readonly hooks?: HookServeOptions;
  /** Tests: the Claude Code residuals to warn about (default `CLAUDE_CODE_RESIDUALS`, spec §8.6.4). */
  readonly claudeResiduals?: readonly ClaudeCodeResidual[];
}

/** What the handlers and the console RPCs use. */
export interface AgentRuntimeParts {
  readonly runtime: Runtime;
  readonly admin: AgentAdmin;
  readonly adapters: ReadonlyMap<Harness, ProviderAdapter>;
  readonly lookup: AgentLookup;
  readonly catalogue: Catalogue;
  /** Command rules (7B Task 2): every layer, and the `local` layer and trust in `control.db`. */
  readonly rules: LayeredRules;
  readonly ruleStore: RuleStore;
  /** Hook configuration (7F Task 2): every layer, project files against `project_trust.hooksHash`. */
  readonly hooks: HookConfig;
  /** The hook engine (7F Task 4) and what the chain takes from it; closed on shutdown. */
  readonly hookWiring: HooksWiring;
  readonly roles: ReadonlyMap<string, Role>;
  /** The enabled packs' content (8J Tasks 9 to 11), gated by `managed`'s `forbid.kinds` (8I Task 11c). */
  readonly packContent: KindGated;
  /** The host's roles and every enabled pack's, by qualified id (8J Task 9). */
  readonly roleCatalogue: RoleCatalogue;
  /** Reads the enabled packs' content and checks it as a build would: `main.ts` calls it once the plugins are settled at start, and a throw stops the start. */
  readonly checkPackContent: () => void;
  /** Durable approvals for agents' asks (7B Task 4) and the key of their `argsHash`. */
  readonly approvals: AgentApprovals;
  readonly approvalKey: Buffer;
  /** One-time grants for `commandRules` (7B Task 5). */
  readonly grants: GrantPort;
  /** The decision record of a call a remembered allow let through (#747, `lift-record.ts`). */
  readonly lifts: LiftPort;
  /** Provider permission requests (7B Task 5). */
  readonly permissions: ProviderPermissions;
  readonly requests: ProviderRequests;
  /** CLI shells' inferred attribution (7D Task 12): the chains' after stage matches with it. */
  readonly attribution: ShellAttribution;
  /** How calls are named for rules and hooks: the registry's commands and plugin commands' recorded names (#550). */
  readonly naming: CommandNaming;
  /** The plugins' grants and agent-access records, for `default.plugin-egress`'s `where.pluginHolds` (8J Task 4). */
  readonly pluginRecords: PluginRecords;
}

export class AgentRuntimeTag extends Context.Service<AgentRuntimeTag, AgentRuntimeParts>()("finisherd/AgentRuntime") {}

export { FAKE_SCRIPTS_ENV, fakeAllowed, fakeScriptsOf } from "./fake-scripts.ts";

export interface AgentWiringDeps {
  readonly serverData: string;
  readonly core: AgentCore;
  readonly registry: BranchRegistry & RollbackRegistry & { readonly dirOf: (projectId: string) => string | undefined; readonly indexedDirOf?: (projectId: string) => string | undefined; readonly knownDirs?: () => ReadonlyArray<string> };
  /** `control.db` (the store's), for the lookups `AgentStore` does not offer. */
  readonly db: ConstructorParameters<typeof AgentLookup>[0];
  /** `control.db` itself, for the approvals' check-and-insert transactions (7B Task 4). */
  readonly control: ControlStore;
  readonly audit: Audit;
  /** `FIN_SERVER` for the built-in `fin`: the local socket (it runs outside the OS sandbox, spec §8.9). */
  readonly endpoint: string;
  /** The agent listener's endpoint, started on first need: `FIN_SERVER` of sandboxed sessions on Linux (plan 7C Task 11). */
  readonly agentListener?: () => Promise<string>;
  /** The libraries' roots (every library in v1: library reach is server-wide), read by sandboxed sessions (plan 7C Decision 6). */
  readonly libraryRoots?: () => ReadonlyArray<string>;
  /** The linked folders and libraries portable rules name (#687 P5, `portable-roots.ts`); none: no root line applies. */
  readonly roots?: RootRegistry;
  readonly log: (message: string) => void;
  readonly options?: AgentServeOptions;
  /** The box `secrets.json` seals with: the vault's (5B Decision 7); the identity box when absent. */
  readonly secretBox?: SecretBox;
  /** Windows: the server's ACL broker and the pipe's `allow` (plan 7C Task 10). */
  readonly acl?: AclBroker;
  readonly allowPipe?: (sid: string) => void;
}

/** The node kinds `historyFromNodes` reads a payload of. */
const HISTORY_KINDS: ReadonlySet<Node["kind"]> = new Set(["userMessage", "assistantMessage", "reasoning", "toolCall", "toolResult", "notice", "summary"]);

/**
 * Every stored node of a session, in order, each payload the rebuild reads (`historyFromNodes`)
 * read from its blob when it is past the inline limit: a large prompt, reply, tool input or
 * result, or summary comes back byte for byte (the built-in loop rebuilds its history on resume).
 * A `toolCall` is read as v2 whatever its stored form (`store.toolCall`, #322).
 */
export async function allNodes(store: AgentStore, sessionId: string): Promise<Node[]> {
  const out: Node[] = [];
  for (let from = 1; ; ) {
    const page = store.nodes(sessionId, from, 1000);
    out.push(...page);
    if (page.length < 1000) break;
    from = page[page.length - 1]!.seq + 1;
  }
  for (const [i, n] of out.entries()) {
    if (n.kind === "toolCall") out[i] = { ...n, payload: await store.toolCall(n) };
    else if (n.blobRef !== undefined && HISTORY_KINDS.has(n.kind)) out[i] = { ...n, payload: await store.payload(n) };
  }
  return out;
}

function openSecrets(serverData: string, log: (m: string) => void, box: SecretBox | undefined): SecretStore | undefined {
  try {
    return new FileSecretStore(serverData, box === undefined ? {} : { box });
  } catch (e) {
    log(`agent keys unavailable: ${(e as Error).message}`);
    return undefined;
  }
}

/**
 * The sessions the model gateway gives a key to: one in a run. A run waiting on a card is still
 * the run (7B Task 4): its loop goes on meanwhile. Idle, interrupted or ended ones get none.
 */
export function gatewaySessions(store: { get(id: string): Session | undefined }): RunningSessions {
  return {
    isRunning: (id) => {
      const status = store.get(id)?.status;
      return status === "running" || status === "waitingApproval";
    },
  };
}

/**
 * Claude Code's share of the wiring: the model cache (Task 7's session records its `initialize`
 * list there), what the planner may know of it (absent unless detected and enabled, too old below
 * the floor, else the models of the detected version and account) and `anthropic` pricing.
 */
export function claudeWiring(info: () => Promise<ProviderInfo>, serverData: string): { cache: ClaudeModelCache; planning: () => Promise<ClaudeAccess>; pricing: (base: Pricing) => Pricing } {
  const cache = new ClaudeModelCache(serverData);
  return { cache, planning: async () => claudeAccess(await info(), cache), pricing: withClaudePricing };
}

/**
 * Codex's share of the wiring (plan 7E Task 9): the model cache (Task 10's session records its
 * `model/list` there), what the planner may know of it (absent unless detected and enabled, the
 * models of the detected version and account, with the account's method) and `openai` pricing.
 * `probe` (the capability probe of the detected binary in the sessions' mode) seeds an empty list
 * when no model is named (#834); planners share one run (`sharedSeed`).
 */
export function codexWiring(info: () => Promise<ProviderInfo>, serverData: string, chargePlanMoney: () => boolean = () => codexSettings(serverData).chargePlanMoney === true, probe?: () => Promise<void>): { cache: CodexModelCache; planning: () => Promise<CodexAccess>; pricing: (base: Pricing) => Pricing } {
  const cache = new CodexModelCache(serverData);
  const seeds = probe === undefined ? undefined : sharedSeed(probe);
  // Each planning takes its seed before it reads the cache (`sharedSeed`).
  return { cache, planning: () => { const seed = seeds?.(); return info().then((i) => codexAccess(i, cache, chargePlanMoney(), seed)); }, pricing: withCodexPricing };
}

export const buildAgentRuntime = (d: AgentWiringDeps): Effect.Effect<AgentRuntimeParts, never, Scope.Scope> =>
  Effect.gen(function* () {
    const { core, serverData, log } = d;
    const roles = d.options?.roles ?? BUNDLED_ROLES;
    // The enabled plugins' validated `contributes.roles`, `prompts` and `skills` (8J Tasks 9 to 11), read once the plugins are settled (`checkPackContent`).
    const live = d.options?.packContent === undefined ? pluginPackContent(d.control, serverData, log) : undefined;
    const packContent = kindGated(d.options?.packContent ?? live!);
    const roleCatalogue = new RoleCatalogue({ host: roles, packs: packContent, recordOf: (id) => core.store.roleRecords.of(id)?.id });
    const read = readAgentSettings(serverData);
    if (read.error !== undefined) log(`settings.json agents: ${read.error} (defaults used)`);
    const settings = read.settings;
    // `agents.frames` (#359, #365): what withholding frames cannot stop in a CLI session (spec §4.4).
    if (framesOffAnywhere(serverData) && (settings.claudeCode.enabled || settings.codex.enabled)) {
      log(
        "agents.frames withholds frames for some projects: enforced for the built-in agent; best effort for Claude Code and Codex until agent sessions are sandboxed. Their looks are kept in server data, outside the project, an agent's fin look --out is refused, Claude Code is denied Read of image files under the project's workspace/ and the held frames, Codex runs without view_image, and both are told why; not covered: the CLI's shell can still read and print a file it can reach (base64, cat), in auto mode a call the CLI approves itself never reaches Finisher, an image read before frames were withheld is replayed on resume, managed settings (allowManagedPermissionRulesOnly) override the rules, and the user's own MCP servers, skills and plugins are not covered. Only the built-in agent guarantees it",
      );
    }
    const prices = new OpenRouterPrices(join(serverData, "agents", "openrouter-models.json"), core.clock);
    let catalogue: Catalogue;
    try {
      catalogue = Catalogue.load(BUNDLED_CATALOGUE, { extra: settings.models, prices });
    } catch (e) {
      log(`agents.models is not used: ${(e as Error).message}`);
      catalogue = Catalogue.load(BUNDLED_CATALOGUE, { prices });
    }
    const secrets = openSecrets(serverData, log, d.secretBox);
    const finPath = resolveFinPath(settings);
    // `toolCall` nodes name their commands with this `fin`'s parse once it has loaded (#322; never waited on).
    core.store.toolCalls = new ToolCallSource(() => finIndex(finPath), finPath);
    core.store.toolCalls.warm();
    // Every CLI harness's process goes through its session sandbox (plan 7C Task 11); what the
    // launcher observes is audited (`sandbox.violation`, spec §8.8: no path, the root kind).
    const realData = realPathNative(serverData);
    // The user's login `PATH` (owner answer O11, `sandbox/login-path.ts`), read when the first CLI
    // sandbox opens (a detection, usually), never on a server that runs no CLI; a failed read is
    // logged, warns `LOGIN_PATH_UNREAD` and is tried again later. This runtime's resolver is the
    // newest warning source (one given without a warning hides older ones) until the runtime
    // stops; the resolver it made is closed then (a read in flight ends, its shells killed).
    const own = d.options?.loginPath === undefined ? loginPathResolver({ log }) : undefined;
    const loginPath = d.options?.loginPath ?? own!;
    const removeWarning = pushLoginPathWarningSource((loginPath as Partial<LoginPathResolver>).warning ?? (() => undefined));
    // The login shell's CLAUDE_CONFIG_DIR and CODEX_HOME (#874, owner decision B; `cli-home-choice.ts`).
    const removeHomes = pushLoginHomesSource(() => (loginPath as Partial<LoginPathResolver>).homes?.() ?? Promise.resolve({}));
    yield* Effect.addFinalizer(() =>
      Effect.sync(() => {
        removeWarning();
        removeHomes();
        own?.close();
      }),
    );
    const sandboxDeps: SessionSandboxDeps = {
      serverData: realData,
      projectDirOf: d.registry.dirOf,
      // Every project folder the server knows, read at each check (review 7D codexo-14).
      projectDirs: () => d.registry.knownDirs?.() ?? [],
      // Every session folder an agent can write, from the server's own metadata (review 7D codexo-15 S2).
      sessionRoots: () =>
        core.store.tree.live().flatMap(({ id, projectId }) => {
          const dir = d.registry.dirOf(projectId) ?? d.registry.indexedDirOf?.(projectId);
          return dir === undefined ? [] : [join(dir, "workspace", id)];
        }),
      finPath,
      loginPath,
      loginSecrets: () => (loginPath as Partial<LoginPathResolver>).secretFiles?.() ?? [],
      localEndpoint: d.endpoint,
      ...(d.agentListener === undefined ? {} : { agentListener: d.agentListener }),
      // #296 (owner Q2): a Linux Claude Code session with its own Bash sandbox reaches `fin` over the listener.
      listenerFor: (h) => h === "claudeCode" && claudeBashSandbox(claudeCodeSettings(serverData)),
      libraryRoots: async () => d.libraryRoots?.() ?? [],
      ...(d.acl === undefined ? {} : { acl: d.acl }),
      ...(d.allowPipe === undefined ? {} : { allowPipe: d.allowPipe }),
      ...(d.options?.sandboxLauncher === undefined ? {} : { launcher: () => d.options!.sandboxLauncher! }),
      log,
      onViolation: (v) =>
        d.audit.append({ kind: "sandbox.violation", principal: { kind: "agent", id: v.sessionId }, outcome: "denied", details: { session: v.sessionId, op: v.op, profile: v.profile, rootKind: v.rootKind } }),
    };
    const residuals = d.options?.claudeResiduals ?? CLAUDE_CODE_RESIDUALS;
    // Claude Code is looked up on the login `PATH` first (#874, `claude/locate.ts`): the line and a session's start alike.
    // A test server's are hermetic (`cli/hermetic.ts`): only `agents.<cli>.path` is found.
    const hermetic = hermeticClis();
    const claudeLookup = hermetic ? HERMETIC_SEARCH : claudeSearch(sandboxDeps.platform ?? process.platform, { loginPath });
    const claudeInfo = () => claudeProviderInfo({ sandbox: sandboxDeps, residuals, search: claudeLookup });
    // Codex likewise (#874, owner decision A): the user's own, on the login `PATH` first (`codex/locate.ts`).
    const codexLookup = hermetic ? HERMETIC_SEARCH : codexSearch(sandboxDeps.platform ?? process.platform, { loginPath });
    const codexInfo = () => codexProviderInfo({ sandbox: sandboxDeps, search: codexLookup });
    // One probe run per binary and mode at a time, for planning's seed (#834) and the adapter's
    // open alike; the mode is the one the adapter's process start reads (AM-1).
    // Both probe the version detection read (review of e1c555581, `codex/probe-wiring.ts`).
    const { probe: codexProbe, seed: codexSeed } = codexProbeWiring({ sandbox: sandboxDeps, search: codexLookup, mode: () => (codexGuardian(codexSettings(serverData)) ? "auto" : "manual") });
    const codex = codexWiring(() => Effect.runPromise(codexInfo()), serverData, undefined, () => Effect.runPromise(Effect.result(codexSeed)).then((r) => (r._tag === "Failure" ? Promise.reject(r.failure) : undefined)));
    const admin = new AgentAdmin({
      serverData,
      secrets,
      localPresets: catalogue.localPresets,
      claudeCode: claudeInfo,
      codex: codexInfo,
      ...(d.options?.fetch === undefined ? {} : { fetch: d.options.fetch }),
      audit: (by, details) => d.audit.append({ kind: "settings.write", principal: { kind: by.kind, id: by.id }, outcome: "ok", details }),
    });
    const cachingFor = (model: string) => catalogue.describe("openrouter", model).capabilities.caching;
    const openrouter = openrouterClient({ cachingFor, clock: core.clock });
    const locals = new Map<string, ModelClient>();
    const client = (preset: "openrouter" | "local"): ModelClient => {
      if (preset === "openrouter") return openrouter;
      const local = admin.local();
      if (local === undefined) throw finError("PROVIDER_UNAVAILABLE", "no local model endpoint is set", { provider: "local", reason: "notConfigured" }, "a person sets one with `finisherd provider local set <ollama|lmstudio|url>`");
      let c = locals.get(local.baseUrl);
      if (c === undefined) locals.set(local.baseUrl, (c = localClient(local.baseUrl, { clock: core.clock })));
      return c;
    };
    const gateway = new LocalModelGateway(
      secrets,
      gatewaySessions(core.store),
      // The key's scope (`project` or `server`) or `local`, never the key or an address.
      { record: (g) => d.audit.append(grantAuditRow(g)) },
      core.clock,
      client,
    );
    // Rules before the adapters (#295): an auto-mode CLI instance's `rulesAdvisory` counts the
    // session's `tool:*` deny/ask rules at its start; they reach the runtime's events too.
    const ruleStore = new RuleStore(d.db);
    const dirOf = (projectId: string) => d.registry.dirOf(projectId) ?? d.registry.indexedDirOf?.(projectId);
    const roots = d.roots === undefined ? {} : { roots: d.roots };
    const rules = new LayeredRules({ serverData, store: ruleStore, roles: roleCatalogue, dirOf, ...roots, log });
    // A rule naming `where.costOver` is said at start, and once per load after (#185): it fails closed, never silently.
    rules.sayUnknownWhere();
    // The provider permissions before the adapters: the built-in frame reader is decided by them too (#570).
    const permissions = providerPermissions({ rules, dirOf });
    // Advisory only: rules that cannot be read give no notice (the calls' own checks report them).
    const toolRules = async (sessionId: string) => {
      try {
        const s = core.store.get(sessionId);
        // The project's files read off the event loop (#530); late, they count none (advisory only).
        return s === undefined ? 0 : toolRuleCount(rules.layers({ session: s, files: await rules.prefetch({ session: s }) }).rules.filter((r) => r.id !== "project.unreadable"));
      } catch (e) {
        log(`agent rules: the rulesAdvisory count could not be read: ${e instanceof Error ? e.message : String(e)}`);
        return 0;
      }
    };
    const adapters = new Map<Harness, ProviderAdapter>();
    adapters.set(
      "builtin",
      BuiltinAdapter({
        gateway,
        // In the read path-rule family (#570, `builtin/frame-rules.ts`).
        frames: ruledFrameReader((projectId) => d.registry.dirOf(projectId), { permissions, session: (id) => core.store.get(id) }),
        sendFrames: (projectId) => framesPolicy(serverData, projectId),
        catalogue,
        finPath,
        index: () => finIndex(finPath).catch(() => undefined),
        nodes: (id) => allNodes(core.store, id),
      }),
    );
    if (fakeAllowed()) adapters.set("fake", FakeAdapter(fakeScriptsOf(d.options?.fakeScripts)));
    // Claude Code (plan 7D Task 7): always registered, nothing run at boot; planning decides live
    // (detected and `agents.claudeCode.enabled`), and each open checks the setting again.
    const claude = claudeWiring(() => Effect.runPromise(claudeInfo()), serverData);
    // CLI shells' attribution before the adapters (auto-modes plan AM-5): an adapter opens a
    // window at a call's announcement; the runtime binds it (its journal) and the chains match.
    // One instance for every CLI harness: Claude Code's `Bash` and Codex's `shell`.
    const attribution = new ShellAttribution({ index: indexOf(() => finIndex(finPath)), finPath, shellTools: new Set([...shellToolsOf("claudeCode"), ...shellToolsOf("codex")]) });
    adapters.set("claudeCode", ClaudeCodeAdapter({ attribution, sandbox: sandboxDeps, search: claudeLookup, sessions: core.store, nodes: (id) => allNodes(core.store, id), models: claude.cache, toolRules, ids: core.ids, remaining: remainingIn(() => core.store.ledger()), chargePlanMoney: () => claudeCodeSettings(serverData).chargePlanMoney === true, heldRoots: heldFramesRoots(serverData), log: (m, x) => log(`${m} ${JSON.stringify(x)}`) }));
    // Codex (plan 7E Task 10): the same, on `agents.codex.enabled`; its instances feed `codex.cache`.
    adapters.set("codex", CodexAdapter({ attribution, sandbox: sandboxDeps, search: codexLookup, sessions: core.store, nodes: (id) => allNodes(core.store, id), models: codex.cache, probe: codexProbe, toolRules, ids: core.ids, remaining: remainingIn(() => core.store.ledger()), catalogue, chargePlanMoney: () => codexSettings(serverData).chargePlanMoney === true, providerTurns: core.store.providerTurns, log: (m, x) => log(`${m} ${JSON.stringify(x)}`) }));
    // The role prompt with its topic list, the same for every harness (7G Task 8, OD7); it goes to an agent: the topics an agent may see, the packs' read at each use (8J Task 11, `definitions/skills.ts`).
    const environment: SessionEnvironment = sessionEnvironment({ roles: roleCatalogue, topics: () => guideTopics(BUNDLED_TOPICS, packContent, { agent: true }), finPath, server: d.endpoint, projectDirOf: d.registry.dirOf });
    const planner = sessionPlanner({
      roles: roleCatalogue,
      catalogue,
      harnesses: () => new Set(adapters.keys()),
      hasKey: (projectId) => gateway.status(projectId).ready,
      local: () => admin.local(),
      localModels: (e) => listLocalModels(e.baseUrl, d.options?.fetch),
      // Claude Code plans only when detected and enabled, read at each plan.
      claude: claude.planning,
      // Codex likewise.
      codex: codex.planning,
      // Best effort: the cached listing stands when OpenRouter cannot be reached.
      // One fetch at a time, and none for 15 minutes after a failure (`OpenRouterPrices`).
      refreshListing: () =>
        prices.refreshIfStale(catalogue.openrouterBaseUrl, d.options?.fetch ?? fetch, AbortSignal.timeout(10_000), (e: unknown) => log(`OpenRouter's model list was not refreshed: ${String(e)}`)),
    });
    // The approval key and provider requests before the runtime: its events reach them.
    // The plugin layer (7F Task 10): empty until `startAgentReviews` binds the plugin host's handlers.
    const plugins = new PluginLayer();
    // How calls are named (#550): the registry's commands and the plugin host's record of plugin command names.
    const naming = commandNaming(REGISTRY, pluginNames(commandNamesOf(d.control)));
    const hooks = new HookConfig({ serverData, trustOf: (id) => ruleStore.trustOf(id), dirOf, plugins: () => plugins.rows(), naming });
    // `fin` hooks (7F Task 5): their own credentials through 5A's, `fin` and its endpoint as the session sandbox's.
    const finServer = (launcher: boolean) => (launcher ? launcherServer(sandboxDeps, process.platform) : Promise.resolve({ env: d.endpoint }));
    const hookProcess = { finPath, finServer, ...(d.acl === undefined ? {} : { acl: d.acl }), ...(d.allowPipe === undefined ? {} : { allowPipe: d.allowPipe }) };
    const hookWiring = buildHooks({ config: hooks, plugins, serverData: realData, audit: d.audit, log, credentials: core.credentials.base, sessions: core.store, process: hookProcess, naming, ...(d.options?.hooks === undefined ? {} : { options: d.options.hooks }) });
    yield* Effect.addFinalizer(() => Effect.promise(() => hookWiring.close()));
    const key = approvalKey(serverData);
    // The approvals need the runtime (their nodes, answers): made after it, looked up late.
    let approvals: AgentApprovals | undefined;
    const requests = new ProviderRequests({ permissions, approvals: () => approvals, key, consume: (id) => core.store.consumeApproval(id), attribution });
    const sandboxes = sessionSandboxes(sandboxDeps);
    // 6E Task 25: a session the last run left live unconfined stamps `lastUnconfinedSessionAt` now.
    const unconfined = new UnconfinedSessions(d.control.db);
    try {
      unconfined.atStart();
    } catch (e) {
      log(`agent sessions: the unconfined-session record could not be read: ${e instanceof Error ? e.message : String(e)}`);
    }
    const runtime = new Runtime({
      core,
      unconfined,
      // A session's end for good forgets its model grants (#399).
      gateway,
      requests,
      // The documented residuals on each start on Claude Code, logged once (spec §8.6.4).
      startWarnings: residualStartWarnings(residuals, log),
      registry: d.registry,
      rollbacks: new Rollbacks({ store: core.store, registry: d.registry, outcomes: core.outcomes, ids: core.ids }),
      adapters: [...adapters.values()],
      planner,
      environment,
      sandboxes,
      // Session events and context delivery (7F Task 6).
      hooks: hookWiring.session,
      sessionEvents: hookWiring.session,
      // A `fin` call that meets a card waits on it (7B Task 5); a workspace tool call is decided
      // by the provider permissions first (#371, `builtin/workspace-rules.ts`).
      tools: {
        builtin: builtinExecutor({
          finPath,
          projectDirOf: d.registry.dirOf,
          serverData,
          ...(settings.toolTimeoutS === undefined ? {} : { timeoutMs: settings.toolTimeoutS * 1000 }),
          permissions,
          approvals: () => approvals,
          store: core.store,
          key,
          withdraw: (id) => runtime.withdrawApproval(id),
          now: () => core.clock.now(),
        }),
        ...(d.options?.fakeTools === undefined ? {} : { fake: d.options.fakeTools }),
      },
      ...(d.options?.afterChildOpened === undefined ? {} : { afterChildOpened: d.options.afterChildOpened }),
      ...(d.options?.stopGraceMs === undefined ? {} : { stopGraceMs: d.options.stopGraceMs }),
      journal: attribution.journal(core.journal),
      pricing: codex.pricing(claude.pricing(cataloguePricing(catalogue))),
      // Children's roles and limits, live limits (7B Task 6).
      roles: roleCatalogue,
      ...(settings.limits === undefined ? {} : { limits: settings.limits }),
      ...(settings.retentionDays === undefined ? {} : { retentionDays: settings.retentionDays }),
      ...(d.options?.timers === undefined ? {} : { timers: d.options.timers }),
      log: (message, details) => log(`${message} ${JSON.stringify(details)}`),
    });
    // Recovery before the transports serve: every live session interrupted, open calls given
    // their synthetic results, reservations returned, the outbox and credentials reconciled.
    const recovered = yield* Effect.promise(() => runtime.boot());
    if (recovered.interrupted.length > 0 || recovered.closedCalls > 0) log(`agent sessions recovered: ${recovered.interrupted.length} interrupted, ${recovered.closedCalls} open calls closed`);
    yield* Effect.addFinalizer(() => Effect.promise(() => runtime.close()));
    const made = new AgentApprovals({
      control: d.control,
      store: core.store,
      clock: core.clock,
      opened: (s, a, node) => runtime.approvalOpened(s, a, node),
      approve: (id, decision, by) => runtime.approve(id, decision, {}, by),
      remember: (a, decision, scope, by, now) => remember({ ruleStore, sessions: core.store, dirOf, audit: d.audit, clock: core.clock, ...roots }, a, decision, scope, by, now),
      portableNow: (a, scope) => portableNowOf({ ruleStore, sessions: core.store, dirOf, audit: d.audit, clock: core.clock, ...roots }, a, scope),
    });
    approvals = made;
    const grants = grantPort(made, core.store, key, d.options?.afterGrantConsumed);
    // A decision record that cannot be written is logged, never the call's failure (#758).
    const lifts = liftPort(runtime, (m, x) => log(`${m} ${JSON.stringify(x ?? {})}`));
    // Read once the plugins are settled; two definitions a short name reaches, or a bundled role's topic nothing bundled defines, are build errors (fc §4.4 step 5).
    const checkPackContent = (): void => {
      live?.refresh();
      roleCatalogue.check();
      checkBundleNames(loadBundled(roles).keys(), packContent.ungated);
      checkBundleTopics(BUNDLED_TOPICS, roles, packContent.ungated);
    };
    return { runtime, admin, adapters, lookup: new AgentLookup(d.db), catalogue, rules, ruleStore, hooks, hookWiring, roles, packContent, roleCatalogue, checkPackContent, approvals: made, approvalKey: key, grants, lifts, permissions, requests, attribution, naming, pluginRecords: pluginRecordsFor(d.control) };
  });

/** What `startAgentReviews` needs: the project registry, the diagnostics journal, the agent core and runtime. */
export interface AgentReviewsDeps {
  readonly control: ControlStore;
  readonly projects: ProjectRegistryShape;
  readonly audit: Audit;
  readonly journal: Journal;
  readonly core: AgentCore;
  readonly runtime: Runtime;
  /** The hook engine (7F Task 8: `BranchReady`, `PreMerge`/`PostMerge` on the `auto` path, `JobDone`). */
  readonly hooks: HooksWiring;
  /** The job engine's bus, for `JobDone`; its kinds, for the plugin host's hook handlers (`plugin.hook`). */
  readonly jobs: Pick<JobEngine, "onDone" | "kinds">;
  /** Tests (7B Task 12): the trigger's availability, verdicts and observer. */
  readonly autoMerge?: AutoMergeTriggerOptions;
  /** `media.render`'s `PostRender` binder (6E Task 13), bound to the hook engine here. */
  readonly renderHooks?: Pick<RenderHooks, "bind">;
}

/**
 * The reviews (5E), bound to the agent core's review link, and the `auto` merge policy's
 * trigger (7B Task 12) on its `branchReady`: unavailable until sub-project 10, so nothing merges.
 * 7F Task 8: the `BranchReady` hooks on every `branchReady`, the trigger's `preMerge` point (a
 * test's own still overrides it) and `PostMerge` after an auto merge (`hooks/review.ts`);
 * `JobDone` on the job engine's `onDone` (`hooks/jobs.ts`). 7F Task 10: the plugin layer bound to
 * the handlers of the plugin host that registered `plugin.hook` with the job engine.
 */
export function startAgentReviews(d: AgentReviewsDeps): ReturnType<typeof startReviews> {
  const started = startReviews(d.control, { engine: registryEngine(d.projects), audit: d.audit, verdicts: journalReviewVerdicts(d.journal) });
  d.core.reviewLink.bind(reviewPort(started.reviews));
  started.reviews.workflow.bindWriters(liveWriters(d.core.store), recordedWriters(d.core.store));
  // A joiner whose open failed after its record ends outside the runtime: its root's end check (#367).
  d.core.credentials.bindEnded((s) => d.core.reviewLink.sessionEnded(s));
  // `review.merge`'s `PreMerge` reads its item through the workflow (7F Task 7).
  d.hooks.bindReviews(started.reviews.workflow);
  const hooks = reviewHooks({ engine: d.hooks.engine, sessions: d.core.store, ...(d.hooks.notices === undefined ? {} : { notices: d.hooks.notices }) });
  d.core.reviewLink.onBranchReady(hooks.branchReady);
  const autoMerge = { store: d.core.store, reviews: started.reviews, audit: d.audit, outcomes: d.core.outcomes, projects: registryProjects(d.projects), budgetSpent: (s: Session) => d.runtime.budgetOf(s).spent(), preMerge: hooks.preMerge, ...d.autoMerge };
  d.core.reviewLink.onBranchReady(hooks.afterMerge(autoMergeTrigger(autoMerge)));
  const creds = d.core.credentials.base.credentials;
  const pluginHooks = pluginHooksOf(d.jobs.kinds);
  if (pluginHooks !== undefined) d.hooks.bindPlugins(pluginHooks);
  const invoker = liveInvokers({ credential: (ref) => creds.lookup(ref)?.principal });
  d.jobs.onDone(jobDoneHooks({ engine: d.hooks.engine, invoker }));
  d.renderHooks?.bind(d.hooks.engine, invoker);
  return started;
}
