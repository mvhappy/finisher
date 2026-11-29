// Claude Code's `Read` deny rules for an instance whose CLI runs unconfined (Gitea #189, owner
// decision 2026-11-28, option (a) widened; residual `am-qb-bash-unconfined`). On the user's own
// home (O5) the CLI and its own `Bash` run outside Finisher's profile, so without these `Bash`
// could read server data (`auth/` with `local.key`), `~/.ssh`, `~/.aws` and the rest.
//
// - **One source:** the unconfined guard's roots (`cli-unconfined.ts`): the `agent` profile's
//   deny-read list (`sandboxAgentDenyRead`) for this session, minus the CLI home, each entry as
//   written and resolved. The same list Finisher's own file-tool guard refuses.
// - **Every spelling** (#262): each path as given, its NFC and NFD forms, and on macOS the
//   `/var`, `/tmp` and `/etc` vs `/private/…` aliases and each with and without the data volume's
//   `/System/Volumes/Data` (review B1: the file tools read through that firmlink too); each as itself (`Read(//p)`: a file entry
//   such as `~/.netrc`) and everything under it (`Read(//p/**)`).
// - **What they cover:** a `Read` deny is decided before auto mode's classifier and outranks any
//   `allow`; the CLI applies it to `Read`, `Glob` and `Grep`, and merges it into its own Bash
//   sandbox's `denyRead` (its settings schema says so). Verified on macOS 27 with 2.1.325, 2.1.327
//   and 2.1.330 (`mcp serve`'s real `Bash`): `cat`, `head`, `python3 open()` and `ls` of a denied
//   path are refused `Operation not permitted`, by either alias. Only while that sandbox is on:
//   without it `Bash` reads them all the same, and the per-version proof's canary read
//   (`bash-proof.ts`) is what lets an instance claim it.
// - **Holes** (`allowRead`, `sandbox.filesystem.allowRead`: "re-allow reading within denyRead
//   regions", 2.1.325 to 2.1.330): the session's own folders its shell needs, the profile's
//   `SESSION_READ` (`credential.json` for `fin`, `settings/`, `tmp/` for `TMPDIR`, `provider/`,
//   `git/`), each spelling. They lift the sandbox's deny only: `Read`, `Glob` and `Grep` stay
//   refused there (permission rules have no exceptions), so `tmp/` (`TMPDIR`) is a hole for `Bash`
//   alone. Written only with the sandbox keys.
// - **The CLI temporary directory** (`CLAUDE_CODE_TMPDIR`, `cli-tmp.ts`, judge 2026-11-29): outside
//   server data, so the file tools read the CLI's own temporary files there. Its parent
//   `fin-cli-<hash>/` (other sessions' folders) is in the shell's `denyRead`, the session's own in
//   `allowRead`/`allowWrite`; never a `Read` rule, so the file tools' protection between sessions
//   there rests on Finisher's guard (`cli-unconfined.ts`) and the calls that reach it.
// - **Not covered** (spec 7 §25.4): the user's own MCP servers and hooks, processes the CLI starts
//   outside `Bash` (`am-189-extensions`).
import { posix, win32 } from "node:path";
import { finError } from "../../errors.ts";
import type { CliHomeRule } from "../cli-home.ts";
import { rulePathOf } from "../cli/rule-path.ts";

/** What the rules are made of: the roots refused, the shell's holes in them. */
export interface ReadDenyPaths {
  readonly roots: readonly string[];
  readonly holes: readonly string[];
  /** Refused to the shell only (`sandbox.filesystem.denyRead`): the CLI temporary directories' parent (#189). */
  readonly shellDeny?: readonly string[];
  /** Written by the shell (`sandbox.filesystem.allowWrite`): the session's own CLI temporary directory. */
  readonly shellWrite?: readonly string[];
}

/** The settings' parts: `permissions.deny` rules and the shell's `sandbox.filesystem` lists. */
export interface ReadDeny {
  readonly rules: readonly string[];
  readonly allowRead: readonly string[];
  readonly denyRead?: readonly string[];
  readonly allowWrite?: readonly string[];
}

/** macOS's firm links: `/var`, `/tmp`, `/etc` are `/private/…`. */
const ALIASED = ["/var", "/tmp", "/etc"] as const;

/** `p`'s other name on macOS, if it has one (whole components only). */
function alias(p: string): string | undefined {
  for (const a of ALIASED) {
    if (p === a || p.startsWith(`${a}/`)) return `/private${p}`;
    const priv = `/private${a}`;
    if (p === priv || p.startsWith(`${priv}/`)) return p.slice("/private".length);
  }
  return undefined;
}

