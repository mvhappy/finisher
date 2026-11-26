// Portable names of file-tool targets (#687 P1, P4; spec §7.3 "Portable remembered paths"). A
// remembered `project` allow naming a host-absolute path lifts nothing on another machine and
// leaks this one's layout (#672), so a file of the session's project is remembered there by its
// portable name instead: `tool:<Tool>(${project}/<relative>)` (contracts `PortableCommand`),
// which every server reads against its own folder of the project; a file of the requesting
// session's own workspace by `tool:<Tool>(${workspace}/<relative>)` (P4, #671), which every
// server reads against the requesting session's workspace, in every session of the project; a
// file under a linked folder or a library this server maps by `tool:<Tool>(${folder:<id>}/<relative>)`
// or `${library:<id>}` (P5; `portable-roots.ts`: naming, bindings, denies), the project first.
//
// - **Naming.** A target's portable name is its kernel-resolved real path (`path-rules.ts`
//   `RequestPaths.targets`, the lift key) taken under the project folder's real path, the
//   relative part spelled with `/` as the file system spells it. None for a target that resolves
//   outside the project (a link out of it included), the project folder itself, a project
//   state name at any depth (`PROJECT_STATE`: `.finisher`, `assets`, the project, rules and
//   remembered files, and anything under them; a nested project's too), or anything in a
//   session's workspace (a `workspace` segment followed by another, at any depth, so a nested
//   project's sessions too: P4, #671), nor for a name the portable form cannot hold exactly (a
//   `*`, a character outside `RuleCommand`'s charset, a segment of dots and spaces only or ending
//   in a dot or a space, a `:` (a Linux or macOS name; on Windows a stream or a drive, #717), a
//   Windows device name (`NUL`, `con.txt`; contracts `portableSegmentRefused`, #751), past 200
//   characters: such a card offers what a host-path card does). **`${workspace}`** (P4,
//   `portableNameIn`): a target at or under the requesting session's workspace real path (as the
//   decision takes it, only when it resolved) is named under it with the same segment checks, or
//   not at all: the workspace wins, never a `${project}` name (so a workspace folder linked inside
//   the project is no `${project}/<link target>/<session>/…`); one under the project's sessions
//   folder (`<project>/workspace` wherever it links: another session's, the shared folder) has
//   none, and a workspace at or above that folder's real path (a hand-made link, #763 O1) names
//   nothing in it; the session id never enters a name. A project
//   whose real path holds a `*` (the one glob character) is **unmapped**: nothing in it is named,
//   and its portable rules match nothing.
// - **Case.** The target is taken under the project as the platform compares paths (`foldFor`:
//   Windows and macOS fold, Linux compares exactly), as the lift names compare; the state and
//   workspace names are matched folded everywhere (they only ever name less).
// - **Cards.** A card's subject carries the portable name its decision computed (`portable`);
//   `remember-scopes.ts` offers `project` again for it (`cardPortable`), and `remember.ts`
//   recomputes it from the card's host path at answer time (`portableAt`): a file moved or linked
//   since is refused `project`; with the session's workspace (`<project>/workspace/<session>`,
//   its real path now) for a `${workspace}` name too; a workspace that is gone names with the
//   project root only (#763), one that fails otherwise nothing. That lookup runs off the event loop (#717), as a decision's: the
//   project folder through `resolveFolders` (so a re-pointed project link is seen within
//   `RESOLVE_TTL_MS` here too), the path and the workspace resolved by one path job
//   (`path-worker.ts`, #530); a folder or a path that fails or does not answer within its wait
//   (the job's bounds) names nothing, so `project` is refused.
// - **Denies.** A remembered portable deny stays as written in the rule layers, bound to its
//   project's folder (`bindPortable`); `path-rules.ts` resolves that folder off the event loop
//   with the rule folders (`resolveFolders`, the one lookup the portable names use too: a
//   re-pointed project link is seen within `RESOLVE_TTL_MS`, about 5 s) and matches the deny,
//   expanded exactly (`expandPortable`, never trimmed), as an exact path rule of the real path.
//   A folder that fails or does not answer in time holds the deny for its whole family, late (as
//   a rule folder that never answered); an unmapped project matches nothing. A portable allow is
//   never expanded: it lifts only by its portable name, for the session's own project (`rules.ts`).
//   A `${workspace}` deny is bound to no project folder (`isWorkspaceDeny`): `path-rule-folders.ts`
//   expands it against the requesting session's workspace at decision time.
import { PORTABLE_PROJECT, PORTABLE_WORKSPACE, PortableCommand, portableRootOf, portableSegmentRefused, portableTokenOf, type Rule } from "@finisher/contracts";
import { Schema } from "effect";
import { PROJECT_STATE } from "../project-state.ts";
import { envOf, foldFor, type PathEnv } from "./cli-kernel.ts";
import { hostPathOf } from "./host-paths.ts";
import { resolveFolders } from "./path-folders.ts";
import { pathWorker, type PathWorker } from "./path-worker.ts";
import { bindingFor, type MappedRoot, namingCandidates, type NamingRoot } from "./portable-roots.ts";
import { rulePath } from "./rule-path.ts";

