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
// - **Searches above a rule:** a search whose root is the rule's folder or above it, or lies
//   under the rule's literal prefix, reaches what the rule names and is matched. A pattern that
//   starts with `*` has no folder: it holds for searches only by their root's own name.
// - **Fail closed:** a request whose path does not normalise (`spell` refuses it, no path where
//   one is needed, an unknown workspace) meets every path rule of its family that holds.
//
// Shell commands (`tool:Bash(…)`) are not file tools: their rules match the command's text, a
// best effort (spec §7.4). A swap of a link after the decision is the race the module docs of
// `cli-paths.ts` describe.
import type { Rule, Session } from "@finisher/contracts";
import { cliResolve, globRoot, kernelPath, type Spelled, spell, within } from "./cli-paths.ts";
import { envOf, foldFor, type PathEnv } from "./cli-kernel.ts";
import { globMatch } from "./glob.ts";
import { holds, NOTHING_RESOLVED, RuleSet } from "./rules.ts";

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
}

/** The path rule a request meets. */
export interface PathRuleHit {
  readonly effect: "deny" | "ask";
  readonly rule: Rule;
  /** The name it was decided on: `tool:<Tool>(<path as the CLI opens it>)`, or `tool:<Tool>`. */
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

/** A rule's path pattern, normalised (module docs): its patterns and the folders it names, folded. */
interface Pattern {
  readonly globs: readonly string[];
  /** The folders before the first `*` (or the path itself without one); none for a leading `*`. */
  readonly folders: readonly string[];
  /** The literal prefixes up to the first `*`, for a search under them; none without a `*`. */
  readonly prefixes: readonly string[];
}

function patternOf(raw: string, cwd: string | undefined, home: string | undefined, env: PathEnv, fold: (x: string) => string): Pattern {
  const t = raw.trim();
  const star = t.indexOf("*");
  const own: Pattern = { globs: [fold(t)], folders: [], prefixes: [] };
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
  const rest = star < 0 ? "" : t.slice(cut + 1);
  const relative = dirText === "" || !(env.path.isAbsolute(dirText) || dirText === "~" || dirText.startsWith("~/"));
  if ((relative && cwd === undefined) || ((dirText === "~" || dirText.startsWith("~/")) && home === undefined)) return own;
  const textual = cliResolve(dirText === "" ? "." : dirText, cwd ?? "/", home ?? "", env);
  if (textual === null) return own;
  const dirs = [textual, kernelPath(textual, env)].filter((d): d is string => d !== null);
  const sep = env.path.sep;
  const join = (d: string, r: string) => (r === "" ? d : d.endsWith(sep) ? d + r : d + sep + r);
  const uniq = (xs: string[]) => [...new Set(xs)];
  return {
    globs: uniq([fold(t), ...dirs.map((d) => fold(join(d, rest)))]),
    folders: uniq(dirs.map(fold)),
    prefixes: star < 0 ? [] : uniq(dirs.map((d) => fold((d.endsWith(sep) ? d : d + sep) + rest.slice(0, rest.indexOf("*"))))),
  };
}

/** How a request names its path: the spellings to match, and whether it searches. */
type Spelling = { readonly views: readonly Spelled[]; readonly search: boolean } | null;

function spellingOf(tool: string, input: unknown, ctx: PathRuleContext, env: PathEnv, cwd: string | undefined): Spelling {
  if (cwd === undefined) return null;
  const read = READS[tool];
  if (read === undefined) {
    const v = WRITE_FIELDS.map((k) => field(input, k)).find((x) => x !== undefined && x !== null && x !== "");
    const s = v === undefined ? null : spell(v, cwd, ctx.requestHome, env);
    return s === null ? null : { views: [s], search: false };
  }
  const v = field(input, read.field);
  if (!read.search) {
    const s = v === undefined || v === null ? null : spell(v, cwd, ctx.requestHome, env);
    return s === null ? null : { views: [s], search: false };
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
  return { views, search: true };
}

/** Whether one normalised pattern reaches one folded view (module docs). */
function reaches(p: Pattern, view: string, search: boolean, env: PathEnv): boolean {
  if (p.globs.some((g) => globMatch(`tool:(${g})`, `tool:(${view})`))) return true;
  if (!search) return false;
  if (p.folders.some((f) => within(f, view, env))) return true;
  const sep = env.path.sep;
  const under = view.endsWith(sep) ? view : view + sep;
  return p.prefixes.some((x) => under.startsWith(x));
}

/**
 * The path rule (module docs) that decides a file-tool request, deny before ask and an ask by
 * layer (`RuleSet`'s order), or undefined: none applies, or `tool` is no file tool.
 */
export function pathRuleHit(rules: readonly Rule[], s: Session, tool: string, input: unknown, ctx: PathRuleContext): PathRuleHit | undefined {
  const family = familyOf(tool, ctx.writeTools);
  if (family === undefined) return undefined;
  const applicable = new RuleSet(rules).rules.filter((r) => {
    if (r.effect === "allow") return false;
    const parts = split(r.command);
    return parts !== undefined && family.some((t) => globMatch(parts.tool, `tool:${t}`)) && holds(r.where, s, NOTHING_RESOLVED);
  });
  if (applicable.length === 0) return undefined;
  const env = envOf(ctx.platform);
  const fold = foldFor(env.platform);
  let cwd: string | undefined;
  if (ctx.workspace !== undefined) {
    try {
      cwd = env.realpath(ctx.workspace);
    } catch {
      cwd = ctx.workspace;
    }
  }
  const spelled = spellingOf(tool, input, ctx, env, cwd);
  let ask: PathRuleHit | undefined;
  for (const r of applicable) {
    let command: string | undefined;
    if (spelled === null) command = `tool:${tool}`;
    else {
      const p = patternOf(split(r.command)!.path, cwd, ctx.home, env, fold);
      const hit = spelled.views.find((v) => [v.cli, v.real, ...(v.walked === undefined ? [] : [v.walked])].some((x) => reaches(p, fold(x), spelled.search, env)));
      if (hit !== undefined) command = `tool:${tool}(${hit.cli})`;
    }
    if (command === undefined) continue;
    if (r.effect === "deny") return { effect: "deny", rule: r, command };
    ask ??= { effect: "ask", rule: r, command };
  }
  return ask;
}
