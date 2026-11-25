// Portable names of file-tool targets (#687 P1; spec §7.3 "Portable remembered paths"). A
// remembered `project` allow naming a host-absolute path lifts nothing on another machine and
// leaks this one's layout (#672), so a file of the session's project is remembered there by its
// portable name instead: `tool:<Tool>(${project}/<relative>)` (contracts `PortableCommand`),
// which every server reads against its own folder of the project.
//
// - **Naming.** A target's portable name is its kernel-resolved real path (`path-rules.ts`
//   `RequestPaths.targets`, the lift key) taken under the project folder's real path, the
//   relative part spelled with `/` as the file system spells it. None for a target that resolves
//   outside the project (a link out of it included), the project folder itself, a project
//   state name at any depth (`PROJECT_STATE`: `.finisher`, `assets`, the project, rules and
//   remembered files, and anything under them; a nested project's too), or anything in a session's
//   workspace (`workspace/<session>/…`: P4, #671), nor for a name the portable form cannot hold
//   exactly (a `*`, a character outside `RuleCommand`'s charset, past 200 characters). A project
//   whose real path holds a `*` (the one glob character) is **unmapped**: nothing in it is named,
//   and its portable rules match nothing.
// - **Case.** The target is taken under the project as the platform compares paths (`foldFor`:
//   Windows and macOS fold, Linux compares exactly), as the lift names compare; the state and
//   workspace names are matched folded everywhere (they only ever name less).
// - **Cards.** A card's subject carries the portable name its decision computed (`portable`);
//   `remember-scopes.ts` offers `project` again for it (`cardPortable`), and `remember.ts`
//   recomputes it from the card's host path at answer time (`portableAt`): a file moved or linked
//   since is refused `project`.
// - **Denies.** A remembered portable deny applies as an exact path rule of this server's project
//   folder's real path (`expandPortable`, `projectRealOf`: resolved again after `RESOLVE_TTL_MS`,
//   so a re-pointed project link is seen within about 5 s); none for an unmapped project. A
//   listing names it as written (`originOf`). A portable allow is never expanded: it lifts only
//   by its portable name, for the session's own project (`rules.ts`).
import { PortableCommand, type Rule } from "@finisher/contracts";
import { realpathSync } from "node:fs";
import { Schema } from "effect";
import { PROJECT_STATE } from "../project-state.ts";
import { envOf, foldFor, kernelPath, type PathEnv } from "./cli-kernel.ts";
import { hostPathOf } from "./host-paths.ts";
import { RESOLVE_TTL_MS } from "./path-folders.ts";

/** The root token (contracts `PORTABLE_PROJECT`). */
const TOKEN = "${project}";
const isPortableCommand = Schema.is(PortableCommand);
const STATE: ReadonlySet<string> = new Set(PROJECT_STATE.map((s) => s.toLowerCase()));

/** Whether `command` is in the portable form (contracts `PortableCommand`). */
export const isPortable = (command: string): boolean => command.length <= 200 && isPortableCommand(command);

/** A path spelled with `/` (Windows), and on macOS without the data volume's `/System/Volumes/Data` (as `foldFor` folds it). */
const slashed = (p: string, platform: NodeJS.Platform) =>
  platform === "win32" ? p.replaceAll("\\", "/") : platform === "darwin" && /^\/system\/volumes\/data(\/|$)/i.test(p) ? p.slice("/System/Volumes/Data".length) || "/" : p;

/** `${project}/<relative>` of `real` under `projectReal` (both kernel paths), or none (module docs). */
export function portablePath(real: string, projectReal: string, platform: NodeJS.Platform): string | undefined {
  // An unmapped project (module docs): a `*` in its real path would be read as a glob.
  if (projectReal.includes("*")) return undefined;
  const fold = foldFor(platform);
  const target = slashed(real, platform);
  let root = slashed(projectReal, platform);
  while (root.length > 1 && root.endsWith("/")) root = root.slice(0, -1);
  const prefix = root === "/" ? "/" : `${root}/`;
  // The project's own spelling, compared as the platform compares (a form that changes length under folding names nothing).
  if (target.length <= prefix.length || fold(target.slice(0, prefix.length)) !== fold(prefix)) return undefined;
  const rel = target.slice(prefix.length);
  const segments = rel.split("/");
  if (segments.some((s) => s === "" || s === "." || s === "..")) return undefined;
  const folded = segments.map((x) => x.normalize("NFC").toLowerCase());
  // A state name at any depth (a nested project's too), and any session's workspace.
  if (folded.some((x) => STATE.has(x)) || (folded[0] === "workspace" && segments.length > 1)) return undefined;
  return `${TOKEN}/${rel}`;
}

