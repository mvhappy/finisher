// User path rules on file tools, normalised (readiness audit AGENT-5, spec agent §7.4 "User path
// rules"). A `deny` or `ask` rule `tool:<Tool>(<path pattern>)` that names a file tool is matched
// against the path the tool will open, not only against the request's text (`permissions.ts`
// still matches that text too, so a rule never matches less than before):
//
// - **The request's path** is spelled as the CLI opens it and as the kernel resolves it
//   (`cli-paths.ts` `spell`, the CLI-home guard's normalisation: `trim`, `~`, `.`/`..`/`//`, a
//   relative path against the workspace's real path, every link resolved), and each of those
//   views is matched. The workspace is the one captured at sandbox open (`session-workspace.ts`,
//   #374: its real path, never resolved again, plus its configured spelling, which only widens a
//   relative or folder-less rule and where a search is placed); a request with no sandbox
//   resolves its spelling per request. A search (Glob, Grep, LS and the built-in loop's
//   `workspace_list`) is matched by its root (its `path`, Glob's pattern root, else the workspace).
// - **The rule's pattern** is normalised the same way up to its first `*`: its folder resolved
//   (`~`/`~/` against the home, a relative one against the workspace and its configured
//   spelling, `.`/`..`/`//` collapsed) and taken both as written and with its links resolved (the
//   configured spelling's folder never is). What follows the first `*` stays text.
// - **Case:** both sides fold (`ruleFoldFor`): on macOS and Windows as the CLI-home guard folds
//   them (`foldFor`: lower case; macOS also NFC), on Linux to NFC lower case whatever the volume
//   (owner, 2026-11-24, #589), so a deny or ask meets a case-insensitive mount's other spellings
//   and only ever matches more (`*.key` meets `A.KEY`). Lower-casing is not full Unicode case
//   folding. Allows, remembered ones included, stay exact (`RuleSet`).
// - **Families:** a path rule naming a read tool holds for every read tool (Read, Glob, Grep, LS,
//   `workspace_read|list`), one naming a write tool for every write tool (`WRITE_TOOLS`), as the
//   shell's two names are one shell (7D Decision 21). A read rule is not a write rule.
// - **Searches** (coordinator decision, Batch M review, consistent with D2): a search matches a
//   rule only when its root is at or inside what the rule names, the pattern's literal part up to
//   its first `*` (`/dir/` for `/dir/*`, entries starting `de` for `/dir/de*`, the path itself
//   without a `*`). A search rooted above it does not match (the stated residual, spec §7.4: a
//   path rule limits searches rooted inside its folder; the sandbox and the CLI-home deny-list
//   guard secrets). A pattern with no folder part, a `*` with no separator before it
//   (`password*`, `*.key`, `**/.env`), meets every search rooted at or inside the workspace
//   (its real path or as given; owner, 2026-11-19, #284); a name without a `*` (`.env`) is one path, as above.
// - **Codex's `apply_patch`** writes every path of its `changes` (each `path` and each
//   `kind.move_path`): it is denied when any path is, asks when any path asks.
// - **Fail closed:** a request whose path does not normalise (`spell` refuses it, no path where
//   one is needed, an unknown workspace, past `TARGETS_HARD_MAX` targets) meets every path rule
//   of its family that holds; its card names the request's text (`tool:<Tool>(<text>)`), never
//   the bare tool. Such a deny, or one held for a rule folder that never answered, is `unsure`
//   and yields to a deny that matched (`permissions.ts` reports it `late`, review I2).
// - **Lifts:** a remembered allow lifts a path rule's `ask` as `RuleSet` lifts a text rule's: a
//   proven remembered allow of exactly the card's command, for the session's project; never a
//   `deny`, never a managed ask. The card and the lift key name the path the kernel resolves the
//   hit to (`tool:<Tool>(<real path>)`; on Windows spelled with `/`, which `RuleCommand` takes,
//   #485), never the link's spelling, so retargeting a link never carries a lift to another file
//   (review S-A blocker). A hit whose `..` walk resolves elsewhere than its normalised path is
//   named by that walk (the file at risk) and never lifted, and a path that does not normalise
//   is never lifted. A target of the session's project also has its portable name
//   (`tool:<Tool>(${project}/<relative>)`, `portable-names.ts`, #687 P1; one of the session's own
//   workspace `tool:<Tool>(${workspace}/<relative>)`, P4; one under a mapped linked folder or library
//   `${folder:<id>}/…` or `${library:<id>}/…`, P5, `portable-roots.ts`), which a portable
//   remembered allow lifts by exactly as the resolved name; the card carries it. **Portable
//   denies** are matched on their project folder's real path (a `${workspace}` one on the session's workspace), resolved with the rule folders in
//   one wait (`path-rule-folders.ts`): a folder that fails or does not answer holds the deny for its family, late. `RequestPaths.targets` gives the same names to
//   a file tool's bare and text rules and to `harness.ask` (`permissions.ts`). A request
//   with several targets (`apply_patch`) is lifted only when every target that hits the rule is
//   lifted by its own remembered allow; its card names the first one that is not (review S1).
//   **A search is never lifted** (Glob, Grep, LS, `workspace_list`; coordinator decision on N-1
//   of the 317f7eb1 re-check): its root names neither what it reads below it nor where a Glob
//   pattern points (`<home>/.ssh/*` searched from the workspace), so its asks always ask. Single
//   path reads and writes and `apply_patch` keep their lifts. Neither is a tool the CLI-home
//   guard reads paths of that is no file tool and not one of `NON_FILE_TOOLS` (`liftClass`: a
//   new CLI tool fails safe until it is classified). A card nothing can lift says
//   `remember: false` (`PathRuleHit.remember`, `RuleSet.decide`, `permissions.ts`).
// - **Cost:** a rule's folder is resolved off the event loop (`realpathAsync`), cached for
//   `RESOLVE_TTL_MS` per file system and folder text, and waited for at most `RESOLVE_WAIT_MS`
//   from when its resolution started; one that has never answered by then (an offline mount)
//   leaves the rule's match uncertain, so the rule holds for every request of its family, never
//   lifted (#289 review), and the folder is never asked again while its first ask is pending.
//   The request's own paths (`RequestPaths`) are resolved once per decision, shared by the path
//   rules, the rule set's lifts and `harness.ask`, and only when one of them needs them: a path
//   rule that applies, or an ask a remembered allow might lift. They are walked synchronously
//   only once a probe off the loop answered within its wait (`path-probe.ts`, which runs at most
//   `PROBE_STUCK_MAX` probes at once); one that did not answer is a path that does not normalise.
// - **The cap** (#289 F1): a request past `MAX_TARGETS` targets (16), or an oversized input, is
//   *capped*: its paths (taken from the parsed input, `patchPaths`, never from its text) are
//   still spelled and matched against the path rules, so a 17-file `apply_patch` in the workspace
//   meets only the rules its paths meet, but nothing about it is lifted (`targets` is null, a hit
//   says `remember: false`), since a remembered lift is held to the cap too. Past
//   `TARGETS_HARD_MAX` (1024) the request is one that does not normalise (fail closed). An
//   oversized input meets a rule naming its tool itself by that name first (`permissions.ts`
//   "Length", a stated limit); only its family spellings reach this matching.
//   **Interim limit** (until the path worker, #288): every distinct path is probed first, at
//   most `PROBE_STUCK_MAX` at a time within one `PROBE_WAIT_MS` wait (`path-probe.ts`), so a
//   request naming several hundred distinct paths can miss that wait under load and then fails
//   closed too (it meets every path rule of its family). The rule folders are resolved apart
//   from that queue (`resolveFolders`), never behind the request's own probes.
//
// Shell commands (`tool:Bash(…)`) are not file tools: their rules match the command's text, a
// best effort (spec §7.4). A swap of a link after the decision is the race the module docs of
// `cli-paths.ts` describe.
import type { Rule, Session } from "@finisher/contracts";
import { cliResolve, globRoot, globRootText, guarded, patchPaths, refusedUnread, type Spelled, spell } from "./cli-paths.ts";
import { envOf, type PathEnv, ruleFoldFor } from "./cli-kernel.ts";
import { globMatch } from "./glob.ts";
import { answered } from "./path-probe.ts";
import { type Decided, decidedOf, type Late } from "./path-identity.ts";
import { resolveFolders } from "./path-folders.ts";
import { ruleFolders, UNMAPPED } from "./path-rule-folders.ts";
import { portableNameIn } from "./portable-names.ts";
import { type MappedRoot, namingCandidates } from "./portable-roots.ts";
export { RESOLVE_TTL_MS, RESOLVE_WAIT_MS } from "./path-folders.ts";
import { givenOf, workspaceCwd, type WorkspaceOf } from "./session-workspace.ts";
import { type FileTargets, holds, type Lifts, NOTHING_RESOLVED, RuleSet } from "./rules.ts";
import { rulePath } from "./rule-path.ts";

