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
  /** Small credential directories the guard enumerates for alias identities (`credentialScanDirs`). */
  readonly credentialDirs?: readonly { readonly dir: string; readonly depth: number; readonly prefix?: string }[];
  /** The store variables set to a relative path (the CLI takes each inside the workspace; `cliHomeRule` re-resolves them there). */
  readonly relativeEnv?: Readonly<Record<string, string>>;
  /** Set where the session runs `direct` instead of granting the home (module docs). */
  readonly unconfinable?: Unconfinable;
}

/**
 * Every directory that holds a CLI's credentials, **defaults always included** (review 7D
 * codexo-2 G1/G2/G4): Claude Code's config dir and `~/.config/anthropic` (and `$XDG_CONFIG_HOME/
 * anthropic`, `%APPDATA%\\Anthropic`), the Anthropic federation cache (default under each store,
 * and `CLAUDE_CODE_FEDERATION_CACHE_DIR`), Codex's home, and the per-OS state dirs; plus the dirs
 * the configured variables name, each trimmed and (when relative) resolved against `cwd`
 * (bundle `M`). `~/.claude.json` and its `.tmp.<pid>.<hex>` staging files are guarded by name
 * prefix (`prefixes`). The child's own environment drops these variables, so it falls back to the
 * defaults — which is why the defaults are always guarded.
 */
export function credentialStores(home: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv, cwd: string = process.cwd()): string[] {
  const { join } = pathOf(platform);
  const out = new Set<string>();
  const add = (p: string | undefined) => {
    if (p !== undefined) out.add(p);
  };
  add(join(home, ".claude"));
  add(configured(parent.CLAUDE_CONFIG_DIR, platform, cwd));
  add(join(home, ".codex"));
  add(configured(parent.CODEX_HOME, platform, cwd));
  const anthropic: string[] = [];
  if (platform === "win32") {
    anthropic.push(join(configured(parent.APPDATA, platform, cwd) ?? join(home, "AppData", "Roaming"), "Anthropic"));
  } else {
    anthropic.push(join(home, ".config", "anthropic"));
    const xdg = configured(parent.XDG_CONFIG_HOME, platform, cwd);
    if (xdg !== undefined) anthropic.push(join(xdg, "anthropic"));
  }
  const set = configured(parent.ANTHROPIC_CONFIG_DIR, platform, cwd);
  if (set !== undefined) anthropic.push(set);
  anthropic.forEach(add);
  for (const a of anthropic) add(join(a, "credentials", "federation"));
  add(configured(parent.CLAUDE_CODE_FEDERATION_CACHE_DIR, platform, cwd));
  stateDirs(home, platform, parent, cwd).forEach(add);
  return [...out];
}

/**
 * The small credential directories the guard enumerates for hardlink-alias identities (review 7D
 * codexo-2 G1): each with the depth to recurse. Claude/Codex config dirs at depth 1 (top-level
 * credential files, never `projects/`/`plugins/`), the Anthropic `credentials/` subdir at depth 2
 * (profile files and the federation subdir), the explicit federation cache at depth 1. Not the
 * state dirs (logs/caches, which can be large and hold no sign-in token).
 */
/**
 * The Anthropic sign-in store directories to **grant** the CLI process under the launcher (owner
 * 2026-11-15, for Console and federation sign-ins): `~/.config/anthropic` (and `$XDG_CONFIG_HOME/
 * anthropic`, `%APPDATA%\Anthropic`, `ANTHROPIC_CONFIG_DIR`) and `CLAUDE_CODE_FEDERATION_CACHE_DIR`.
 * `~/.claude`/`~/.codex`/state are granted elsewhere (`CliHome.grant`). The agent's file tools stay
 * refused by the guard.
 */
