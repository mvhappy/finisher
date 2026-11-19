// User path rules on file tools, normalised (readiness audit AGENT-5, spec agent §7.4 "User path
// rules"). A `deny` or `ask` rule `tool:<Tool>(<path pattern>)` that names a file tool is matched
// against the path the tool will open, not only against the request's text (`permissions.ts`
// still matches that text too, so a rule never matches less than before):
//
// - **The request's path** is spelled as the CLI opens it and as the kernel resolves it
//   (`cli-paths.ts` `spell`, the CLI-home guard's normalisation: `trim`, `~`, `.`/`..`/`//`, a
//   relative path against the workspace's real path, every link resolved), and each of those
//   views is matched. A search (Glob, Grep, LS and the built-in loop's `workspace_list`) is
//   matched by its root (its `path`, Glob's pattern root, else the workspace).
// - **The rule's pattern** is normalised the same way up to its first `*`: its folder resolved
//   (`~`/`~/` against the home, a relative one against the workspace, `.`/`..`/`//` collapsed)
//   and taken both as written and with its links resolved. What follows the first `*` stays text.
// - **Case:** on a case-insensitive file system (macOS, Windows) both sides fold as the CLI-home
//   guard folds them (`foldFor`: lower case; macOS also NFC); on Linux case is significant.
// - **Families:** a path rule naming a read tool holds for every read tool (Read, Glob, Grep, LS,
//   `workspace_read|list`), one naming a write tool for every write tool (`WRITE_TOOLS`), as the
//   shell's two names are one shell (7D Decision 21). A read rule is not a write rule.
// - **Searches** (coordinator decision, Batch M review, consistent with D2): a search matches a
//   rule only when its root is at or inside what the rule names, the pattern's literal part up to
//   its first `*` (`/dir/` for `/dir/*`, entries starting `de` for `/dir/de*`, the path itself
//   without a `*`). A search rooted above it does not match (the stated residual, spec §7.4: a
//   path rule limits searches rooted inside its folder; the sandbox and the CLI-home deny-list
//   guard secrets). A pattern that starts with `*` (`**/.env`) never matches a search.
// - **Codex's `apply_patch`** writes every path of its `changes` (each `path` and each
//   `kind.move_path`): it is denied when any path is, asks when any path asks.
// - **Fail closed:** a request whose path does not normalise (`spell` refuses it, no path where
//   one is needed, an unknown workspace) meets every path rule of its family that holds; its card
//   names the request's text (`tool:<Tool>(<text>)`), never the bare tool.
// - **Lifts:** a remembered allow lifts a path rule's `ask` as `RuleSet` lifts a text rule's: a
//   proven remembered allow of exactly the card's command, for the session's project; never a
//   `deny`, never a managed ask. The card and the lift key name the path the kernel resolves the
//   hit to (`tool:<Tool>(<real path>)`), never the link's spelling, so retargeting a link never
//   carries a lift to another file (review S-A blocker). A hit whose `..` walk resolves elsewhere
//   than its normalised path is named by that walk (the file at risk) and never lifted, and a
//   path that does not normalise is never lifted. `fileTargets` gives the same names to a file
//   tool's bare and text rules and to `harness.ask` (`permissions.ts`). A request
//   with several targets (`apply_patch`) is lifted only when every target that hits the rule is
//   lifted by its own remembered allow; its card names the first one that is not (review S1).
// - **Cost:** a rule's folder is resolved off the event loop (`realpathAsync`), cached for
//   `RESOLVE_TTL_MS` per file system and folder text, and waited for at most `RESOLVE_WAIT_MS`
//   from when its resolution started; one that has not answered by then (an offline mount) is
//   used by its lexical normalisation, and is never asked again while its first ask is pending.
//
// Shell commands (`tool:Bash(…)`) are not file tools: their rules match the command's text, a
// best effort (spec §7.4). A swap of a link after the decision is the race the module docs of
// `cli-paths.ts` describe.
import type { Rule, Session } from "@finisher/contracts";
import { cliResolve, globRoot, type Spelled, spell } from "./cli-paths.ts";
import { envOf, foldFor, type PathEnv } from "./cli-kernel.ts";
import { globMatch } from "./glob.ts";
import { type FileTargets, holds, type Lifts, NOTHING_RESOLVED, RuleSet } from "./rules.ts";