/** The read tools and the field holding each one's path (`search`: its root, the workspace without one). */
const READS: Readonly<Record<string, { readonly field: string; readonly search: boolean }>> = {
  Read: { field: "file_path", search: false },
  workspace_read: { field: "path", search: false },
  Glob: { field: "path", search: true },
  Grep: { field: "path", search: true },
  LS: { field: "path", search: true },
  workspace_list: { field: "path", search: true },
};
/** The read family (module docs, "Families"). */
export const READ_TOOLS: ReadonlySet<string> = new Set(Object.keys(READS));
/** The searches: never lifted by a remembered allow (module docs, "Lifts"). */
export const SEARCH_TOOLS: ReadonlySet<string> = new Set(Object.keys(READS).filter((t) => READS[t]!.search));
/** The tools a CLI asks for that name no file (Claude Code's `WebFetch`, `WebSearch`, `Skill`): lifted by their text. */
export const NON_FILE_TOOLS: ReadonlySet<string> = new Set(["WebFetch", "WebSearch", "Skill"]);
/** The most targets a request may name and still be lifted (module docs, "The cap"). */
export const MAX_TARGETS = 16;
/** The most targets a request's path rules are matched against; past it the request does not normalise (module docs, "The cap"). */
export const TARGETS_HARD_MAX = 1024;
/** The write tools' path fields, in order (`permissions.ts` `WRITE_TOOLS`). */
const WRITE_FIELDS = ["file_path", "notebook_path", "path"] as const;
/** The rule texts' splits remembered per file system; the oldest goes first past it. */
const RESOLVE_MAX = 4_096;