/** Every spelling of `p` the CLI may match (module docs), as given first, deduplicated. */
export function pathSpellings(p: string, os: NodeJS.Platform): string[] {
  const norm = (os === "win32" ? win32 : posix).normalize(p);
  const named = [p, ...(norm === p ? [] : [norm])];
  const aliased = os === "darwin" ? darwinSpellings(named) : named;
  return [...new Set(aliased.flatMap((n) => [n, n.normalize("NFC"), n.normalize("NFD")]))];
}

/** The data volume every user path is reachable through on macOS (`mounts.ts` `foldFor`). */
const DATA_VOLUME = "/System/Volumes/Data";

/** `p` without a leading `/System/Volumes/Data` (any case, whole components), or undefined. */
const offDataVolume = (p: string): string | undefined => (/^\/system\/volumes\/data(\/|$)/i.test(p) ? p.slice(DATA_VOLUME.length) || "/" : undefined);

/**
 * macOS's spellings (review B1): with and without the data volume's `/System/Volumes/Data` (its
 * firmlinks name `/Users`, `/private`, `/Volumes`, `/opt`, … there too; Seatbelt folds it for
 * `Bash`, the CLI's permission matcher does not for `Read`), and the `/private` aliases.
 */
function darwinSpellings(named: readonly string[]): string[] {
  const defined = (x: string | undefined): x is string => x !== undefined;
  const base = named.flatMap((n) => [n, offDataVolume(n)].filter(defined));
  const aliased = [...new Set(base.flatMap((n) => [n, alias(n)].filter(defined)))];
  return [...new Set([...aliased, ...aliased.filter((n) => offDataVolume(n) === undefined).map((n) => (n === "/" ? DATA_VOLUME : `${DATA_VOLUME}${n}`))])];
}

const unwritable = (why: string, fix = "move server data, or the home folder, to a local path with no backslash or control character (on Windows, not a network share)") =>
  finError("PROVIDER_UNAVAILABLE", `Claude Code's reads of server data and your credential files cannot be denied (${why})`, { harness: "claudeCode", reason: "readDenyUnwritable" }, fix);

/** The rules and holes of `p` (module docs). Throws `PROVIDER_UNAVAILABLE` (`readDenyUnwritable`) for a path the rules cannot spell. */
export function claudeReadDeny(p: ReadDenyPaths, os: NodeJS.Platform): ReadDeny {
  const rules = new Set<string>();
  for (const root of p.roots) {
    for (const s of pathSpellings(root, os)) {
      const r = rulePathOf(s, os);
      if ("why" in r) throw unwritable(r.why);
      // `//` alone (a root of `/`) is no path to put `/**` after.
      rules.add(`Read(${r.path})`);
      rules.add(`Read(${r.path === "//" ? "//**" : `${r.path}/**`})`);
    }
  }
  const spelt = (ps: readonly string[]) => [...new Set(ps.flatMap((h) => pathSpellings(h, os)))];
  return {
    rules: [...rules],
    allowRead: spelt(p.holes),
    ...(p.shellDeny === undefined || p.shellDeny.length === 0 ? {} : { denyRead: spelt(p.shellDeny) }),
    ...(p.shellWrite === undefined || p.shellWrite.length === 0 ? {} : { allowWrite: spelt(p.shellWrite) }),
  };
}

/**
 * `holes` as `sandbox.filesystem.allowRead` takes them, written as plain paths (review S3): only
 * when the sandbox keys are written (re-check 5). Throws `PROVIDER_UNAVAILABLE`
 * (`readDenyUnwritable`) for one the sandbox could read as a glob.
 */
export function writableHoles(holes: readonly string[]): readonly string[] {
  if (holes.some((h) => /[[\]*?]/.test(h))) {
    throw unwritable("a [, ], * or ? in a folder of the session's own", "move server data to a path with no [, ], * or ? in it, or turn off agents.claudeCode.bashSandbox");
  }
  return holes;
}

/**
 * The session's paths from its CLI-home rule's unconfined guard. Throws `PROVIDER_UNAVAILABLE`
 * (`readDenyUnwritable`) with none (review S4): an unconfined instance never starts without them.
 */
export function sessionReadDenyPaths(rule: Pick<CliHomeRule, "unconfined"> | undefined): ReadDenyPaths {
  const g = rule?.unconfined;
  if (g === undefined) throw unwritable("the session's deny-read list is not known");
  // The CLI temporary directories' parent is the guard's root and the shell's denyRead, never a
  // `Read` rule (#189, judge 2026-11-29): the session's own folder there stays readable to `Read`.
  const parent = new Set(g.cliTmp?.parent ?? []);
  return {
    roots: g.roots.filter((r) => !parent.has(r)),
    holes: g.shell,
    ...(g.cliTmp === undefined ? {} : { shellDeny: g.cliTmp.parent, shellWrite: g.cliTmp.own }),
  };
}