/** The read tools and the field holding each one's path (`search`: its root, the workspace without one). */
const READS: Readonly<Record<string, { readonly field: string; readonly search: boolean }>> = {
  Read: { field: "file_path", search: false },
  workspace_read: { field: "path", search: false },
  Glob: { field: "path", search: true },
  Grep: { field: "path", search: true },
  LS: { field: "path", search: true },
  workspace_list: { field: "path", search: true },
};
/** The write tools' path fields, in order (`permissions.ts` `WRITE_TOOLS`). */
const WRITE_FIELDS = ["file_path", "notebook_path", "path"] as const;
/** How long a rule folder's resolution is reused (module docs, "Cost"). */
export const RESOLVE_TTL_MS = 5_000;
/** How long a decision waits for a rule folder's resolution, from when it started. */
export const RESOLVE_WAIT_MS = 100;
/** The folders remembered per file system; the oldest settled one goes first past it. */
const RESOLVE_MAX = 4_096;

/** What a path rule needs of the request's context. */
export interface PathRuleContext {
  /** The session's workspace (`workspace/<session>/`), or undefined when its project is unknown. */
  readonly workspace: string | undefined;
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
}

/** The path rule a request meets. */
export interface PathRuleHit {
  readonly effect: "deny" | "ask";
  readonly rule: Rule;
  /**
   * The card's name: `tool:<Tool>(<target>)`, the target the kernel reaches (its real path, or its
   * `..` walk where that differs), or `tool:<Tool>(<text>)` when the path does not normalise.
   */
  readonly command: string;
}

const field = (input: unknown, key: string): unknown => (input !== null && typeof input === "object" && !Array.isArray(input) ? (input as Record<string, unknown>)[key] : undefined);

/** A rule's tool pattern and path pattern, when it is `tool:<…>(<…>)`. */
function split(command: string): { readonly tool: string; readonly path: string } | undefined {
  if (!command.startsWith("tool:") || !command.endsWith(")")) return undefined;
  const open = command.indexOf("(");
  return open < 0 ? undefined : { tool: command.slice(0, open), path: command.slice(open + 1, -1) };
}

/** The family of `tool`, or undefined when it is no file tool. */
function familyOf(tool: string, writes: ReadonlySet<string>): readonly string[] | undefined {
  if (Object.hasOwn(READS, tool)) return Object.keys(READS);
  return writes.has(tool) ? [...writes] : undefined;
}

/** A rule's path pattern split at its folder: the folder resolved as text (none: no folder, or a leading `*`), the rest as written. */
interface Lexical {
  readonly text: string;
  readonly leading: boolean;
  readonly star: boolean;
  readonly folder: string | undefined;
  readonly rest: string;
}

function lexicalOf(raw: string, cwd: string | undefined, home: string | undefined, env: PathEnv): Lexical {
  const t = raw.trim();
  const star = t.indexOf("*");
  const own: Lexical = { text: t, leading: star === 0, star: star >= 0, folder: undefined, rest: "" };
  if (star === 0) return own;
  const literal = star < 0 ? t : t.slice(0, star);
  const seps = env.platform === "win32" ? /[\\/]/ : /\//;
  let cut = -1;
  for (let i = literal.length - 1; i >= 0; i--) {
    if (seps.test(literal[i]!)) {
      cut = i;
      break;
    }
  }
  const dirText = star < 0 ? t : literal.slice(0, cut + 1);
  // Windows: `/` after the folder is a separator too (`C:/Data/*/a.txt`).
  const rest = star < 0 ? "" : env.platform === "win32" ? t.slice(cut + 1).replaceAll("/", "\\") : t.slice(cut + 1);
  const relative = dirText === "" || !(env.path.isAbsolute(dirText) || dirText === "~" || dirText.startsWith("~/"));
  if ((relative && cwd === undefined) || ((dirText === "~" || dirText.startsWith("~/")) && home === undefined)) return own;
  const folder = cliResolve(dirText === "" ? "." : dirText, cwd ?? "/", home ?? "", env);
  return folder === null ? own : { ...own, folder, rest };
}