/** What a path rule needs of the request's context. */
export interface PathRuleContext {
  /**
   * The session's workspace captured at sandbox open (`session-workspace.ts`); with no sandbox,
   * `workspace/<session>/` as configured, resolved per request; undefined when its project is unknown.
   */
  readonly workspace: WorkspaceOf | undefined;
  /** The home a rule's `~` names. */
  readonly home: string | undefined;
  /** The home a request's `~` names (the CLI process's `HOME`). */
  readonly requestHome: string | undefined;
  readonly platform: NodeJS.Platform | PathEnv;
  /** The write tools (`permissions.ts` `WRITE_TOOLS`). */
  readonly writeTools: ReadonlySet<string>;
  /** The request's text (`permissions.ts` `textOf`), for a card when its path does not normalise. */
  readonly text: string;
  /** What the layers' proven remembered allows may lift (`RuleSet`): an ask whose card's command one names exactly. */
  readonly lifts?: Lifts;
  /** Take what each target resolved to as it is spelled (`path-identity.ts`; the built-in tools, #589). */
  readonly bind?: boolean;
  /** The session's project folder: a target under its real path has a portable name (`portable-names.ts`, #687 P1). */
  readonly project?: string;
  /** The server's mapped linked folders and libraries, as the layers took them (`Layered.roots`): a target under one has a `${folder:<id>}` or `${library:<id>}` name (#687 P5). */
  readonly roots?: readonly MappedRoot[];
}

/** The path rule a request meets. */
export interface PathRuleHit {
  readonly effect: "deny" | "ask";
  readonly rule: Rule;
  /**
   * The card's name: `tool:<Tool>(<target>)`, the target the kernel reaches (its real path, or its
   * `..` walk where that differs; on Windows spelled with `/`), or `tool:<Tool>(<text>)` when the
   * path does not normalise.
   */
  readonly command: string;
  /** An ask no remembered allow can lift (module docs, "Lifts"): its card offers no remember. */
  readonly remember?: false;
  /** Held only because a path or the rule's folder did not normalise or answer (module docs, "Fail closed", "Cost"). */
  readonly unsure?: true;
}

const field = (input: unknown, key: string): unknown => (input !== null && typeof input === "object" && !Array.isArray(input) ? (input as Record<string, unknown>)[key] : undefined);

/** A rule's tool pattern and path pattern, when it is `tool:<…>(<…>)`. */
function split(command: string): { readonly tool: string; readonly path: string } | undefined {
  if (!command.startsWith("tool:") || !command.endsWith(")")) return undefined;
  const open = command.indexOf("(");
  return open < 0 ? undefined : { tool: command.slice(0, open), path: command.slice(open + 1, -1) };
}

/** Whether `command` is a path rule of `tool`'s family (module docs, "Families"), decided by `pathRuleHit`. */
function isPathRule(command: string, tool: string, writes: ReadonlySet<string>): boolean {
  const family = familyOf(tool, writes);
  const parts = split(command);
  if (family === undefined || parts === undefined) return false;
  return parts.tool.includes("*") ? family.some((t) => globMatch(parts.tool, `tool:${t}`)) : family.includes(parts.tool.slice("tool:".length));
}

