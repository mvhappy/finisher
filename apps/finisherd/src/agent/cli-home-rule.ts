// The CLI's own home as a set of paths and the `cliHome` rule built from it (spec §7.4,
// §8.6.1; plan 7D Task 19): no file system access and no native code, so the guard's native
// probes (`test/agent-cli-paths-native.test.ts`) run without fin-node. `cli-home.ts` resolves
// the home and re-exports these.
import { pathForPlatform as pathOf } from "./platform-path.ts";
import type { Harness } from "@finisher/contracts";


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
  /** Credential/state files whose inode the guard protects too (`protectedFiles`), resolved. */
  readonly credentials?: readonly string[];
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
  return [join(home, ".claude"), join(home, ".codex"), ...anthropicConfig(home, platform, parent), ...stateDirs(home, platform, parent), ...named];
}

/**
 * Claude Code's second sign-in store (review 7D opt2 B1; 2.1.321 `M()`): `ANTHROPIC_CONFIG_DIR`,
 * else `$XDG_CONFIG_HOME/anthropic`, else `~/.config/anthropic`; on Windows `%APPDATA%\Anthropic`.
 * It holds `credentials/<profile>.json` and the federation cache, so a Console-profile sign-in's
 * token lives here, outside `~/.claude`.
 */
function anthropicConfig(home: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv): string[] {
  const { join } = pathOf(platform);
  const set = parent.ANTHROPIC_CONFIG_DIR;
  if (set !== undefined && set !== "") return [set];
  if (platform === "win32") {
    const appData = parent.APPDATA;
    return appData !== undefined && appData !== "" ? [join(appData, "Anthropic")] : [join(home, "AppData", "Roaming", "Anthropic")];
  }
  const xdg = parent.XDG_CONFIG_HOME;
  return [xdg !== undefined && xdg !== "" ? join(xdg, "anthropic") : join(home, ".config", "anthropic")];
}

/**
 * Claude Code's state paths per OS (review 7D opt2 S5; 2.1.321's env-paths `claude-cli`): Linux
 * `~/.cache/claude-cli-nodejs` and `~/.local/state/claude`; macOS `~/Library/Caches/...` and
 * `~/Library/Logs/...`; Windows `%LOCALAPPDATA%\claude-cli-nodejs\{Cache,Config,Data,Log}`.
 */
function stateDirs(home: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv): string[] {
  const { join } = pathOf(platform);
  if (platform === "darwin") return [join(home, "Library", "Caches", "claude-cli-nodejs"), join(home, "Library", "Logs", "claude-cli-nodejs")];
  if (platform === "win32") {
    const local = parent.LOCALAPPDATA !== undefined && parent.LOCALAPPDATA !== "" ? parent.LOCALAPPDATA : join(home, "AppData", "Local");
    return ["Cache", "Config", "Data", "Log"].map((d) => join(local, "claude-cli-nodejs", d));
  }
  return [join(home, ".cache", "claude-cli-nodejs"), join(home, ".local", "state", "claude")];
}

/**
 * The credential and state files whose **identity** the guard protects (review 7D codex-o S1:
 * a hardlink alias has the credential's inode but a path outside every root), by fixed name under
 * `home`: Claude Code's `.credentials.json`, `~/.claude.json`, Codex's `auth.json`, and the same
 * under a config dir `CLAUDE_CONFIG_DIR`/`CODEX_HOME` names. Profile-named files under the
 * Anthropic store's `credentials/` cannot be enumerated without reading the home, so they stay
 * guarded by path (their directory is a root) but not by identity.
 */
export function protectedFiles(home: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv, cwd: string = process.cwd()): string[] {
  const { join, resolve } = pathOf(platform);
  const claudeDir = parent.CLAUDE_CONFIG_DIR !== undefined && parent.CLAUDE_CONFIG_DIR !== "" ? resolve(cwd, parent.CLAUDE_CONFIG_DIR) : join(home, ".claude");
  const codexDir = parent.CODEX_HOME !== undefined && parent.CODEX_HOME !== "" ? resolve(cwd, parent.CODEX_HOME) : join(home, ".codex");
  return [join(claudeDir, ".credentials.json"), join(home, ".claude.json"), join(codexDir, "auth.json")]; // GUARD-STAT-ONLY (identity, never opened)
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
   * Never read, though inside `read` (review 7D opt2 nit): `plugins/data/` (`${CLAUDE_PLUGIN_DATA}`,
   * each plugin's persistent data, may hold its secrets) and `plugins/marketplaces/` (git checkouts
   * whose `.git/config` may hold a tokenised remote URL). 2.1.321: `~/.claude/plugins/{data,marketplaces}/`.
   */
  readonly readExcluded?: readonly string[];
  /** Read and write: that `projects/` folder's `memory/` (auto memory). */
  readonly write: readonly string[];
  /** Files whose inode is protected too: a hardlink alias anywhere to one is denied (`CliHome.credentials`). */
  readonly credentials: readonly string[];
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
  const credentials = h.credentials ?? [];
  if (h.harness !== "claudeCode") return { home: h.home, roots, prefixes, credentials, read: [], write: [] };
  const project = dirs.map((d) => join(d, "projects", encodeProjectPath(workspace)));
  return {
    home: h.home,
    roots,
    prefixes,
    credentials,
    read: [...dirs.flatMap((d) => [join(d, "skills"), join(d, "plugins")]), ...project],
    readExcluded: dirs.flatMap((d) => [join(d, "plugins", "data"), join(d, "plugins", "marketplaces")]),
    write: project.map((d) => join(d, "memory")),
  };
}