/** A rule's path pattern, normalised (module docs), folded. */
interface Pattern {
  readonly leading: boolean;
  /** For a single path: the pattern as written and over each spelling of its folder, each with its literal prefix (a cheap first test). */
  readonly globs: readonly { readonly glob: string; readonly prefix: string }[];
  /** For a search: a root at or inside one (with a separator appended) matches. */
  readonly roots: readonly string[];
}

function patternOf(l: Lexical, real: string | null | undefined, env: PathEnv, fold: (x: string) => string): Pattern {
  const globsOf = (gs: readonly string[]) => [...new Set(gs)].map((g) => ({ glob: `tool:(${g})`, prefix: g.slice(0, g.includes("*") ? g.indexOf("*") : g.length) }));
  if (l.folder === undefined) return { leading: l.leading, globs: globsOf([fold(l.text)]), roots: [] };
  const sep = env.path.sep;
  const dirs = [...new Set(real === null || real === undefined ? [l.folder] : [l.folder, real])];
  const withSep = (d: string) => (d.endsWith(sep) ? d : d + sep);
  const join = (d: string) => (l.rest === "" ? d : withSep(d) + l.rest);
  const literal = l.star ? l.rest.slice(0, l.rest.indexOf("*")) : "";
  return {
    leading: false,
    globs: globsOf([fold(l.text), ...dirs.map((d) => fold(join(d)))]),
    roots: [...new Set(dirs.map((d) => fold(withSep(d) + literal)))],
  };
}

/** Per file system: each rule text's lexical split (by workspace and home), and each split's pattern by its folder's answer. */
const lexicals = new WeakMap<PathEnv, Map<string, Lexical>>();
const patterns = new WeakMap<Lexical, { readonly real: string | null | undefined; readonly pattern: Pattern }>();