/** The family of `tool`, or undefined when it is no file tool. */
function familyOf(tool: string, writes: ReadonlySet<string>): readonly string[] | undefined {
  if (Object.hasOwn(READS, tool)) return Object.keys(READS);
  return writes.has(tool) ? [...writes] : undefined;
}

/** A rule's path pattern split at its folder: the folder resolved as text (none: no folder, or a leading `*`), the rest as written. */
interface Lexical {
  readonly text: string;
  readonly star: boolean;
  readonly folder: string | undefined;
  readonly rest: string;
  /** No folder part (a `*` with no separator before it): the workspace (its real path and as given), every search at or inside which meets it (#284). */
  readonly anywhere: readonly string[] | undefined;
  /** A relative folder taken under the workspace's configured spelling too (#374), never resolved. */
  readonly alias?: string;
}

function lexicalOf(raw: string, cwd: string | undefined, home: string | undefined, env: PathEnv, given: string | undefined, aliasText?: string): Lexical {
  const t = raw.trim();
  const star = t.indexOf("*");
  const literal = star < 0 ? t : t.slice(0, star);
  const seps = env.platform === "win32" ? /[\\/]/ : /\//;
  let cut = -1;
  for (let i = literal.length - 1; i >= 0; i--) {
    if (seps.test(literal[i]!)) {
      cut = i;
      break;
    }
  }
  const own: Lexical = { text: t, star: star >= 0, folder: undefined, rest: "", anywhere: star >= 0 && cut < 0 && cwd !== undefined ? [...new Set([cwd, given ?? cwd])] : undefined };
  if (star === 0) return own;
  const dirText = star < 0 ? t : literal.slice(0, cut + 1);
  // Windows: `/` after the folder is a separator too (`C:/Data/*/a.txt`).
  const rest = star < 0 ? "" : env.platform === "win32" ? t.slice(cut + 1).replaceAll("/", "\\") : t.slice(cut + 1);
  const relative = dirText === "" || !(env.path.isAbsolute(dirText) || dirText === "~" || dirText.startsWith("~/"));
  if ((relative && cwd === undefined) || ((dirText === "~" || dirText.startsWith("~/")) && home === undefined)) return own;
  const folder = cliResolve(dirText === "" ? "." : dirText, cwd ?? "/", home ?? "", env);
  if (folder === null) return own;
  // A `${workspace}` deny's folder under the given spelling too (`aliasText`, #763 O2), as a relative rule's.
  const alias = relative && given !== undefined && given !== cwd ? cliResolve(dirText === "" ? "." : dirText, given, home ?? "", env) : aliasText === undefined ? null : (lexicalOf(aliasText, cwd, home, env, undefined).folder ?? null);
  return alias === null || alias === folder ? { ...own, folder, rest } : { ...own, folder, rest, alias };
}

/** A rule's path pattern, normalised (module docs), folded. */
interface Pattern {
  /** For a single path: the pattern as written and over each spelling of its folder, each with its literal prefix (a cheap first test). */
  readonly globs: readonly { readonly glob: string; readonly prefix: string }[];
  /** For a search: a root at or inside one (with a separator appended) matches. */
  readonly roots: readonly string[];
}

function patternOf(l: Lexical, real: string | null | undefined, env: PathEnv, fold: (x: string) => string): Pattern {
  const globsOf = (gs: readonly string[]) => [...new Set(gs)].map((g) => ({ glob: `tool:(${g})`, prefix: g.slice(0, g.includes("*") ? g.indexOf("*") : g.length) }));
  const sep = env.path.sep;
  const withSep = (d: string) => (d.endsWith(sep) ? d : d + sep);
  // No folder part: the workspace, by its real path and as given, is the root every search inside meets (#284).
  const anywhere = l.anywhere === undefined ? undefined : [...new Set(l.anywhere.map((d) => fold(withSep(d))))];
  if (l.folder === undefined) return { globs: globsOf([fold(l.text)]), roots: anywhere ?? [] };
  const dirs = [...new Set([l.folder, ...(real === null || real === undefined ? [] : [real]), ...(l.alias === undefined ? [] : [l.alias])])];
  const join = (d: string) => (l.rest === "" ? d : withSep(d) + l.rest);
  const literal = l.star ? l.rest.slice(0, l.rest.indexOf("*")) : "";
  return {
    globs: globsOf([fold(l.text), ...dirs.map((d) => fold(join(d)))]),
    roots: anywhere ?? [...new Set(dirs.map((d) => fold(withSep(d) + literal)))],
  };
}

