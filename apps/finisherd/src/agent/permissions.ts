// Provider permission requests (sub-project 7B Task 5, Decision 13; spec §7.4): what the runtime
// answers when a harness asks before running one of its own tools (Claude Code's `can_use_tool`,
// Codex's `requestApproval`; 7D and 7E map their protocols onto `decideProviderRequest`).
//
// - **Names.** A request is named `tool:<Tool>` and, when its input reads as text,
//   `tool:<Tool>(<text>)` (a shell command, a URL, a path, a query; else the input's canonical
//   JSON), so a rule `ask "tool:WebFetch"` or `ask "tool:Bash(curl *)"` in the same rule store
//   (every layer, `rules.ts`) marks it. Both names are evaluated and the strictest wins.
// - **File tools' path rules** (readiness audit AGENT-5, spec §7.4 "User path rules"): a `deny`
//   or `ask` rule on a file tool's path is also matched on the normalised path, by every
//   spelling, case-folded where the file system folds, a search by its root (`path-rules.ts`).
//   Shell-text rules stay text, a best effort.
// - **Order.** A `deny` rule denies; then **what the mode forbids** is denied: in `plan` a write
//   (a file tool that writes: `WRITE_TOOLS`) whose path is outside `workspace/<session>/` (a
//   relative path is the workspace's; a write tool naming no path is outside); then an `ask`
//   rule routes the request to a person (a `provider` approval, `provider-requests.ts`); else
//   **allow**: what the sandbox contains (file tools inside the workspace, reads, shell commands:
//   7C's sandbox is the bound, not this check).
// - **Length.** A name holds the input's whole text (the glob matcher is linear: no padding can
//   push a command past a `*…*` rule). An input whose text passes `TOOL_TEXT_MAX` (1 MiB) is
//   not matched by its text and is never allowed: denied when a `deny` rule names the tool (its
//   pattern before `(` matches `tool:<Tool>`), else asked (the `ask` rule that names the tool,
//   else the server's `tool.oversized`). **A stated limit** (#289): a path rule naming the tool
//   itself (`tool:apply_patch(~/.ssh/**)`) is one of those rules too, so it decides an oversized
//   input by the tool's name, not by its paths (it fails closed: such a rule's argument may match
//   the text, as Grep's query or a patch's diffs do). A family spelling that does not name the
//   tool (`tool:Write(…)` for `apply_patch`) is matched by the input's paths (`path-rules.ts`
//   "The cap").
// - **The shell's names** (plan 7D/7E auto modes AM-7; 7D Task 20, Gitea #175): Claude Code's
//   `Bash` and Codex's own `shell` are one shell for the rules, so a request of either is
//   evaluated under both tool names: a rule written for `tool:Bash(...)` holds for Codex's
//   commands and a `tool:shell(...)` rule for Claude Code's (Finisher's brokered
//   `mcp__finisher__shell` is gone since 7D Task 20). A remembered allow still lifts only the
//   request's own most specific name (`harnessLift`), never a crossed alias.
// - **A CLI harness's request no rule decided asks** (plan 7D/7E auto modes AM-2; owner,
//   2026-11-18, Q2(a)): where the order below ends in "allow", a request whose `finalAsk` is set
//   (the runtime sets it for the harnesses of `HARNESS_POLICY`, `provider-requests.ts`) asks a
//   person under `harness.ask`, which only a proven remembered allow of exactly its most specific
//   name, applying to the session's project (or session), lifts (`rules.ts` `harnessLift`: an
//   exact lookup, never a glob match, review B-1; a name no rule can hold, `exactlyRememberable`,
//   asks at once). A plain `allow` rule never does. A lifted request is recorded `reason:
//   "remembered"` with the remembered rule. The built-in agent and `fake` keep "no match → allow".
// - **Remembered allows lift asks here too** (7B Decision 12, wired by AM-0): the rule layers'
//   `lifts` are passed to the rule set and to the path rules, so a person's remembered allow of
//   exactly a request's name lifts a matching user, project, local or role `ask tool:*` rule
//   (never a managed one, never a `deny`), a path rule's ask included (`path-rules.ts`). A bare
//   `ask tool:X` rule's card names the request's most specific name, never the bare tool (which
//   is never remembered); a remembered allow of that name lifts it for that request only.
// - **A file tool's names are its resolved paths** (review B-1 of 87d6dc149): for a read or a
//   write of one path and `apply_patch`, every ask's card (a bare, text or path rule's, and
//   `harness.ask`'s) names a target as the kernel resolves it (`path-rules.ts` `RequestPaths`),
//   and only remembered allows of every target's resolved name lift it, never the request's
//   text: retargeting a link never carries a lift to another file. A path that does not
//   normalise, or whose `..` walk reaches another file, a search (Glob, Grep, LS,
//   `workspace_list`), more than 16 targets and an oversized input are never lifted, and their
//   cards say `remember: false` (`Explained.remember`; `path-rules.ts` "Lifts" and "Cost": the
//   targets are resolved once, only when an ask needs them). A target of the session's project
//   is also named by its portable name (`portable-names.ts`, #687 P1): a portable remembered allow
//   lifts by it, and an ask's card carries its target's (`Explained.portable`), so `project` can
//   remember it.
// - **While the `agent` profile is not enforced** (owner Q3a, 2026-11-12; the request's
//   `unconfined`: its session sandbox runs `direct`, or under a launcher that confines nothing;
//   `"cli"` when only the CLI process starts `direct`, owner question O5, and then only the
//   write check below applies; for a CLI's own shell (`nativeShell`: Claude Code's `Bash`,
//   Codex's `shell`, the only shells since 7D Task 20) the shell is the CLI's child, so `"cli"`
//   reads as unconfined (AM-7), and its
//   request asks under the managed rule before any other ask, since nothing could lift it),
//   a managed-layer rule applies: a write tool's path outside `workspace/<session>/` is denied in
//   every mode (as `plan` denies it always), and a shell command is asked (`UNCONFINED_SHELL_RULE`,
//   layer `managed`: no remembered allow lifts it), so a person sees every shell command until
//   the sandbox is on. The write's path is taken as the CLI opens it (`cli-paths.ts`
//   `insideAsOpened`: 2.1.321's own normalisation, then, with no sandbox to stop a link, its
//   kernel path too) and **denied when it does not normalise** (a NUL, past `PATH_MAX`, `~` with
//   no CLI home known, a spelling that looks like the home, a loop, a dangling link). A link
//   swapped after the decision (a TOCTOU race) is outside what an unconfined host can stop:
//   that limit is why Q3a asks for every shell command while the profile is off. A `deny` rule
//   still denies first. Once the profile is enforced the
//   normal order above applies.
// - **The CLI's own home** (spec §7.4 as amended 2026-11-14, plan 7D Task 19; the request's
//   `cliHome`, `cli-home.ts`): the CLI process may read and write its home, so the OS sandbox no
//   longer stops a CLI file tool there (final owner decision 2026-11-15, two layers: confined, the
//   OS bounds everything else and this check is the home's; unconfined, it is the only bound,
//   `ruleFor`). A file tool (`CLI_HOME_TOOLS`) reaching the home is
//   denied in every mode, as the managed rule `cliHome` that no allow rule or remembered allow
//   lifts, right after a `deny` rule. One function decides it for every tool and field
//   (`cli-paths.ts` `cliHomeDenied`, whose module docs give the design): each path normalised
//   exactly as 2.1.321 does, then resolved as the kernel will; containment both ways (a target
//   inside the home, a search root above it); the exceptions (`skills/`, `plugins/` and
//   `projects/<encoded workspace>/` read, its `memory/` written) applied after resolution;
//   whatever does not normalise denied. The race that remains (a link swapped after the
//   decision) is there too.
// - **The workspace** (#374, `session-workspace.ts`): the path rules, the guard and the write
//   check judge against the workspace captured when the session sandbox opened
//   (`ProviderRequest.workspace`: the real path the CLI runs in, plus its configured spelling),
//   never a realpath taken per request, so a `<project>/workspace` link retargeted mid-session
//   moves none of them. A request with no sandbox resolves `workspace/<session>/` per request.
// - **Off the event loop** (#288, `path-worker.ts`): the CLI-home guard, its `inventoryWritable`
//   folder and the write check above resolve paths synchronously, so they run as one job in the
//   path worker, a thread with a 1 s deadline (`GUARD_DEADLINE_MS`): past it, or with the worker
//   failed or `STUCK_MAX` workers stuck, the guard denies `cliHome.unresolvable` and the write is
//   outside. A test's injected `PathEnv` runs the same job in-process.
// - A layer that cannot be read denies (its synthetic `deny **`, `trust.ts`), so a broken file
//   never opens a tool.
import { homedir } from "node:os";
import { isAbsolute, relative, resolve } from "node:path";
import type { FinError, Harness, Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import { canonicalJson } from "./approvals/index.ts";
import { type CliHomeRule, ruleFor } from "./cli-home-rule.ts";
import { envOf, type PathEnv } from "./cli-kernel.ts";
import { patchPaths } from "./cli-paths.ts";
import { globMatch } from "./glob.ts";
import { guardJob, LATE, type PathAnswer, type PathJob, writeJob } from "./path-job.ts";
import type { Decided, Late } from "./path-identity.ts";
import { pathRuleHit, RequestPaths } from "./path-rules.ts";
import { pathWorker, type PathWorker } from "./path-worker.ts";
import { exactlyRememberable } from "./remember.ts";
import type { SessionWorkspace } from "./session-workspace.ts";
import { SHELL_TOOLS } from "./shell-tools.ts";
import { HARNESS_ASK_RULE, harnessLift, type Layer, NOTHING_RESOLVED, type RuleSource, RuleSet } from "./rules.ts";

/** The file tools that write (Claude Code's, Codex's patch, the built-in loop's). */
export const WRITE_TOOLS: ReadonlySet<string> = new Set(["Write", "Edit", "MultiEdit", "NotebookEdit", "apply_patch", "workspace_write"]);
export { SHELL_TOOLS } from "./shell-tools.ts";
/**
 * The shell tools a harness's own CLI runs commands with, by its tool name, whose commands
 * `cli/attribution.ts` matches (inferred attribution): Claude Code's `Bash`; Codex's own `shell`
 * (owner decision 2026-11-16, D2b: Finisher's dynamic `shell` is gone, Codex's commands are its
 * own and attributed by inference, plan 7E Task 12N). Other harnesses run no CLI shell.
 */
export function shellToolsOf(harness: Harness): ReadonlySet<string> {
  return CLI_SHELL_TOOLS[harness] ?? NO_TOOLS;
}
const CLI_SHELL_TOOLS: Partial<Record<Harness, ReadonlySet<string>>> = { claudeCode: new Set(["Bash"]), codex: new Set(["shell"]) };
const NO_TOOLS: ReadonlySet<string> = new Set();
/** The CLI file tools the `cliHome` rule governs (module docs), Codex's `apply_patch` among them (#479, 7E Task 11). */
export const CLI_HOME_TOOLS: ReadonlySet<string> = new Set(["Read", "Glob", "Grep", "LS", "Edit", "Write", "MultiEdit", "NotebookEdit", "WebFetch", "apply_patch"]);
/** The managed rule a CLI file tool in the CLI's home is denied under (module docs). */
export const CLI_HOME_RULE = "cliHome";

/** The managed rule a shell command asks under while the `agent` profile is not enforced (module docs). */
export const UNCONFINED_SHELL_RULE = "sandbox.notEnforced";
/** The input fields that hold a request's text, in order. */
const TEXT_FIELDS = ["command", "url", "file_path", "notebook_path", "path", "pattern", "query", "prompt"] as const;
/** The input fields that name the file a write tool writes. */
const PATH_FIELDS = ["file_path", "notebook_path", "path"] as const;
/** The most text of an input that is matched (characters); past it, module docs. */
export const TOOL_TEXT_MAX = 1024 * 1024;
/** The rule an oversized input with no `ask` rule of its own asks under (module docs). */
export const OVERSIZED_RULE = "tool.oversized";

export type ProviderDecision = "allow" | "deny" | { readonly ask: string };

/**
 * One provider request: its tool, input, and what of its session the `agent` profile does not
 * confine (module docs): `true` nothing, `"cli"` the CLI process alone (owner question O5).
 */
export interface ProviderRequest {
  readonly tool: string;
  readonly input: unknown;
  readonly unconfined?: boolean | "cli";
  /** The instance's CLI home (`cli-home.ts`): a file tool's path in it is denied (module docs). */
  readonly cliHome?: CliHomeRule;
  /**
   * The session's workspace captured at sandbox open (`session-workspace.ts`, #374): the path
   * rules, the guard and the write check judge against it. Absent (no sandbox): the project's
   * `workspace/<session>/`, resolved per request.
   */
  readonly workspace?: SessionWorkspace;
  /** A CLI harness's request: no match asks under `harness.ask` (module docs; set by the runtime). */
  readonly finalAsk?: boolean;
  /** The CLI's own shell (`shellToolsOf`): `unconfined: "cli"` reads as unconfined (module docs; set by the runtime). */
  readonly nativeShell?: boolean;
  /** Take what each target resolved to as the rules spell it (`Explained.opened`; the built-in workspace tools). */
  readonly bind?: boolean;
}

/** A decision and why: the rule and layer that decided, or the mode. */
export interface Explained {
  readonly decision: "allow" | "deny" | "ask";
  readonly reason: "rule" | "mode" | "unconfined" | "sandbox" | "size" | "cliHome" | "harness" | "remembered";
  readonly rule?: string;
  readonly layer?: Layer;
  /** The name the rules decided on (`tool:<Tool>…`), for a card. */
  readonly command: string;
  /** `cliHome.inventoryWritable`: the CLI-home folder that reaches where a session can write (review 7D codexo-13). */
  readonly folder?: string;
  /** An ask no remembered allow can lift (a search, a path that does not normalise or walks elsewhere): its card offers no remember. */
  readonly remember?: false;
  /** An ask's card target by its portable name (`portable-names.ts`, #687 P1): `remember` at `project` writes it. */
  readonly portable?: string;
  /** What the decision resolved each target to, for a request that binds (`RequestPaths.opened`): the built-in tools open exactly that. */
  readonly opened?: readonly Decided[];
  /** An ask's workspace real path, as the decision's path job resolved it (`RequestPaths.workspace`): a built-in card names its path relative to it. */
  readonly workspace?: string;
  /**
   * What did not answer in time, when the decision failed closed for it: a deny so caused is the
   * retryable `decisionLate` (first decision or one taken again after a card, `builtin/workspace-rules.ts`,
   * `provider-requests.ts`); never on a deny a rule or check gave on its own.
   */
  readonly late?: Late;
}

/** What one decision learnt beside its answer (`Explained.opened`, `late`); `certain`: a deny that waited on nothing. */
interface Facts {
  paths?: RequestPaths;
  late?: Late;
  certain?: boolean;
}

const field = (input: unknown, key: string): unknown => (input !== null && typeof input === "object" && !Array.isArray(input) ? (input as Record<string, unknown>)[key] : undefined);

/** The text of a request's input (module docs), whole. */
function textOf(input: unknown): string {
  if (typeof input === "string") return input;
  for (const k of TEXT_FIELDS) {
    const v = field(input, k);
    if (typeof v === "string") return v;
  }
  return input === undefined || input === null ? "" : canonicalJson(input);
}

/** The shell names rules are written under (module docs): every shell request is evaluated under both. */
const SHELL_RULE_NAMES: readonly string[] = SHELL_TOOLS;
/** The tool names a request of `tool` is evaluated under: its own, then the shell's rule names (module docs), else its own. */
const aliasesOf = (tool: string): readonly string[] => (SHELL_TOOLS.includes(tool) ? [tool, ...SHELL_RULE_NAMES.filter((t) => t !== tool)] : [tool]);

/** Every name a request is evaluated under (module docs), the plain tool name first. */
export function toolNames(tool: string, input: unknown): string[] {
  return namesOf(tool, textOf(input));
}

const namesOf = (tool: string, text: string): string[] => aliasesOf(tool).flatMap((t) => (text === "" ? [`tool:${t}`] : [`tool:${t}`, `tool:${t}(${text})`]));

/** Whether rule pattern `command` names `tool` at all: its part before `(` matches `tool:<Tool>`. */
export function namesTool(command: string, tool: string): boolean {
  const open = command.indexOf("(");
  return globMatch(open < 0 ? command : command.slice(0, open), `tool:${tool}`) || globMatch(command, `tool:${tool}`);
}

/**
 * The rules an input past `TOOL_TEXT_MAX` is decided by (module docs): the deny and ask rules
 * that name the tool, as rules of its plain name (`RuleSet` keeps their scope).
 */
function naming(rules: readonly Rule[], tool: string): Rule[] {
  const names = aliasesOf(tool);
  return rules.filter((r) => (r.effect === "deny" || r.effect === "ask") && names.some((t) => namesTool(r.command, t))).map((r) => ({ ...r, command: `tool:${tool}` }));
}

/** Whether `path` (absolute, or relative to the workspace) lies inside `workspace`. */
export function insideWorkspace(workspace: string, path: string): boolean {
  const rel = relative(workspace, resolve(workspace, path));
  return rel === "" || (!rel.startsWith("..") && !isAbsolute(rel));
}
/** A request's most specific name (module docs): the last name of its own tool. */
const specificOf = (names: readonly string[]): string => {
  const own = names.filter((n) => n === names[0] || n.startsWith(`${names[0]}(`));
  return own[own.length - 1]!;
};

export interface PermissionsDeps {
  readonly rules: RuleSource;
  /** The OS whose file system the paths are on (case folding), or a test's file system; default this process's. */
  readonly platform?: NodeJS.Platform | PathEnv;
  /** The home a path rule's `~` names (`path-rules.ts`); default this process's. */
  readonly home?: string;
  /** The folder of a project (its session's workspace is `workspace/<sessionId>/` in it). */
  readonly dirOf: (projectId: string) => string | undefined;
  /** Runs the guard and the write check off the event loop (`path-worker.ts`); default this finisherd's. */
  readonly paths?: PathWorker;
}

export interface ProviderPermissions {
  /** The decision on one request (plan 7B's frozen interface). */
  decideProviderRequest(s: Session, req: ProviderRequest): Effect.Effect<ProviderDecision, FinError>;
  /** The same, with the rule, layer or mode that decided. */
  explain(s: Session, req: ProviderRequest): Effect.Effect<Explained, FinError>;
}

/** Decides provider requests over the session's rule layers and mode (module docs). */
export function providerPermissions(d: PermissionsDeps): ProviderPermissions {
  // The path worker loads now, so a first decision rarely waits for it (`path-worker.ts`); a test's
  // `PathEnv` runs its jobs in-process and needs none.
  if (typeof d.platform !== "object") void (d.paths ?? pathWorker()).prewarm();
  const decide = (s: Session, req: ProviderRequest, facts: Facts) =>
    Effect.gen(function* () {
      // The project's rule files read off the event loop first (#530 re-check, `rule-layers.ts`).
      const files = d.rules.prefetch === undefined ? undefined : yield* Effect.promise(() => d.rules.prefetch!({ session: s }));
      const layered = yield* Effect.try({ try: () => d.rules.layers({ session: s, ...(files === undefined ? {} : { files }) }), catch: (e) => finError("INTERNAL", `command rules cannot be read: ${String(e)}`) });
      const text = textOf(req.input);
      const big = text.length > TOOL_TEXT_MAX;
      const names = namesOf(req.tool, big ? "" : text);
      // Not read in time: denied, late (retryable), never decided without the project's rules.
      if (layered.late !== undefined) {
        facts.late = layered.late;
        return { decision: "deny", reason: "rule", rule: "project.unreadable", layer: "project", command: names[0]! } satisfies Explained;
      }
      const dirOfSession = d.dirOf(s.projectId);
      // The captured workspace, else its spelling, resolved per request (`session-workspace.ts`);
      // the fallback's project folder is looked up again where each check runs (after the waits),
      // joined as the session's platform joins (a test's virtual POSIX env on a Windows host, #546).
      const fallback = (dir = d.dirOf(s.projectId)) => (dir === undefined ? undefined : envOf(d.platform).path.join(dir, "workspace", s.id));
      const workspace = req.workspace ?? fallback(dirOfSession);
      const pathCtx = {
        workspace,
        home: d.home ?? homedir(),
        requestHome: req.cliHome?.home ?? d.home ?? homedir(),
        platform: d.platform ?? process.platform,
        writeTools: WRITE_TOOLS,
        ...(req.bind === true ? { bind: true } : {}),
        ...(dirOfSession === undefined ? {} : { project: dirOfSession }),
        text,
        ...(layered.lifts === undefined ? {} : { lifts: layered.lifts }),
        ...(layered.roots === undefined ? {} : { roots: layered.roots }),
        ...(d.paths === undefined ? {} : { worker: d.paths }),
      };
      // A file tool's cards and lifts name its targets' resolved paths (module docs), resolved once
      // and only when an ask needs them (`path-rules.ts` "Cost"): until then it is never lifted.
      const paths = new RequestPaths(req.tool, req.input, pathCtx, big);
      facts.paths = paths;
      const targets = Effect.tryPromise({ try: () => paths.targets(), catch: (e) => finError("INTERNAL", `file paths cannot be resolved: ${String(e)}`) });
      const specific = specificOf(names);
      // The lifts are the layers' own (a big input's renamed rules match no remembered allow).
      const set = new RuleSet(big ? naming(layered.rules, req.tool) : layered.rules, layered.lifts);
      let o = set.decide(names, s, NOTHING_RESOLVED, specific, paths.class === "text" ? undefined : null);
      const command = o.command ?? names[0]!;
      if (o.effect === "deny") {
        facts.certain = true;
        return { decision: "deny", reason: "rule", rule: o.rule.id, layer: o.layer, command } satisfies Explained;
      }
      // A file tool's path rules, matched on its normalised path (`path-rules.ts`, AGENT-5).
      const p = yield* Effect.tryPromise({
        try: () => pathRuleHit(layered.rules, s, req.tool, pathCtx, paths),
        catch: (e) => finError("INTERNAL", `path rules cannot be decided: ${String(e)}`),
      });
      facts.certain = p?.effect === "deny" && p.unsure !== true;
      if (p?.effect === "deny") return { decision: "deny", reason: "rule", rule: p.rule.id, layer: p.rule.layer, command: p.command } satisfies Explained;
      const unconfined = req.unconfined === true || req.unconfined === "cli";
      const guarded = req.cliHome !== undefined && CLI_HOME_TOOLS.has(req.tool);
      // The captured workspace, else its fallback with the project folder looked up again now,
      // after the path rules' wait (#374): a folder lost meanwhile denies both checks below.
      const judged = req.workspace ?? fallback();
      // An unknown workspace would judge the path against `/` and fail open (review 7D opt2 S3):
      // deny instead, since the CLI still resolves against its workspace.
      // A check's own deny (as the write check's below, when no worker ran): never late (#676 review).
      if (guarded && judged === undefined) {
        facts.certain = true;
        return { decision: "deny", reason: "cliHome", rule: `${CLI_HOME_RULE}.unresolvable`, layer: "managed", command } satisfies Explained;
      }
      // `plan`: the path as the CLI opens it (`insideAsOpened`), textually (7C's sandbox is the
      // real bound). Unconfined (either way, the CLI process holds its file tools' writes to the
      // workspace): its kernel path too, since nothing else stops a link. A shell command is
      // asked only where Finisher's shell is unconfined too.
      const writeChecked = (s.mode === "plan" || unconfined) && WRITE_TOOLS.has(req.tool);
      // Codex's `apply_patch` writes every path of its `changes` (each `path`, each `move_path`).
      const written = !writeChecked ? undefined : req.tool === "apply_patch" ? patchPaths(req.input, envOf(d.platform).platform) : [PATH_FIELDS.map((k) => field(req.input, k)).find((v) => v !== undefined && v !== null && v !== "")];
      const named = written !== undefined && written !== null && written.every((w) => w !== undefined && w !== null && w !== "");
      // Both checks in one job, off the event loop (`path-worker.ts`, #288): the guard first, then
      // the write check (never when the guard denies).
      let answer: PathAnswer = {};
      if (judged !== undefined && (guarded || named)) {
        // Two layers (owner 2026-11-15, spec §8.6.2): confined, the OS bounds the CLI process and the
        // guard is its home's alone; unconfined, the guard is the only bound and also refuses the
        // profile's deny-read list (`ruleFor`, spec §8.6.4 trade-off 9).
        const job: PathJob = {
          workspace: judged,
          platform: typeof d.platform === "string" ? d.platform : process.platform,
          ...(guarded ? { guard: guardJob(ruleFor(req.cliHome!, unconfined), req.tool, req.input) } : {}),
          ...(named ? { write: writeJob(written!, req.cliHome?.home, unconfined) } : {}),
        };
        // An interrupted decision (its turn ended) takes its job out of the queue (`signal`, #576 review).
        answer = yield* Effect.promise((signal) => (d.paths ?? pathWorker()).run(job, d.platform, signal));
        // A job past a bound is `LATE` itself (a failure is `DENIED`: its own deny, never late).
        if (answer === LATE) facts.late = { what: "pathWorker" };
        facts.certain = answer !== LATE;
      }
      if (guarded) {
        const verdict = answer.verdict ?? "unresolvable";
        if (verdict === "inventoryWritable") return { decision: "deny", reason: "cliHome", rule: `${CLI_HOME_RULE}.inventoryWritable`, layer: "managed", command, ...(answer.folder === undefined ? {} : { folder: answer.folder }) } satisfies Explained;
        if (verdict !== false) return { decision: "deny", reason: "cliHome", rule: verdict === "home" ? CLI_HOME_RULE : `${CLI_HOME_RULE}.${verdict}`, layer: "managed", command } satisfies Explained;
      }
      if (writeChecked && !(named && answer.inside === true)) {
        // Late only when the worker that judged it was (`LATE`); otherwise the check's own deny.
        facts.certain = answer !== LATE;
        return { decision: "deny", reason: s.mode === "plan" ? "mode" : "unconfined", command } satisfies Explained;
      }
      // A CLI's own shell is its child: under "cli" it is unconfined too (AM-7), and nothing lifts
      // its managed ask, so it is decided there before any other ask (AM-2).
      const shell = SHELL_TOOLS.includes(req.tool);
      if (shell && req.nativeShell === true && unconfined) return { decision: "ask", reason: "unconfined", rule: UNCONFINED_SHELL_RULE, layer: "managed", command } satisfies Explained;
      // An ask a remembered allow of the file tool's targets might lift: decided again with them.
      if (o.effect === "ask" && paths.class === "file") o = set.decide(names, s, NOTHING_RESOLVED, specific, yield* targets);
      const never = (x: { readonly remember?: false }) => (x.remember === false ? { remember: false as const } : {});
      if (o.effect === "ask") return { decision: "ask", reason: "rule", rule: o.rule.id, layer: o.layer, command: o.command ?? names[0]!, ...never(o) } satisfies Explained;
      if (p?.effect === "ask") return { decision: "ask", reason: "rule", rule: p.rule.id, layer: p.rule.layer, command: p.command, ...never(p) } satisfies Explained;
      if (big) return { decision: "ask", reason: "size", rule: OVERSIZED_RULE, layer: "managed", command } satisfies Explained;
      if (req.unconfined === true && shell) return { decision: "ask", reason: "unconfined", rule: UNCONFINED_SHELL_RULE, layer: "managed", command } satisfies Explained;
      if (req.finalAsk === true) {
        // A file tool's: every target's resolved name must be remembered (none when it is never
        // lifted: a search, a path that does not normalise or walks elsewhere); its card names the
        // first that is not.
        const files = yield* targets;
        const all: NonNullable<typeof files> = files === undefined ? [{ name: specific, liftable: true }] : (files ?? []);
        const lifted = all.map((t) => (t.liftable && (exactlyRememberable(t.name) || t.portable !== undefined) ? harnessLift(t.name, s, layered.rules, layered.lifts, t.portable) : undefined));
        const miss = lifted.findIndex((l) => l === undefined);
        const remember = all.length === 0 || all.some((t) => !t.liftable) ? { remember: false as const } : {};
        if (all.length === 0 || miss >= 0) return { decision: "ask", reason: "harness", rule: HARNESS_ASK_RULE, layer: "local", command: all[miss]?.name ?? specific, ...remember } satisfies Explained;
        return { decision: "allow", reason: "remembered", rule: lifted[0]!.id, layer: lifted[0]!.layer, command: all[0]!.name } satisfies Explained;
      }
      return { decision: "allow", reason: "sandbox", command } satisfies Explained;
    });
  // The decision, with what it resolved and whether it failed closed for want of time (`Explained`).
  const explain = (s: Session, req: ProviderRequest) =>
    Effect.gen(function* () {
      const facts: Facts = {};
      const x: Explained = yield* decide(s, req, facts);
      const opened = facts.paths?.opened();
      // A card's root (`builtin/workspace-rules.ts`): only an ask carries it.
      const workspace = x.decision === "ask" ? facts.paths?.workspace() : undefined;
      // A deny that waited on nothing late (a matching rule, a check answered in time) stands as it is.
      const late = x.decision === "deny" && facts.certain === true ? undefined : (facts.late ?? facts.paths?.late);
      // A file tool's rememberable ask: its card's target by its portable name, when it has one.
      const paths = facts.paths;
      const files = x.decision === "ask" && x.remember !== false && paths?.class === "file" ? yield* Effect.orElseSucceed(Effect.tryPromise(() => paths.targets()), () => null) : undefined;
      const portable = files?.find((t) => t.name === x.command)?.portable;
      return { ...x, ...(opened === undefined ? {} : { opened }), ...(workspace === undefined ? {} : { workspace }), ...(late === undefined ? {} : { late }), ...(portable === undefined ? {} : { portable }) } satisfies Explained;
    });
  return {
    explain,
    decideProviderRequest: (s, req) => Effect.map(explain(s, req), (e): ProviderDecision => (e.decision === "ask" ? { ask: e.rule! } : e.decision)),
  };
}