/** `tool:<tool>(${project}/<relative>)` when the portable form holds it exactly (no `*`), else none. */
export function portableName(tool: string, real: string, projectReal: string, platform: NodeJS.Platform): string | undefined {
  const path = portablePath(real, projectReal, platform);
  if (path === undefined || path.includes("*")) return undefined;
  const name = `tool:${tool}(${path})`;
  return isPortable(name) ? name : undefined;
}

/** A card's tool part (`tool:<Tool>`), when it is `tool:<Tool>(…)`. */
const toolOf = (command: string): string | undefined => {
  const open = command.indexOf("(");
  return command.startsWith("tool:") && open > 0 ? command.slice(0, open) : undefined;
};

/**
 * The portable name a card's subject carries (`portable`), when it fits the card: the portable
 * form, no `*`, the card's own tool, and a card naming a host-absolute path. Else none.
 */
export function cardPortable(subject: unknown, command: string): string | undefined {
  const p = (subject as { portable?: unknown } | null)?.portable;
  if (typeof p !== "string" || !isPortable(p) || p.includes("*") || hostPathOf(command) === undefined) return undefined;
  const tool = toolOf(command);
  return tool !== undefined && toolOf(p) === tool ? p : undefined;
}

/**
 * The portable name of a card's host path now (answer time, module docs): the path and the
 * project folder resolved as the kernel does, synchronously. None when either does not resolve,
 * or the command names no host-absolute path.
 */
export function portableAt(command: string, projectDir: string, platform: NodeJS.Platform | PathEnv = process.platform): string | undefined {
  const path = hostPathOf(command);
  const tool = toolOf(command);
  if (path === undefined || tool === undefined) return undefined;
  const env = envOf(platform);
  const native = env.platform === "win32" ? path.replaceAll("/", "\\") : path;
  const real = kernelPath(env.path.normalize(native), env);
  const root = kernelPath(env.path.resolve(projectDir), env);
  return real === null || root === null ? undefined : portableName(tool.slice("tool:".length), real, root, env.platform);
}

/** The portable rule an expanded one stands for (`originOf`). */
const ORIGIN = new WeakMap<Rule, Rule>();

/**
 * A remembered portable deny as this server applies it (module docs): `${project}` replaced by
 * the project's real path; none when that path holds a `*` (unmapped). Any other rule (a
 * portable allow included) as it is.
 */
export function expandPortable(rule: Rule, projectReal: string): Rule | undefined {
  if (rule.effect !== "deny" || !isPortable(rule.command)) return rule;
  if (projectReal.includes("*")) return undefined;
  const expanded: Rule = { ...rule, command: rule.command.replace(TOKEN, () => projectReal) };
  ORIGIN.set(expanded, rule);
  return expanded;
}

/** The rule as its file holds it: an expanded portable deny's portable form, any other rule itself. */
export const originOf = (rule: Rule): Rule => ORIGIN.get(rule) ?? rule;

/** Project folders' real paths, each kept `RESOLVE_TTL_MS` (module docs, "Denies"). */
const REALS = new Map<string, { readonly real: string | undefined; readonly at: number }>();
const REALS_MAX = 1_024;

/** `dir`'s real path (undefined: it does not resolve), resolved at most once per `RESOLVE_TTL_MS`. */
export function projectRealOf(dir: string, now = Date.now()): string | undefined {
  const hit = REALS.get(dir);
  if (hit !== undefined && now - hit.at < RESOLVE_TTL_MS) return hit.real;
  let real: string | undefined;
  try {
    real = realpathSync.native(dir);
  } catch {
    real = undefined;
  }
  if (REALS.size >= REALS_MAX) REALS.delete(REALS.keys().next().value!);
  REALS.set(dir, { real, at: now });
  return real;
}