/** Per file system: each rule text's lexical split (by workspace and home), and each split's pattern by its folder's answer. */
const lexicals = new WeakMap<PathEnv, Map<string, Lexical>>();
const patterns = new WeakMap<Lexical, { readonly real: string | null | undefined; readonly pattern: Pattern }>();

function lexicalCached(raw: string, cwd: string | undefined, home: string | undefined, env: PathEnv, given: string | undefined, aliasText?: string): Lexical {
  let m = lexicals.get(env);
  if (m === undefined) lexicals.set(env, (m = new Map()));
  const key = `${cwd ?? ""}\0${given ?? ""}\0${home ?? ""}\0${aliasText ?? ""}\0${raw}`;
  let l = m.get(key);
  if (l === undefined) {
    if (m.size >= RESOLVE_MAX) m.delete(m.keys().next().value!);
    m.set(key, (l = lexicalOf(raw, cwd, home, env, given, aliasText)));
  }
  return l;
}

function patternCached(l: Lexical, real: string | null | undefined, env: PathEnv, fold: (x: string) => string): Pattern {
  const c = patterns.get(l);
  if (c !== undefined && c.real === real) return c.pattern;
  const pattern = patternOf(l, real, env, fold);
  patterns.set(l, { real, pattern });
  return pattern;
}

/** The paths a request names (each a list of its spellings), whether it searches, and whether it is capped (never lifted); null: one does not normalise. */
type Spelling = { readonly targets: readonly (readonly Spelled[])[]; readonly search: boolean; readonly capped?: true } | null;

function spellingOf(tool: string, input: unknown, ctx: PathRuleContext, env: PathEnv, cwd: string | undefined): Spelling {
  if (cwd === undefined) return null;
  const one = (v: unknown) => (v === undefined || v === null ? null : spell(v, cwd, ctx.requestHome, env));
  const read = READS[tool];
  if (read === undefined) {
    const raw = tool === "apply_patch" ? patchPaths(input) : [WRITE_FIELDS.map((k) => field(input, k)).find((x) => x !== undefined && x !== null && x !== "")];
    if (raw === null) return null;
    const targets: Spelled[][] = [];
    for (const v of raw) {
      const s = one(v);
      if (s === null) return null;
      targets.push([s]);
    }
    return { targets, search: false };
  }
  const v = field(input, read.field);
  if (!read.search) {
    const s = one(v);
    return s === null ? null : { targets: [[s]], search: false };
  }
  const base = v === undefined || v === null ? spell(cwd, cwd, ctx.requestHome, env) : spell(v, cwd, ctx.requestHome, env);
  if (base === null) return null;
  const views: Spelled[] = [base];
  if (tool === "Glob") {
    const pattern = field(input, "pattern");
    if (pattern !== undefined) {
      const r = typeof pattern === "string" ? globRoot(pattern, base.cli, cwd, ctx.requestHome, env) : null;
      if (r === null) return null;
      views.push(r);
    }
  }
  return { targets: [views], search: true };
}

/**
 * The session's workspace as the CLI's cwd: the captured real path, with no file system call
 * (#374); with no sandbox, its spelling's real path now, else as given (none: unknown), and
 * whether it resolved. One that does not (its link removed while the CLI still works in the
 * old target) leaves where a search is rooted unknown to a folder-less rule (#284 re-review).
 */
function cwdOf(ctx: PathRuleContext, env: PathEnv): { readonly cwd: string | undefined; readonly resolved: boolean } {
  return ctx.workspace === undefined ? { cwd: undefined, resolved: false } : workspaceCwd(ctx.workspace, env);
}

/**
 * The file a view puts at risk, and whether a remembered allow of it may lift an ask (module
 * docs, "Lifts"): its `..` walk where that reaches another file than its normalised path (the
 * file anything opening the text unnormalised reaches; never lifted), else its real path. On
 * Windows its `\` are spelled `/`.
 */
function targetOf(v: Spelled, env: PathEnv): { readonly path: string; readonly liftable: boolean } {
  const t = v.walked !== undefined && v.walked !== v.real ? { path: v.walked, liftable: false } : { path: v.real, liftable: true };
  // As a rule spells it (`rule-path.ts`: `/` on Windows, #485).
  return { ...t, path: rulePath(t.path, env.platform) };
}

/**
 * How a remembered allow may lift a tool's asks (module docs, "Lifts"): `file`, by its targets'
 * resolved names; `text`, by its text (no file tool); `never`: a search, or a tool whose paths
 * the CLI-home guard reads (`guards`) that is neither a file tool nor an explicit non-file one.
 */