/** A root token (contracts `PORTABLE_PROJECT`, `PORTABLE_WORKSPACE`, or `${folder:<id>}` / `${library:<id>}`, P5). */
export type PortableToken = string;
const isPortableCommand = Schema.is(PortableCommand);
const STATE: ReadonlySet<string> = new Set(PROJECT_STATE.map((s) => s.toLowerCase()));

/** Whether `command` is in the portable form (contracts `PortableCommand`). */
export const isPortable = (command: string): boolean => command.length <= 200 && isPortableCommand(command);

/** A path spelled with `/` (Windows), and on macOS without the data volume's `/System/Volumes/Data` (as `foldFor` folds it). */
const slashed = (p: string, platform: NodeJS.Platform) =>
  platform === "win32" ? rulePath(p, platform) : platform === "darwin" && /^\/system\/volumes\/data(\/|$)/i.test(p) ? p.slice("/System/Volumes/Data".length) || "/" : p;

/**
 * `real` relative to `rootReal` (both kernel paths) as the platform compares paths, spelled with
 * `/`: `""` for the root itself, undefined outside it (a form that changes length under folding
 * names nothing).
 */
function relativeTo(real: string, rootReal: string, platform: NodeJS.Platform): string | undefined {
  const fold = foldFor(platform);
  const target = slashed(real, platform);
  let root = slashed(rootReal, platform);
  while (root.length > 1 && root.endsWith("/")) root = root.slice(0, -1);
  if (fold(target) === fold(root)) return "";
  const prefix = root === "/" ? "/" : `${root}/`;
  if (target.length <= prefix.length || fold(target.slice(0, prefix.length)) !== fold(prefix)) return undefined;
  return target.slice(prefix.length);
}

/** `<token>/<relative>` of `real` under the root's real path `rootReal` (both kernel paths), or none (module docs). */
export function portablePath(real: string, rootReal: string, platform: NodeJS.Platform, token: PortableToken = PORTABLE_PROJECT): string | undefined {
  // An unmapped root (module docs): a `*` in its real path would be read as a glob.
  if (rootReal.includes("*")) return undefined;
  const rel = relativeTo(real, rootReal, platform);
  if (rel === undefined || rel === "") return undefined;
  const segments = rel.split("/");
  // Every segment named: not only dots and spaces, not ending in a dot or a space, none refused (a `:`, a Windows device name; contracts `PortableCommand`).
  if (segments.some((x) => /^[. ]*$/.test(x) || /[. ]$/.test(x) || portableSegmentRefused(x))) return undefined;
  const folded = segments.map((x) => x.normalize("NFC").toLowerCase());
  // A state name at any depth (a nested project's too), and a session's workspace at any depth.
  if (folded.some((x, i) => STATE.has(x) || (x === "workspace" && i < folded.length - 1))) return undefined;
  return `${token}/${rel}`;
}

/** `tool:<tool>(<token>/<relative>)` when the portable form holds it exactly (no `*`), else none. */
export function portableName(tool: string, real: string, rootReal: string, platform: NodeJS.Platform, token: PortableToken = PORTABLE_PROJECT): string | undefined {
  const path = portablePath(real, rootReal, platform, token);
  if (path === undefined || path.includes("*")) return undefined;
  const name = `tool:${tool}(${path})`;
  return isPortable(name) ? name : undefined;
}

/**
 * The real paths a target is named under (module docs, "Naming"): the project folder's, the
 * requesting session's workspace's (`${workspace}`, P4), and the project's sessions folder's
 * (`<project>/workspace`, wherever it links: another session's folder there has no name).
 */
export interface PortableRoots {
  readonly project?: string;
  readonly workspace?: string;
  readonly sessions?: string;
  /** The mapped roots that may hold the target, with their real paths now (P5, `portable-roots.ts`). */
  readonly mapped?: readonly NamingRoot[];
}

/** `a` and `b` (both absolute) the same path as spelled: `/` separators, no trailing one, a Windows drive letter upper-cased. */
function samePath(a: string, b: string, platform: NodeJS.Platform): boolean {
  const norm = (p: string) => {
    const s = slashed(p, platform).replace(/^[a-z](?=:)/, (d) => d.toUpperCase());
    return s.length > 1 ? s.replace(/\/+$/, "") : s;
  };
  return norm(a) === norm(b);
}

