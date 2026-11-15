// Provider permission requests (sub-project 7B Task 5, Decision 13; spec §7.4): what the runtime
// answers when a harness asks before running one of its own tools (Claude Code's `can_use_tool`,
// Codex's `requestApproval`; 7D and 7E map their protocols onto `decideProviderRequest`).
//
// - **Names.** A request is named `tool:<Tool>` and, when its input reads as text,
//   `tool:<Tool>(<text>)` (a shell command, a URL, a path, a query; else the input's canonical
//   JSON), so a rule `ask "tool:WebFetch"` or `ask "tool:Bash(curl *)"` in the same rule store
//   (every layer, `rules.ts`) marks it. Both names are evaluated and the strictest wins.
// - **Order.** A `deny` rule denies; then **what the mode forbids** is denied: in `plan` a write
//   (a file tool that writes: `WRITE_TOOLS`) whose path is outside `workspace/<session>/` (a
//   relative path is the workspace's; a write tool naming no path is outside); then an `ask`
//   rule routes the request to a person (a `provider` approval, `provider-requests.ts`); else
//   **allow**: what the sandbox contains (file tools inside the workspace, reads, shell commands:
//   7C's sandbox is the bound, not this check).
// - **Length.** A name holds the input's whole text (the glob matcher is linear: no padding can
//   push a command past a `*…*` rule). An input whose text passes `TOOL_TEXT_MAX` (1 MiB) is
//   not matched at all and is never allowed: denied when a `deny` rule names the tool (its
//   pattern before `(` matches `tool:<Tool>`), else asked (the `ask` rule that names the tool,
//   else the server's `tool.oversized`).
// - **The shell's two names** (7D Decision 21): Claude Code's `Bash` and Finisher's brokered
//   `mcp__finisher__shell` are one shell, so a request of either is evaluated under both tool
//   names: a rule written for `tool:Bash(...)` holds for the brokered shell and the reverse.
// - **While the `agent` profile is not enforced** (owner Q3a, 2026-11-12; the request's
//   `unconfined`: its session sandbox runs `direct`, or under a launcher that confines nothing;
//   `"cli"` when only the CLI process starts `direct`, owner question O5, and then only the
//   write check below applies, since Finisher's shell is still confined),
//   a managed-layer rule applies: a write tool's path outside `workspace/<session>/` is denied in
//   every mode (as `plan` denies it always), and a shell command is asked (`UNCONFINED_SHELL_RULE`,
//   layer `managed`: no remembered allow lifts it), so a person sees every shell command until
//   the sandbox is on. With no sandbox to stop a link, the write's path is resolved as the kernel
//   would (`realTarget`: every existing component's links followed, `..` after them, the
//   workspace's own real path; on macOS and Windows compared case-folded) and **denied when it
//   cannot be resolved** (a loop, a dangling link, `..` past a missing component, no workspace).
//   A link swapped after the decision (a TOCTOU race) is outside what an unconfined host can stop:
//   that limit is why Q3a asks for every shell command while the profile is off. A `deny` rule still denies first. Once the profile is enforced the
//   normal order above applies.
// - **The CLI's own home** (spec §7.4 as amended 2026-11-14, plan 7D Task 19; the request's
//   `cliHome`, `cli-home.ts`): the CLI process may read and write its home, so the OS sandbox no
//   longer stops a CLI file tool there. A file tool (`CLI_HOME_TOOLS`) whose path lies in the
//   home is denied in every mode, as the managed rule `cliHome` that no allow rule or remembered
//   allow lifts, right after a `deny` rule. The path's text is checked first (`resolve` against
//   the workspace, nothing touched), then its target as the kernel would resolve it
//   (`realTarget`: `lstat`/`realpath` only), against the home's roots as written and as
//   resolved once per instance; an unresolvable target is denied. Exceptions: reads under
//   Claude Code's `skills/`, `plugins/` and `projects/<this session's encoded workspace>/`,
//   writes under that folder's `memory/` only. Glob's pattern counts as a path up to its first
//   wildcard (a relative one against its `path`, else the workspace), Grep's when absolute. A
//   leading `~` is expanded against the CLI process's `HOME` first, as the CLI expands it
//   (`expandHome`), for this rule and for the write checks of `plan` and Q3a; with no CLI home
//   known such a path counts as outside the workspace. **Each path is checked twice** (review
//   7D-2 K2): as written, and as the CLI opens it (`cliOpened`: 2.1.321's path helper trims it,
//   expands `~`, turns Windows' `/c/…` into `C:\…` and resolves it textually against the
//   workspace's real path, `..` before any link; Read/Edit/Write get that rewrite only up to
//   4096 characters, Glob and Grep never), each by its text and by `realTarget` (up to
//   `PATH_MAX`); the write checks hold both spellings to the workspace and deny one past
//   `PATH_MAX`. **A Glob or Grep is denied when a root of the home lies under the folder it
//   searches** (K1: `rg --hidden` would read the home from `~`, `/` or a `..` chain).
//   **What remains:** a link swapped between the decision and the CLI's open (a TOCTOU race).
//   Under `unconfined: "cli"` (O5) shell commands are no longer all asked, so the agent's
//   confined shell may plant or swap a workspace link unasked; the CLI's file tools then open it
//   unconfined. The race is narrow (Finisher's shell has no `readOnlyHint`, so the CLI runs it
//   serially, and the launcher kills its descendants when the command ends), and a person still
//   sees the file tool's own request where a rule asks (spec §8.6.4).
// - A layer that cannot be read denies (its synthetic `deny **`, `trust.ts`), so a broken file
//   never opens a tool.
import { lstatSync, realpathSync } from "node:fs";
import { dirname, isAbsolute, join, parse, posix, relative, resolve, win32 } from "node:path";
import type { FinError, Harness, Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import { canonicalJson } from "./approvals.ts";
import { type CliHomeRule, expandHome, namesHome } from "./cli-home.ts";
import { globMatch } from "./glob.ts";
import { type Layer, NOTHING_RESOLVED, type RuleSource, RuleSet } from "./rules.ts";

/** The file tools that write (Claude Code's, Codex's patch, the built-in loop's). */
export const WRITE_TOOLS: ReadonlySet<string> = new Set(["Write", "Edit", "MultiEdit", "NotebookEdit", "apply_patch", "workspace_write"]);
/** The shell's names (7D Decision 21): the CLI's own and Finisher's brokered one. */
export const SHELL_TOOLS: readonly string[] = ["Bash", "mcp__finisher__shell"];
/**
 * The shell tools a harness's own CLI runs commands with, by its tool name, whose commands
 * `cli/attribution.ts` matches (inferred attribution): Claude Code's `Bash`; Codex's `shell`
 * (7E Decision 9: Finisher's dynamic tool, attributed exactly, so only the Owner question 2(b)
 * fallback would infer through it). Other harnesses run no CLI shell.
 */
export function shellToolsOf(harness: Harness): ReadonlySet<string> {
  return CLI_SHELL_TOOLS[harness] ?? NO_TOOLS;
}
const CLI_SHELL_TOOLS: Partial<Record<Harness, ReadonlySet<string>>> = { claudeCode: new Set(["Bash"]), codex: new Set(["shell"]) };
const NO_TOOLS: ReadonlySet<string> = new Set();
/** The CLI file tools the `cliHome` rule governs (module docs; Codex's `apply_patch` joins in 7E Task 11). */
export const CLI_HOME_TOOLS: ReadonlySet<string> = new Set(["Read", "Glob", "Grep", "Edit", "Write", "MultiEdit", "NotebookEdit"]);
/** Of `CLI_HOME_TOOLS`, those that only read. */
const CLI_HOME_READS: ReadonlySet<string> = new Set(["Read", "Glob", "Grep"]);
/** The longest path the kernels resolve (Linux's `PATH_MAX`; macOS and Windows allow less). */
const PATH_MAX = 4096;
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
}