export function liftClass(tool: string, writes: ReadonlySet<string>, guards: (tool: string) => boolean = guarded): "file" | "text" | "never" {
  if (SEARCH_TOOLS.has(tool)) return "never";
  if (familyOf(tool, writes) !== undefined) return "file";
  return guards(tool) && !NON_FILE_TOOLS.has(tool) ? "never" : "text";
}

/** The paths a request names as written, and Glob's pattern; how many targets they are; null when it names none. */
function rawOf(tool: string, input: unknown): { readonly raw: readonly unknown[]; readonly targets: number; readonly pattern?: string } | null {
  const read = READS[tool];
  if (read === undefined) {
    const raw = tool === "apply_patch" ? patchPaths(input) : [WRITE_FIELDS.map((k) => field(input, k)).find((x) => x !== undefined && x !== null && x !== "")];
    return raw === null ? null : { raw, targets: raw.length };
  }
  const pattern = tool === "Glob" ? field(input, "pattern") : undefined;
  return { raw: [field(input, read.field)], targets: 1, ...(typeof pattern === "string" ? { pattern } : {}) };
}

/**
 * What a probe of a request touches (`path-probe.ts` `answered`; review #289 r5): the workspace
 * (always; a captured one by its real path, #374),
 * and every text `spell` will walk, both as written and as the CLI resolves it lexically
 * (`cliResolve`: `~`, Windows' `/x/`, `..`). A Glob's root is the very text `globRoot` spells
 * (`globRootText`, on the base as the CLI resolves it). A text is skipped only when `spell`
 * refuses it before touching the file system (`refusedUnread`), so nothing skipped is walked.
 */
function probesOf(raw: readonly unknown[], pattern: string | undefined, ws: WorkspaceOf, home: string | undefined, env: PathEnv): string[] {
  const workspace = typeof ws === "string" ? ws : ws.real;
  const walked = (v: unknown): v is string => typeof v === "string" && !v.includes("\0") && !refusedUnread(v, home, env);
  const texts = raw.filter(walked);
  if (pattern !== undefined) {
    const b = raw[0];
    const base = b === undefined || b === null ? workspace : walked(b) ? cliResolve(b, workspace, home ?? "", env) : null;
    const root = base === null ? null : globRootText(pattern, base, env);
    if (walked(root)) texts.push(root);
  }
  // The workspace always (a captured one by its real path, #374): the kernel walk starts at it for
  // every relative text, and a probe of `../x` may normalise past it (merge review of #374).
  const out = [workspace];
  for (const v of texts) {
    const t = v.trim();
    const text = t === "~" ? home! : t.startsWith("~/") ? env.path.join(home!, t.slice(2)) : t;
    out.push(env.path.isAbsolute(text) ? text : `${workspace}${env.path.sep}${text}`);
    const lexical = cliResolve(v, workspace, home ?? "", env);
    if (lexical !== null) out.push(lexical);
  }
  return out;
}

/**
 * A request's paths (module docs, "Cost"): resolved once, and only when a decision first needs
 * them (a path rule that applies, an ask a remembered allow might lift), and never walked unless
 * a probe off the loop answered first. An oversized input or one past `MAX_TARGETS` is capped:
 * matched, never lifted; past `TARGETS_HARD_MAX` it does not normalise (module docs, "The cap").
 */
export class RequestPaths {
  readonly class: "file" | "text" | "never";
  readonly #tool: string;
  readonly #input: unknown;
  readonly #ctx: PathRuleContext;
  readonly #big: boolean;
  #resolved: Promise<{ readonly spelled: Spelling; readonly cwd: string | undefined; readonly resolved: boolean }> | undefined;
  #decided: readonly Decided[] | undefined;
  #late: Late | undefined;
  #roots: Promise<{ readonly project: string | undefined; readonly sessions: string | null | undefined }> | undefined;

  constructor(tool: string, input: unknown, ctx: PathRuleContext, big: boolean) {
    this.class = liftClass(tool, ctx.writeTools);
    this.#tool = tool;
    this.#input = input;
    this.#ctx = ctx;
    this.#big = big;
  }