/** A folder's depth: its components (a drive or `/` alone is 0). */
const depthOf = (p: string, platform: NodeJS.Platform): number => slashed(p, platform).split("/").filter((c) => c !== "" && !/^[A-Za-z]:$/.test(c)).length;

/**
 * A target's name under the mapped roots (P5, `portable-roots.ts` module docs): the deepest root
 * holding it by its registered path, ties to a library, then the root listed first (the older
 * folder); none when that root does not resolve, resolves elsewhere, or holds a `*`.
 */
function rootName(tool: string, real: string, mapped: readonly NamingRoot[], platform: NodeJS.Platform): string | undefined {
  const holding = mapped.map((m, i) => ({ m, i })).filter(({ m }) => relativeTo(real, m.root, platform) !== undefined);
  const best = holding.sort((a, b) => depthOf(b.m.root, platform) - depthOf(a.m.root, platform) || (a.m.kind === b.m.kind ? 0 : a.m.kind === "library" ? -1 : 1) || a.i - b.i)[0]?.m;
  if (best === undefined || best.real === undefined || best.real === null || best.root.includes("*") || !samePath(best.real, best.root, platform)) return undefined;
  return portableName(tool, real, best.real, platform, `\${${best.kind}:${best.id}}`);
}

/**
 * A target's portable name (module docs, "Naming"): the workspace wins, so a target at or under
 * the session's workspace gets its `${workspace}` name or none, never a `${project}` one; one
 * under the sessions folder (another session's, the shared folder) none; one under the project its
 * `${project}` name or none; else a mapped root's (P5). A workspace whose real path holds a `*` names nothing at all.
 */
export function portableNameIn(tool: string, real: string, roots: PortableRoots, platform: NodeJS.Platform): string | undefined {
  const { project, workspace, sessions, mapped } = roots;
  const inSessions = sessions !== undefined && relativeTo(real, sessions, platform) !== undefined;
  if (workspace !== undefined) {
    if (workspace.includes("*")) return undefined;
    // A workspace at or above the sessions folder (a hand-made link, #763 O1): nothing in that folder is named, another session's file included.
    if (inSessions && relativeTo(sessions, workspace, platform) !== undefined) return undefined;
    if (relativeTo(real, workspace, platform) !== undefined) return portableName(tool, real, workspace, platform, PORTABLE_WORKSPACE);
  }
  // Nothing in the sessions folder, the folder itself included (`relativeTo` gives "" for it).
  if (inSessions) return undefined;
  // Under the project: its `${project}` name or none, never a root's (P5: a folder mapped inside it changes no P1 name).
  if (project !== undefined && relativeTo(real, project, platform) !== undefined) return portableName(tool, real, project, platform);
  return mapped === undefined ? undefined : rootName(tool, real, mapped, platform);
}

/** A card's tool part (`tool:<Tool>`), when it is `tool:<Tool>(…)`. */
const toolOf = (command: string): string | undefined => {
  const open = command.indexOf("(");
  return command.startsWith("tool:") && open > 0 ? command.slice(0, open) : undefined;
};

/**
 * The portable name a card's subject carries (`portable`), when it fits the card: the portable
 * form, no `*`, the card's own tool, and either a card naming a host-absolute path or (P4) a
 * built-in card relative to the workspace's real path (`subject.workspace: "real"`) whose
 * `./<relative>` is the name's `${workspace}/<relative>`. Else none.
 */
export function cardPortable(subject: unknown, command: string): string | undefined {
  const s = subject as { portable?: unknown; workspace?: unknown } | null;
  const p = s?.portable;
  if (typeof p !== "string" || !isPortable(p) || p.includes("*")) return undefined;
  const tool = toolOf(command);
  if (tool === undefined || toolOf(p) !== tool) return undefined;
  if (hostPathOf(command) !== undefined) return p;
  // A built-in workspace card (`builtin/workspace-names.ts`): only the real workspace's, only its own file.
  const rel = command.slice(tool.length + 1, -1);
  if (s?.workspace !== "real" || !command.endsWith(")") || portableRootOf(p) !== "workspace" || !rel.startsWith("./")) return undefined;
  return p.slice(tool.length + 1 + PORTABLE_WORKSPACE.length + 1, -1) === rel.slice(2) ? p : undefined;
}

/**
 * The portable name of a card's host path now (answer time, module docs): the path, the project
 * folder and (P4) the session's workspace resolved as the kernel does, off the event loop and at
 * once. None when one does not resolve or answer within its wait, or the command names no
 * host-absolute path.
 */
export async function portableAt(command: string, projectDir: string, platform: NodeJS.Platform | PathEnv = process.platform, workspaceDir?: string): Promise<string | undefined> {
  return (await portableNowAt(command, projectDir, platform, workspaceDir))?.name;
}