function lexicalCached(raw: string, cwd: string | undefined, home: string | undefined, env: PathEnv): Lexical {
  let m = lexicals.get(env);
  if (m === undefined) lexicals.set(env, (m = new Map()));
  const key = `${cwd ?? ""}\0${home ?? ""}\0${raw}`;
  let l = m.get(key);
  if (l === undefined) {
    if (m.size >= RESOLVE_MAX) m.delete(m.keys().next().value!);
    m.set(key, (l = lexicalOf(raw, cwd, home, env)));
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

/** One rule folder's resolution (module docs, "Cost"). */
interface Resolution {
  /** The last answer (null: it does not resolve), undefined before the first. */
  value: string | null | undefined;
  /** When `value` was answered. */
  at: number;
  /** The resolution in flight, and when it started. */
  pending: Promise<void> | undefined;
  startedAt: number;
}
const resolutions = new WeakMap<PathEnv, Map<string, Resolution>>();

/** `kernelPath` off the event loop: `realpath` of the longest existing prefix, the rest as written; null where it cannot be resolved. */
async function kernelPathAsync(p: string, env: PathEnv): Promise<string | null> {
  const realpath = env.realpathAsync ?? (async (x: string) => env.realpath(x));
  const lstat = env.lstatAsync ?? (async (x: string) => env.lstat(x));
  const { path } = env;
  const rest: string[] = [];
  let cur = p;
  for (;;) {
    try {
      const real = await realpath(cur);
      return rest.length === 0 ? real : path.join(real, ...rest.reverse());
    } catch (e) {
      if ((e as { code?: unknown }).code !== "ENOENT") return null;
      try {
        await lstat(cur);
        return null;
      } catch {
        // Missing: its parent decides.
      }
      const up = path.dirname(cur);
      if (up === cur) return null;
      rest.push(path.basename(cur));
      cur = up;
    }
  }
}

/** Each folder's kernel view, as far as it is known within its wait (module docs, "Cost"). */
async function resolveFolders(folders: ReadonlySet<string>, env: PathEnv): Promise<ReadonlyMap<string, string | null | undefined>> {
  let cache = resolutions.get(env);
  if (cache === undefined) resolutions.set(env, (cache = new Map()));
  const now = Date.now();
  const waits: Promise<void>[] = [];
  let deadline = now;
  for (const f of folders) {
    let r = cache.get(f);
    if (r === undefined) {
      if (cache.size >= RESOLVE_MAX) {
        for (const [k, v] of cache) {
          if (v.pending === undefined) {
            cache.delete(k);
            break;
          }
        }
      }
      cache.set(f, (r = { value: undefined, at: 0, pending: undefined, startedAt: 0 }));
    }
    const entry = r;
    // Never a second ask while one is pending (a dead mount would pile them up in the pool).
    if (entry.pending === undefined && (entry.value === undefined || now - entry.at >= RESOLVE_TTL_MS)) {
      entry.startedAt = now;
      entry.pending = kernelPathAsync(f, env).then(
        (v) => {
          entry.value = v;
          entry.at = Date.now();
          entry.pending = undefined;
        },
        () => {
          entry.value = null;
          entry.at = Date.now();
          entry.pending = undefined;
        },
      );
    }
    if (entry.pending !== undefined && entry.startedAt + RESOLVE_WAIT_MS > now) {
      waits.push(entry.pending);
      deadline = Math.max(deadline, entry.startedAt + RESOLVE_WAIT_MS);
    }
  }
  if (waits.length > 0) {
    let timer: ReturnType<typeof setTimeout> | undefined;
    await Promise.race([Promise.all(waits), new Promise<void>((done) => (timer = setTimeout(done, deadline - now)))]);
    clearTimeout(timer);
  }
  return new Map([...folders].map((f) => [f, cache.get(f)?.value]));
}

/** The paths a request names (each a list of its spellings), and whether it searches; null: one does not normalise. */
type Spelling = { readonly targets: readonly (readonly Spelled[])[]; readonly search: boolean } | null;

/** Every path of a Codex patch (`changes[].path`, `kind.move_path`); null when it names none or one is not text. */
function patchPaths(input: unknown): unknown[] | null {
  const changes = field(input, "changes");
  if (!Array.isArray(changes) || changes.length === 0) return null;
  const out: unknown[] = [];
  for (const c of changes) {
    out.push(field(c, "path"));
    const move = field(field(c, "kind"), "move_path");
    if (move !== undefined && move !== null) out.push(move);
  }
  return out;
}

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

/** The session's workspace as the CLI's cwd: its real path, else as given (none: unknown). */
function cwdOf(ctx: PathRuleContext, env: PathEnv): string | undefined {
  if (ctx.workspace === undefined) return undefined;
  try {
    return env.realpath(ctx.workspace);
  } catch {
    return ctx.workspace;
  }
}

/**
 * The file a view puts at risk, and whether a remembered allow of it may lift an ask (module
 * docs, "Lifts"): its `..` walk where that reaches another file than its normalised path (the
 * file anything opening the text unnormalised reaches; never lifted), else its real path.
 */
function targetOf(v: Spelled): { readonly path: string; readonly liftable: boolean } {
  return v.walked !== undefined && v.walked !== v.real ? { path: v.walked, liftable: false } : { path: v.real, liftable: true };
}

/**
 * A file tool's targets for a card and its lifts (`RuleSet.decide`, `harness.ask`; review B-1 of
 * 87d6dc149): each path it names (a search's root), spelled as the path rules spell it.
 * Undefined: `tool` is no file tool; null: a path does not normalise.
 */
export function fileTargets(tool: string, input: unknown, ctx: PathRuleContext): FileTargets | undefined {
  if (familyOf(tool, ctx.writeTools) === undefined) return undefined;
  const env = envOf(ctx.platform);
  const spelled = spellingOf(tool, input, ctx, env, cwdOf(ctx, env));
  if (spelled === null) return null;
  return spelled.targets.map((views) => {
    const t = targetOf(views[0]!);
    return { name: `tool:${tool}(${t.path})`, liftable: t.liftable };
  });
}

/** Whether one normalised pattern reaches one folded view (module docs). */
function reaches(p: Pattern, view: string, search: boolean, env: PathEnv): boolean {
  if (!search) return p.globs.some((g) => view.startsWith(g.prefix) && globMatch(g.glob, `tool:(${view})`));
  if (p.leading) return false;
  const sep = env.path.sep;
  const under = view.endsWith(sep) ? view : view + sep;
  return p.roots.some((r) => under.startsWith(r));
}

/**
 * The path rule (module docs) that decides a file-tool request, deny before ask and an ask by
 * layer (`RuleSet`'s order), or undefined: none applies, or `tool` is no file tool.
 */
export async function pathRuleHit(rules: readonly Rule[], s: Session, tool: string, input: unknown, ctx: PathRuleContext): Promise<PathRuleHit | undefined> {
  const family = familyOf(tool, ctx.writeTools);
  if (family === undefined) return undefined;
  const set = new RuleSet(rules, ctx.lifts);
  const applicable = set.rules.filter((r) => {
    if (r.effect === "allow") return false;
    const parts = split(r.command);
    if (parts === undefined) return false;
    const named = parts.tool.includes("*") ? family.some((t) => globMatch(parts.tool, `tool:${t}`)) : family.includes(parts.tool.slice("tool:".length));
    return named && holds(r.where, s, NOTHING_RESOLVED);
  });
  if (applicable.length === 0) return undefined;
  const env = envOf(ctx.platform);
  const fold = foldFor(env.platform);
  const cwd = cwdOf(ctx, env);
  const spelled = spellingOf(tool, input, ctx, env, cwd);
  const lexical = spelled === null ? [] : applicable.map((r) => lexicalCached(split(r.command)!.path, cwd, ctx.home, env));
  const real = await resolveFolders(new Set(lexical.flatMap((l) => (l.folder === undefined ? [] : [l.folder]))), env);
  let ask: PathRuleHit | undefined;
  for (const [i, r] of applicable.entries()) {
    // The card's command: the first hit target no remembered allow lifts (else the first hit).
    let command: string | undefined;
    let lifted: boolean;
    if (spelled === null) {
      // A path that does not normalise has no resolved file to remember: never lifted.
      command = `tool:${tool}(${ctx.text})`;
      lifted = false;
    } else {
      const l = lexical[i]!;
      const p = patternCached(l, l.folder === undefined ? undefined : real.get(l.folder), env, fold);
      lifted = true;
      for (const views of spelled.targets) {
        const hit = views.find((v) => [v.cli, v.real, ...(v.walked === undefined ? [] : [v.walked])].some((x) => reaches(p, fold(x), spelled.search, env)));
        if (hit === undefined) continue;
        const t = targetOf(hit);
        const named = `tool:${tool}(${t.path})`;
        const covered = t.liftable && set.lifts(r, named, s);
        if (command === undefined || (lifted && !covered)) command = named;
        lifted &&= covered;
      }
    }
    if (command === undefined) continue;
    if (r.effect === "deny") return { effect: "deny", rule: r, command };
    if (ask === undefined && !lifted) ask = { effect: "ask", rule: r, command };
  }
  return ask;
}