  /** The request's spellings and the workspace's real path (null: one does not normalise, or is not resolved). */
  spelling(): Promise<{ readonly spelled: Spelling; readonly cwd: string | undefined; readonly resolved: boolean }> {
    return (this.#resolved ??= this.#resolve());
  }

  /**
   * What this decision resolved each target to (`path-identity.ts`), taken as it was spelled for a
   * request that binds (`PathRuleContext.bind`, at most `MAX_TARGETS`); undefined when nothing
   * needed them or one did not normalise (`builtin/workspace-rules.ts` holds the call to it).
   */
  opened(): readonly Decided[] | undefined {
    return this.#decided;
  }

  /** What did not answer within its wait, so the rules failed closed (module docs, "Cost"); undefined: nothing. */
  get late(): Late | undefined {
    return this.#late;
  }

  /** Rule `rule`'s folder never answered (`pathRuleHit`). */
  markLate(rule: string, folder: string): void {
    this.#late ??= { what: "ruleFolder", rule, folder };
  }

  async #resolve(): Promise<{ readonly spelled: Spelling; readonly cwd: string | undefined; readonly resolved: boolean }> {
    const none = { spelled: null, cwd: undefined, resolved: false };
    const { workspace } = this.#ctx;
    const env = envOf(this.#ctx.platform);
    const raw = rawOf(this.#tool, this.#input);
    if (workspace === undefined || raw === null || raw.targets > TARGETS_HARD_MAX) return none;
    if (!(await answered(probesOf(raw.raw, raw.pattern, workspace, this.#ctx.requestHome, env), env))) {
      this.#late = { what: "path" };
      return none;
    }
    const { cwd, resolved } = cwdOf(this.#ctx, env);
    const spelled = spellingOf(this.#tool, this.#input, this.#ctx, env, cwd);
    // Right as spelled, so the tool is held to what the rules then saw (`path-identity.ts`).
    if (this.#ctx.bind === true && spelled !== null && spelled.targets.length <= MAX_TARGETS) this.#decided = spelled.targets.map((views) => decidedOf(views[0]!.real, env));
    return { spelled: spelled !== null && this.#capped(raw) ? { ...spelled, capped: true } : spelled, cwd, resolved };
  }

  /**
   * The portable name of a target (its path as `targetOf` spells it; module docs, "Lifts";
   * `portable-names.ts` `portableNameIn`): under the requesting session's workspace
   * (`${workspace}`, P4), else under the session's project, else under a mapped root (P5). None without a project, a project or
   * sessions folder that does not resolve in time, or a workspace that does not resolve.
   */
  async portableOf(path: string): Promise<string | undefined> {
    const env = envOf(this.#ctx.platform);
    const dir = this.#ctx.project;
    if (dir === undefined) return undefined;
    const { cwd, resolved } = await this.spelling();
    const sessionsDir = env.path.join(dir, "workspace");
    this.#roots ??= resolveFolders(new Set([dir, sessionsDir]), env).then((m) => ({ project: m.get(dir) ?? undefined, sessions: m.get(sessionsDir) }));
    // The mapped roots that may hold it (#687 P5), resolved off the loop as the project folder is.
    const candidates = namingCandidates(this.#ctx.roots ?? [], path, env.platform);
    const [{ project, sessions }, found] = await Promise.all([this.#roots, candidates.length === 0 ? undefined : resolveFolders(new Set(candidates.map((c) => c.root)), env)]);
    if (cwd === undefined || !resolved || project === undefined || sessions === undefined) return undefined;
    const mapped = candidates.map((c) => ({ kind: c.kind, id: c.id, root: c.root, real: found?.get(c.root) }));
    return portableNameIn(this.#tool, path, { project, workspace: cwd, ...(sessions === null ? {} : { sessions }), mapped }, env.platform);
  }

  /** Whether the request is past the lift cap (module docs, "The cap"), decided without touching the file system. */
  #capped(raw = rawOf(this.#tool, this.#input)): boolean {
    return this.#big || (raw !== null && raw.targets > MAX_TARGETS);
  }

  /**
   * The targets a card names and a remembered allow lifts (`RuleSet.decide`, `harness.ask`;
   * review B-1 of 87d6dc149): each path the request names, spelled as the path rules spell it.
   * Undefined: the tool is lifted by its text; null: never lifted (module docs, "Lifts").
   */
  async targets(): Promise<FileTargets | undefined> {
    if (this.class !== "file") return this.class === "text" ? undefined : null;
    // Capped: never lifted, so never resolved for a lift (a remembered allow keeps the cap).
    if (this.#capped()) return null;
    const { spelled } = await this.spelling();
    if (spelled === null || spelled.capped === true) return null;
    return Promise.all(spelled.targets.map(async (views) => {
      const t = targetOf(views[0]!, envOf(this.#ctx.platform));
      const portable = t.liftable ? await this.portableOf(t.path) : undefined;
      return { name: `tool:${this.#tool}(${t.path})`, liftable: t.liftable, ...(portable === undefined ? {} : { portable }) };
    }));
  }
}

/** Whether one normalised pattern reaches one folded view (module docs). */
function reaches(p: Pattern, view: string, search: boolean, env: PathEnv): boolean {
  if (!search) return p.globs.some((g) => view.startsWith(g.prefix) && globMatch(g.glob, `tool:(${view})`));
  const sep = env.path.sep;
  const under = view.endsWith(sep) ? view : view + sep;
  return p.roots.some((r) => under.startsWith(r));
}

/**
 * The path rule (module docs) that decides a file-tool request, deny before ask and an ask by
 * layer (`RuleSet`'s order), or undefined: none applies, or `tool` is no file tool.
 */
export async function pathRuleHit(rules: readonly Rule[], s: Session, tool: string, ctx: PathRuleContext, paths: RequestPaths): Promise<PathRuleHit | undefined> {
  const family = familyOf(tool, ctx.writeTools);
  if (family === undefined) return undefined;
  const set = new RuleSet(rules, ctx.lifts);
  const applicable = set.rules.filter((r) => r.effect !== "allow" && isPathRule(r.command, tool, ctx.writeTools) && holds(r.where, s, NOTHING_RESOLVED));
  if (applicable.length === 0) return undefined;
  const env = envOf(ctx.platform);
  // Deny and ask rules only (`applicable`): folded on every OS (module docs, "Case").
  const fold = ruleFoldFor(env.platform);
  const { spelled, cwd, resolved } = await paths.spelling();
  // The workspace as given, normalised lexically (never resolved): a search spelled through it is inside it too.
  const given = ctx.workspace === undefined || cwd === undefined ? undefined : (cliResolve(givenOf(ctx.workspace), cwd, ctx.home ?? "", env) ?? undefined);
  // The project folders and the rule folders, in one wait (`path-rule-folders.ts`, #717).
  const { texts, lexical, real } = await ruleFolders(applicable, env, spelled === null ? undefined : (t, alias) => lexicalCached(t, cwd, ctx.home, env, given, alias), { cwd, resolved, given });
  let ask: PathRuleHit | undefined;
  // A deny held only for want of an answer yields to one that matched (review I2): returned last.
  let unsureDeny: PathRuleHit | undefined;
  for (const [i, r] of applicable.entries()) {
    const text = texts[i]!;
    // An unmapped project's portable rule matches nothing (`portable-names.ts`).
    if (text === UNMAPPED) continue;
    // The folder that did not answer: a portable rule's project folder, else the rule's own.
    const l = lexical[i];
    const lateFolder = typeof text === "object" ? text.late : l?.folder !== undefined && real[i] === undefined ? l.folder : undefined;
    // The card's command: the first hit target no remembered allow lifts (else the first hit).
    let command: string | undefined;
    let lifted: boolean;
    // A search, a capped request, or a hit no remembered allow can lift (module docs, "Lifts", "The cap"): its card offers no remember.
    let never = spelled === null || spelled.search || spelled.capped === true;
    const unsure = spelled === null || lateFolder !== undefined;
    if (spelled === null) {
      // A path that does not normalise has no resolved file to remember: never lifted.
      command = `tool:${tool}(${ctx.text})`;
      lifted = false;
    } else if (lateFolder !== undefined) {
      // A folder that never answered or failed (module docs, "Cost"): the match is uncertain, so the rule holds, never lifted.
      const first = spelled.targets[0]?.[0];
      command = `tool:${tool}(${first === undefined ? ctx.text : targetOf(first, env).path})`;
      lifted = false;
      never = true;
      paths.markLate(r.id, lateFolder);
    } else {
      const l = lexical[i]!;
      const p = patternCached(l, l.folder === undefined ? undefined : real[i], env, fold);
      lifted = true;
      for (const views of spelled.targets) {
        // A workspace that does not resolve leaves a search's place unknown: a folder-less rule meets it (fail closed).
        const unplaced = spelled.search && !resolved && l.anywhere !== undefined;
        const hit = unplaced ? views[0] : views.find((v) => [v.cli, v.real, ...(v.walked === undefined ? [] : [v.walked])].some((x) => reaches(p, fold(x), spelled.search, env)));
        if (hit === undefined) continue;
        const t = targetOf(hit, env);
        const named = `tool:${tool}(${t.path})`;
        never ||= !t.liftable;
        const covered = !never && set.lifts(r, named, s, await paths.portableOf(t.path));
        if (command === undefined || (lifted && !covered)) command = named;
        lifted &&= covered;
      }
    }
    if (command === undefined) continue;
    if (r.effect === "deny" && !unsure) return { effect: "deny", rule: r, command };
    if (r.effect === "deny") unsureDeny ??= { effect: "deny", rule: r, command, unsure: true };
    else if (ask === undefined && !lifted) ask = { effect: "ask", rule: r, command, ...(never ? { remember: false as const } : {}) };
  }
  return unsureDeny ?? ask;
}