export function anthropicGrantDirs(home: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv, cwd: string = process.cwd()): string[] {
  const { join } = pathOf(platform);
  const out: string[] = [];
  if (platform === "win32") out.push(join(configured(parent.APPDATA, platform, cwd) ?? join(home, "AppData", "Roaming"), "Anthropic"));
  else {
    out.push(join(home, ".config", "anthropic"));
    const xdg = configured(parent.XDG_CONFIG_HOME, platform, cwd);
    if (xdg !== undefined) out.push(join(xdg, "anthropic"));
  }
  const set = configured(parent.ANTHROPIC_CONFIG_DIR, platform, cwd);
  if (set !== undefined) out.push(set);
  const fed = configured(parent.CLAUDE_CODE_FEDERATION_CACHE_DIR, platform, cwd);
  if (fed !== undefined) out.push(fed);
  return [...new Set(out)];
}

export function credentialScanDirs(home: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv, cwd: string = process.cwd()): { dir: string; depth: number; prefix?: string }[] {
  const { join } = pathOf(platform);
  const out = new Map<string, { depth: number; prefix?: string }>();
  const at = (dir: string | undefined, depth: number, prefix?: string) => {
    if (dir === undefined) return;
    const prev = out.get(dir);
    // A later unprefixed claim of the same directory widens it (drops the prefix).
    const keepPrefix = prev === undefined ? prefix : prefix !== undefined && prev.prefix !== undefined ? prefix : undefined;
    out.set(dir, keepPrefix === undefined ? { depth: Math.max(prev?.depth ?? 0, depth) } : { depth: Math.max(prev?.depth ?? 0, depth), prefix: keepPrefix });
  };
  // `~/.claude.json` and its `.tmp.<pid>.<hex>` staging files live in HOME: enumerate HOME top
  // level for that name prefix only (never all of HOME), to protect the staging file's inode.
  at(home, 1, ".claude.json");
  at(join(home, ".claude"), 1);
  at(configured(parent.CLAUDE_CONFIG_DIR, platform, cwd), 1);
  at(join(home, ".codex"), 1);
  at(configured(parent.CODEX_HOME, platform, cwd), 1);
  const anthropic: string[] = [];
  if (platform === "win32") anthropic.push(join(configured(parent.APPDATA, platform, cwd) ?? join(home, "AppData", "Roaming"), "Anthropic"));
  else {
    anthropic.push(join(home, ".config", "anthropic"));
    const xdg = configured(parent.XDG_CONFIG_HOME, platform, cwd);
    if (xdg !== undefined) anthropic.push(join(xdg, "anthropic"));
  }
  const set = configured(parent.ANTHROPIC_CONFIG_DIR, platform, cwd);
  if (set !== undefined) anthropic.push(set);
  for (const a of anthropic) at(join(a, "credentials"), 2);
  at(configured(parent.CLAUDE_CODE_FEDERATION_CACHE_DIR, platform, cwd), 1);
  return [...out].map(([dir, v]) => ({ dir, depth: v.depth, ...(v.prefix === undefined ? {} : { prefix: v.prefix }) }));
}

/** Every known CLI home and credential store Finisher guards (review 7D-3 S1, 7D codexo-2): the stores above, as roots. */
export function knownHomes(home: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv, cwd: string = process.cwd()): string[] {
  return credentialStores(home, platform, parent, cwd);
}

/**
 * A configured path variable as 2.1.321 reads it (bundle `M`, review 7D codexo-2 G2): trimmed, an
 * empty/unset one `undefined`; a relative value resolved against `cwd` (finisherd's, or the
 * workspace when `cliHomeRule` adds the CLI's own reading).
 */
function configured(value: string | undefined, platform: NodeJS.Platform, cwd: string): string | undefined {
  const t = value?.trim();
  if (t === undefined || t === "") return undefined;
  const { isAbsolute, resolve } = pathOf(platform);
  return isAbsolute(t) ? t : resolve(cwd, t);
}

/** Claude Code's state paths per OS (review 7D opt2 S5): Linux cache/state, macOS Library, Windows %LOCALAPPDATA%. */
function stateDirs(home: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv, cwd: string): string[] {
  const { join } = pathOf(platform);
  if (platform === "darwin") return [join(home, "Library", "Caches", "claude-cli-nodejs"), join(home, "Library", "Logs", "claude-cli-nodejs")];
  if (platform === "win32") {
    const local = configured(parent.LOCALAPPDATA, platform, cwd) ?? join(home, "AppData", "Local");
    return ["Cache", "Config", "Data", "Log"].map((d) => join(local, "claude-cli-nodejs", d));
  }
  return [join(home, ".cache", "claude-cli-nodejs"), join(home, ".local", "state", "claude")];
}