/** A decision and why: the rule and layer that decided, or the mode. */
export interface Explained {
  readonly decision: "allow" | "deny" | "ask";
  readonly reason: "rule" | "mode" | "unconfined" | "sandbox" | "size" | "cliHome";
  readonly rule?: string;
  readonly layer?: Layer;
  /** The name the rules decided on (`tool:<Tool>…`), for a card. */
  readonly command: string;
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

/** The tool names a request of `tool` is evaluated under: both of the shell's, else its own. */
const aliasesOf = (tool: string): readonly string[] => (SHELL_TOOLS.includes(tool) ? [tool, ...SHELL_TOOLS.filter((t) => t !== tool)] : [tool]);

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

/**
 * `path` (absolute, or relative to `workspace`) resolved as the kernel resolves it (module docs),
 * or null when it cannot be: links of every existing component followed in order, `..` taken
 * after them, components past the deepest existing one kept as written (`..` among them: null).
 */
export function realTarget(workspace: string, path: string): string | null {
  try {
    const root = isAbsolute(path) ? parse(path).root : "";
    let cur = realpathSync.native(root === "" ? workspace : root);
    let missing = false;
    // `\` separates only on Windows (on POSIX it is a file name's character).
    for (const c of path.slice(root.length).split(process.platform === "win32" ? /[\\/]+/ : /\/+/)) {
      if (c === "" || c === ".") continue;
      if (c === "..") {
        if (missing) return null;
        cur = dirname(cur);
        continue;
      }
      const next = join(cur, c);
      if (missing) {
        cur = next;
        continue;
      }
      let link: boolean;
      try {
        link = lstatSync(next).isSymbolicLink();
      } catch (e) {
        if ((e as { code?: unknown }).code !== "ENOENT") return null;
        missing = true;
        cur = next;
        continue;
      }
      // A link's target, wholly resolved; a dangling or looping one throws (null).
      cur = link ? realpathSync.native(next) : next;
    }
    return cur;
  } catch {
    return null;
  }
}

/** Case-folded on macOS and Windows, and in one Unicode form on macOS (APFS opens either). */
const folder = (platform: NodeJS.Platform) =>
  platform === "darwin" ? (x: string) => x.normalize("NFC").toLowerCase() : platform === "win32" ? (x: string) => x.toLowerCase() : (x: string) => x;

/** Whether `path` really lies inside `workspace` (`realTarget`; case-folded on macOS and Windows); false when unresolvable. */
export function insideWorkspaceReal(workspace: string, path: string, platform: NodeJS.Platform = process.platform): boolean {
  const target = realTarget(workspace, path);
  let ws: string;
  try {
    ws = realpathSync.native(workspace);
  } catch {
    return false;
  }
  if (target === null) return false;
  const fold = folder(platform);
  return insideWorkspace(fold(ws), fold(target));
}

/** `p` is `dir` or inside it, both absolute (case-folded on macOS and Windows). */
function under(p: string, dir: string, platform: NodeJS.Platform): boolean {
  const fold = folder(platform);
  return insideWorkspace(fold(dir), fold(p));
}

/** `p`'s real path, else `p` (a workspace that cannot be resolved is compared as written). */
function realOr(p: string): string {
  try {
    return realpathSync.native(p);
  } catch {
    return p;
  }
}

/**
 * `p` as Claude Code 2.1.321 opens it (its path helper, review 7D-2 K2): trimmed, a leading `~`
 * expanded against the CLI process's `home` (`undefined`, unknown: the path names no place
 * Finisher can check), Windows' `/c/…` as `C:\…`, then resolved **textually** against the
 * workspace's real path (`..` taken before any link, as the CLI takes it). `$HOME`, `~user` and
 * `%USERPROFILE%` are not expanded, as by the CLI.
 */
export function cliOpened(p: string, wsReal: string, home: string | undefined, platform: NodeJS.Platform = process.platform): string | undefined {
  const t = p.trim();
  if (home === undefined && namesHome(t, platform)) return undefined;
  let x = home === undefined ? t : expandHome(t, home, platform);
  const drive = platform === "win32" ? /^\/([A-Za-z])(\/|$)/.exec(x) : null;
  if (drive !== null) x = `${drive[1]!.toUpperCase()}:\\${x.slice(drive[0].length)}`;
  return (platform === "win32" ? win32 : posix).resolve(wsReal, x);
}

/**
 * The paths a CLI file tool's input names (module docs), as written: its path fields, and
 * Glob's `pattern` (`~` expanded; relative to its `path`) or Grep's absolute one up to its
 * first wildcard.
 */
function toolPaths(tool: string, input: unknown, home: string, platform: NodeJS.Platform): string[] {
  const out = PATH_FIELDS.map((k) => field(input, k)).filter((v): v is string => typeof v === "string" && v !== "");
  const raw = field(input, "pattern");
  // Grep's pattern is a regular expression: only an absolute one is taken as a path.
  const pattern = typeof raw !== "string" ? undefined : tool === "Glob" ? expandHome(raw.trim(), home, platform) : raw;
  if (pattern !== undefined && (tool === "Glob" || (tool === "Grep" && isAbsolute(pattern)))) {
    const cut = pattern.search(/[*?[{]/);
    const prefix = cut < 0 ? pattern : dirname(`${pattern.slice(0, cut)}x`);
    // A relative pattern is the search folder's (its `path`, else the workspace's).
    out.push(isAbsolute(prefix) || tool === "Grep" ? prefix : join(out[0] ?? ".", prefix));
  }
  return out;
}

/**
 * Whether a `CLI_HOME_TOOLS` request reaches the CLI's home outside its exceptions (module docs):
 * each path as written (`~` expanded) and as the CLI opens it (`cliOpened`), by its text, then
 * by its resolved target (an unresolvable one counts as inside); a Glob or Grep also when a
 * root of the home lies under the folder it searches (review 7D-2 K1: `rg --hidden` reads it).
 */
export function inCliHome(rule: CliHomeRule, workspace: string, tool: string, input: unknown, platform: NodeJS.Platform = process.platform): boolean {
  const allowed = CLI_HOME_READS.has(tool) ? [...rule.read, ...rule.write] : rule.write;
  const search = tool === "Glob" || tool === "Grep";
  const blocked = (p: string) =>
    (rule.roots.some((r) => under(p, r, platform)) && !allowed.some((a) => under(p, a, platform))) || (search && rule.roots.some((r) => under(r, p, platform)));
  const wsReal = realOr(workspace);
  for (const raw of toolPaths(tool, input, rule.home, platform)) {
    const opened = cliOpened(raw, wsReal, rule.home, platform)!;
    for (const p of [resolve(workspace, expandHome(raw, rule.home, platform)), opened]) {
      if (blocked(p)) return true;
      // A path past `PATH_MAX` reaches no file (the kernel refuses it, `ENAMETOOLONG`): its text
      // alone is checked, and resolving it (one `lstat` a component) is never attempted. The CLI
      // opens `opened` (trimmed, `./` and `..` taken), so a padded path is resolved by it.
      if (p.length > PATH_MAX) continue;
      const real = realTarget(workspace, p);
      if (real === null || blocked(real)) return true;
    }
  }
  return false;
}

export interface PermissionsDeps {
  readonly rules: RuleSource;
  /** The OS whose file system the paths are on (case folding); default this process's. */
  readonly platform?: NodeJS.Platform;
  /** The folder of a project (its session's workspace is `workspace/<sessionId>/` in it). */
  readonly dirOf: (projectId: string) => string | undefined;
}

export interface ProviderPermissions {
  /** The decision on one request (plan 7B's frozen interface). */
  decideProviderRequest(s: Session, req: ProviderRequest): Effect.Effect<ProviderDecision, FinError>;
  /** The same, with the rule, layer or mode that decided. */
  explain(s: Session, req: ProviderRequest): Effect.Effect<Explained, FinError>;
}

/** Decides provider requests over the session's rule layers and mode (module docs). */
export function providerPermissions(d: PermissionsDeps): ProviderPermissions {
  const explain = (s: Session, req: ProviderRequest) =>
    Effect.gen(function* () {
      const layered = yield* Effect.try({ try: () => d.rules.layers({ session: s }), catch: (e) => finError("INTERNAL", `command rules cannot be read: ${String(e)}`) });
      const text = textOf(req.input);
      const big = text.length > TOOL_TEXT_MAX;
      const names = namesOf(req.tool, big ? "" : text);
      const o = new RuleSet(big ? naming(layered.rules, req.tool) : layered.rules).decide(names, s, NOTHING_RESOLVED);
      const command = o.command ?? names[0]!;
      if (o.effect === "deny") return { decision: "deny", reason: "rule", rule: o.rule.id, layer: o.layer, command } satisfies Explained;
      if (req.cliHome !== undefined && CLI_HOME_TOOLS.has(req.tool)) {
        const dir = d.dirOf(s.projectId);
        const ws = dir === undefined ? parse(process.cwd()).root : join(dir, "workspace", s.id);
        if (inCliHome(req.cliHome, ws, req.tool, req.input, d.platform)) return { decision: "deny", reason: "cliHome", rule: CLI_HOME_RULE, layer: "managed", command } satisfies Explained;
      }
      // A textual check (7C's sandbox is the real bound): it does not resolve symlinks inside the
      // workspace (a link there to a file outside passes), and compares paths with the case they
      // are given (on a case-insensitive file system `Workspace/S1` names the same folder and is
      // refused; a differently cased path into another folder could pass).
      // The CLI process unconfined (either way) holds its file tools' writes to the workspace;
      // a shell command is asked only where Finisher's shell is unconfined too.
      const unconfined = req.unconfined === true || req.unconfined === "cli";
      if ((s.mode === "plan" || unconfined) && WRITE_TOOLS.has(req.tool)) {
        const dir = d.dirOf(s.projectId);
        const written = PATH_FIELDS.map((k) => field(req.input, k)).find((v): v is string => typeof v === "string" && v !== "");
        // A leading `~` is the CLI process's home, never a folder of the workspace (module docs).
        const platform = d.platform ?? process.platform;
        const path = written === undefined ? undefined : req.cliHome !== undefined ? expandHome(written, req.cliHome.home, platform) : namesHome(written, platform) ? undefined : written;
        const ws = dir === undefined ? undefined : join(dir, "workspace", s.id);
        const wsReal = ws === undefined ? undefined : realOr(ws);
        // As written and as the CLI opens it (`cliOpened`), each inside; past `PATH_MAX` denied.
        const opened = written === undefined || wsReal === undefined ? undefined : cliOpened(written, wsReal, req.cliHome?.home, platform);
        // Unconfined, nothing else stops a link: the real path decides (module docs).
        const within = (root: string, p: string) => p.length <= PATH_MAX && (unconfined ? insideWorkspaceReal(root, p, d.platform) : insideWorkspace(root, p));
        const inside = ws !== undefined && wsReal !== undefined && path !== undefined && opened !== undefined && within(ws, path) && within(wsReal, opened);
        if (!inside) return { decision: "deny", reason: s.mode === "plan" ? "mode" : "unconfined", command } satisfies Explained;
      }
      if (o.effect === "ask") return { decision: "ask", reason: "rule", rule: o.rule.id, layer: o.layer, command } satisfies Explained;
      if (big) return { decision: "ask", reason: "size", rule: OVERSIZED_RULE, layer: "managed", command } satisfies Explained;
      if (req.unconfined === true && SHELL_TOOLS.includes(req.tool)) return { decision: "ask", reason: "unconfined", rule: UNCONFINED_SHELL_RULE, layer: "managed", command } satisfies Explained;
      return { decision: "allow", reason: "sandbox", command } satisfies Explained;
    });
  return {
    explain,
    decideProviderRequest: (s, req) => Effect.map(explain(s, req), (e): ProviderDecision => (e.decision === "ask" ? { ask: e.rule! } : e.decision)),
  };
}