/** A card's portable name at answer time, and (P5) the binding of the root it names, from the same snapshot of the mapped roots. */
export interface PortableNow {
  readonly name: string;
  readonly binding?: string;
}

/** `portableAt`, under the mapped roots `roots` too (P5), with the binding of the root the name names; the path job runs on `worker` (default this finisherd's). */
export async function portableNowAt(command: string, projectDir: string, platform: NodeJS.Platform | PathEnv = process.platform, workspaceDir?: string, roots: readonly MappedRoot[] = [], worker?: PathWorker): Promise<PortableNow | undefined> {
  const path = hostPathOf(command);
  const tool = toolOf(command);
  if (path === undefined || tool === undefined) return undefined;
  const env = envOf(platform);
  const target = env.path.normalize(env.platform === "win32" ? path.replaceAll("/", "\\") : path);
  const dir = env.path.resolve(projectDir);
  const ws = workspaceDir === undefined ? undefined : env.path.resolve(workspaceDir);
  const sessionsDir = env.path.join(dir, "workspace");
  const candidates = namingCandidates(roots, target, env.platform);
  // The target and the workspace in one path job, off the event loop (`path-job.ts` `NamingJob`):
  // the workspace as a decision takes it (`session-workspace.ts` `workspaceCwd`), its real path now.
  // One that is gone names with the project root only (#763: the sessions folder and the refused
  // `workspace` segment keep other sessions' files unnamed); one that fails otherwise names nothing.
  const job = { workspace: dir, platform: typeof platform === "string" ? platform : process.platform, naming: { target, ...(ws === undefined ? {} : { workspace: ws }) } };
  const [found, answer] = await Promise.all([resolveFolders(new Set([dir, sessionsDir, ...candidates.map((c) => c.root)]), env), (worker ?? pathWorker()).run(job, platform)]);
  const project = found.get(dir);
  const sessions = found.get(sessionsDir);
  const named = answer.named;
  // A sessions folder that never answered is unknown: nothing is named (one that fails, `null`, excludes nothing).
  if (named === undefined || !named.ok || project === undefined || project === null || sessions === undefined) return undefined;
  const { real, workspace } = named;
  if (real === null) return undefined;
  const mapped = candidates.map((c) => ({ kind: c.kind, id: c.id, root: c.root, real: found.get(c.root) }));
  const name = portableNameIn(tool.slice("tool:".length), real, { project, ...(workspace === undefined ? {} : { workspace }), ...(sessions === null ? {} : { sessions }), mapped }, env.platform);
  if (name === undefined) return undefined;
  const binding = bindingFor(roots, name);
  return binding === undefined ? { name } : { name, binding };
}

/** The portable rule an expanded one stands for (`originOf`). */
const ORIGIN = new WeakMap<Rule, Rule>();

/**
 * A remembered portable deny as this server applies it (module docs): its root token replaced by
 * the root's real path (the project's, or for `${workspace}` the requesting session's
 * workspace's); none when that path holds a `*` (unmapped). Any other rule (a portable allow
 * included) as it is.
 */
export function expandPortable(rule: Rule, rootReal: string): Rule | undefined {
  if (rule.effect !== "deny" || !isPortable(rule.command)) return rule;
  if (rootReal.includes("*")) return undefined;
  const token = portableTokenOf(rule.command);
  const expanded: Rule = { ...rule, command: rule.command.replace(token, () => rootReal) };
  ORIGIN.set(expanded, rule);
  return expanded;
}

/** Whether `rule` is a remembered `${workspace}` deny (P4): matched against the requesting session's workspace, never bound to a project folder (`path-rule-folders.ts`). */
export const isWorkspaceDeny = (rule: Rule): boolean => rule.effect === "deny" && isPortable(rule.command) && portableRootOf(rule.command) === "workspace";

/** The rule as its file holds it: an expanded portable deny's portable form, any other rule itself. */
export const originOf = (rule: Rule): Rule => ORIGIN.get(rule) ?? rule;

/** The project folder a remembered portable deny is bound to (`rules.ts` `LayeredRules`), for `path-rules.ts`. */
const BOUND = new WeakMap<Rule, string>();

/** Binds a `${project}` portable deny to its project's folder (module docs, "Denies"), a `${folder:<id>}` or `${library:<id>}` one to its root's registered folder (P5). */
export function bindPortable(rule: Rule, projectDir: string): Rule {
  BOUND.set(rule, projectDir);
  return rule;
}

/** The project folder a portable deny is bound to; undefined for any other rule. */
export const portableDirOf = (rule: Rule): string | undefined => BOUND.get(rule);