/**
 * The fixed-name credential files whose **identity** the guard protects (review 7D codex-o S1,
 * codexo-2 G1): `~/.claude.json`, and `.credentials.json`/`auth.json` under **both** the default
 * `~/.claude`/`~/.codex` **and** any configured dir. Dynamic files (the Anthropic store's
 * `credentials/<profile>.json`, the federation cache, Codex's other secrets) are covered by the
 * credential-store inventory (`cli-paths.ts`), which enumerates those small store directories.
 */
export function protectedFiles(home: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv, cwd: string = process.cwd()): string[] {
  const { join } = pathOf(platform);
  const out = new Set<string>([join(home, ".claude.json")]);
  for (const d of [join(home, ".claude"), configured(parent.CLAUDE_CONFIG_DIR, platform, cwd)]) if (d !== undefined) out.add(join(d, ".credentials.json")); // GUARD-STAT-ONLY (identity, never opened)
  for (const d of [join(home, ".codex"), configured(parent.CODEX_HOME, platform, cwd)]) if (d !== undefined) out.add(join(d, "auth.json")); // GUARD-STAT-ONLY (identity, never opened)
  return [...out];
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
  /** The small credential directories the guard enumerates for alias identities (`CliHome.credentialDirs`). */
  readonly credentialDirs: readonly { readonly dir: string; readonly depth: number; readonly prefix?: string }[];
  /**
   * Extra roots refused only while the session is **unconfined** (owner 2026-11-15, review 7D
   * opt2 S2 fixed): the sandbox profile's deny-read list (`~/.ssh`, keychains, …), the
   * server-data keys and other sessions. `permissions.ts` folds them into `roots` when the
   * request carries `unconfined`, since the CLI process is not in the OS sandbox then.
   */
  readonly unconfinedRoots?: readonly string[];
  /** Credential directories enumerated for identity only while unconfined (`<server-data>/auth`). */
  readonly unconfinedDirs?: readonly { readonly dir: string; readonly depth: number; readonly prefix?: string }[];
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
export function cliHomeRule(h: CliHome, workspace: string, platform: NodeJS.Platform = process.platform, unconfined?: { roots: readonly string[]; dirs: readonly { dir: string; depth: number }[] }): CliHomeRule {
  const { join } = pathOf(platform);
  const dirs = [...new Set([h.dir, h.real[0]!])];
  // A relative store variable as the CLI takes it: inside its cwd, the workspace (review 7D
  // codexo-2 G2). The stores and scan dirs are recomputed there and unioned with finisherd's.
  const rel = h.relativeEnv ?? {};
  const wsStores = Object.keys(rel).length === 0 ? [] : credentialStores(h.home, platform, rel, workspace);
  const wsDirs = Object.keys(rel).length === 0 ? [] : credentialScanDirs(h.home, platform, rel, workspace);
  const roots = [...new Set([...h.roots, ...h.real, ...h.guarded, ...wsStores])];
  const prefixes = h.prefixes;
  const credentials = h.credentials ?? [];
  const seen = new Set((h.credentialDirs ?? []).map((d) => d.dir));
  const credentialDirs = [...(h.credentialDirs ?? []), ...wsDirs.filter((d) => !seen.has(d.dir))];
  const uc = unconfined === undefined ? {} : { unconfinedRoots: unconfined.roots, unconfinedDirs: unconfined.dirs };
  if (h.harness !== "claudeCode") return { home: h.home, roots, prefixes, credentials, credentialDirs, read: [], write: [], ...uc };
  const project = dirs.map((d) => join(d, "projects", encodeProjectPath(workspace)));
  return {
    home: h.home,
    roots,
    prefixes,
    credentials,
    credentialDirs,
    read: [...dirs.flatMap((d) => [join(d, "skills"), join(d, "plugins")]), ...project],
    readExcluded: dirs.flatMap((d) => [join(d, "plugins", "data"), join(d, "plugins", "marketplaces")]),
    write: project.map((d) => join(d, "memory")),
    ...uc,
  };
}
