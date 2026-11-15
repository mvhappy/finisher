// The CLI's own home as a set of paths and the `cliHome` rule built from it (spec §7.4,
// §8.6.1; plan 7D Task 19): no file system access and no native code, so the guard's native
// probes (`test/agent-cli-paths-native.test.ts`) run without fin-node. `cli-home.ts` resolves
// the home and re-exports these.
import { posix, win32 } from "node:path";
import type { Harness } from "@finisher/contracts";

const pathOf = (platform: NodeJS.Platform) => (platform === "win32" ? win32 : posix);

/** Why a session of this harness cannot grant the CLI its home on this OS (module docs). */
export type Unconfinable = "O5" | "O10";

export interface CliHome {
  readonly harness: Harness;
  /** The CLI process's `HOME` (`cliEnv`): what a leading `~` in a tool's path names. */
  readonly home: string;
  /** The configuration directory (`~/.claude`, `$CLAUDE_CONFIG_DIR`, `~/.codex`, …), as written. */
  readonly dir: string;
  /** Every root of the home as written: `dir`, and Claude Code's `~/.claude.json` without the variable. */
  readonly roots: readonly string[];
  /** `roots` resolved (`realpath`; a missing one by its nearest existing ancestor): what the grant and the rule compare. */
  readonly real: readonly string[];
  /** The CLI process's grant: `real` and the CLI's state paths under `HOME`, resolved the same way. */
  readonly grant: readonly string[];
  /**
   * What the `cliHome` rule guards, whatever this session's harness (review 7D-3 S1): every known
   * CLI home and state path (`knownHomes`), as written and resolved, this one's roots among them.
   */
  readonly guarded: readonly string[];
  /** Paths guarded by name prefix (`~/.claude.json`, also its `.tmp.<pid>.<hex>` staging file), as written and resolved. */
  readonly prefixes: readonly string[];
  /** The home variables `finisherd`'s environment sets to a relative path (another CLI's; this one's refuses the start). */
  readonly relativeHomes?: readonly string[];
  /** Set where the session runs `direct` instead of granting the home (module docs). */
  readonly unconfinable?: Unconfinable;
}

/**
 * Every CLI home and state path Finisher knows under `home` (review 7D-3 S1): Claude Code's
 * `~/.claude` and state paths, Codex's `~/.codex`, and the homes `CLAUDE_CONFIG_DIR` and
 * `CODEX_HOME` name in `finisherd`'s environment. A session of one CLI reaches another's
 * credentials through its file tools as easily as its own (`~/.claude.json` is a prefix, `prefixes`).
 */
export function knownHomes(home: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv, cwd: string = process.cwd()): string[] {
  const { join, resolve } = pathOf(platform);
  // A relative one as `finisherd` would take it; `cliHomeRule` adds the workspace's reading (the CLI's).
  const named = [parent.CLAUDE_CONFIG_DIR, parent.CODEX_HOME].filter((v): v is string => v !== undefined && v !== "").map((v) => resolve(cwd, v));
  return [join(home, ".claude"), join(home, ".codex"), join(home, ".cache", "claude-cli-nodejs"), join(home, ".local", "state", "claude"), ...named];
}

/** The `cliHome` rule's paths for one instance (spec §7.4), each as written and as resolved. */
export interface CliHomeRule {
  /** The CLI process's `HOME`, which a leading `~` names (`cli-paths.ts` `cliResolve`). */
  readonly home: string;
  /** Every guarded root (`CliHome.guarded`): a path inside one is denied unless an exception below takes it. */
  readonly roots: readonly string[];
  /** Guarded by name prefix in their folder (`CliHome.prefixes`: `.claude.json*`). */
  readonly prefixes: readonly string[];
  /** Read: Claude Code's `skills/`, `plugins/` and `projects/<this session's encoded workspace>/`. */
  readonly read: readonly string[];
  /**
   * Never read, though inside `read`: `plugins/data/` (`${CLAUDE_PLUGIN_DATA}`, each plugin's
   * persistent data, which may hold its secrets; 2.1.321: `~/.claude/plugins/data/{id}/`).
   */
  readonly readExcluded?: readonly string[];
  /** Read and write: that `projects/` folder's `memory/` (auto memory). */
  readonly write: readonly string[];
}

/**
 * How Claude Code names a project folder under `projects/` (verified on 2.1.321, Task 19 Step 0:
 * every character but `[A-Za-z0-9]` becomes `-`). TODO(7D Task 18): a path whose name passes the
 * CLI's length limit is shortened by the CLI; the exception then matches nothing (denied).
 */
export function encodeProjectPath(p: string): string {
  return p.replace(/[^A-Za-z0-9]/g, "-");
}

/** The `cliHome` rule of an instance whose workspace (resolved, as the CLI sees its cwd) is `workspace`. */
export function cliHomeRule(h: CliHome, workspace: string, platform: NodeJS.Platform = process.platform): CliHomeRule {
  const { join } = pathOf(platform);
  const dirs = [...new Set([h.dir, h.real[0]!])];
  // A home variable set to a relative path, as the CLI takes it: inside its cwd, the workspace.
  const relative = (h.relativeHomes ?? []).map((v) => pathOf(platform).resolve(workspace, v));
  const roots = [...new Set([...h.roots, ...h.real, ...h.guarded, ...relative])];
  const prefixes = h.prefixes;
  if (h.harness !== "claudeCode") return { home: h.home, roots, prefixes, read: [], write: [] };
  const project = dirs.map((d) => join(d, "projects", encodeProjectPath(workspace)));
  return {
    home: h.home,
    roots,
    prefixes,
    read: [...dirs.flatMap((d) => [join(d, "skills"), join(d, "plugins")]), ...project],
    readExcluded: dirs.map((d) => join(d, "plugins", "data")),
    write: project.map((d) => join(d, "memory")),
  };
}
