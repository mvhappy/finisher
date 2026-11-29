// The CLI's own home as a set of paths and the `cliHome` rule built from it (spec §7.4,
// §8.6.1; plan 7D Task 19): no file system access and no native code, so the guard's native
// probes (`test/agent-cli-paths-native.test.ts`) run without fin-node. `cli-home.ts` resolves
// the home and re-exports these.
import { pathForPlatform as pathOf } from "./platform-path.ts";
import { CLAUDE_SUBFOLDERS, CODEX_SUBFOLDERS, pathOnly, type Subfolder, TOP_LEVEL_ALLOWED } from "./cli-secrets.ts";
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
  readonly credentialDirs?: readonly ScanDir[];
  /** The store variables set to a relative path (the CLI takes each inside the workspace; `cliHomeRule` re-resolves them there). */
  readonly relativeEnv?: Readonly<Record<string, string>>;
  /** Set where the session runs `direct` instead of granting the home (module docs). */
  readonly unconfinable?: Unconfinable;
  /** What the guard covers while the CLI process is confined (`OwnScope`, `ruleFor`). */
  readonly own?: OwnScope;
}

/**
 * The guard's scope while the CLI process runs under the launcher (owner decision 2026-11-15, two
 * layers; spec §8.6.2): the OS refuses everything outside the workspace and the CLI's grant, so the
 * guard covers only what that grant opens — this home's roots, its state paths on this OS and the
 * Anthropic store it resolves (`roots`, as written and resolved), `~/.claude.json*` on the default
 * home (`prefixes`), and the identities of this home's own secrets (`credentials`, `credentialDirs`).
 */
export interface OwnScope {
  readonly roots: readonly string[];
  readonly prefixes: readonly string[];
  readonly credentials: readonly string[];
  readonly credentialDirs: readonly ScanDir[];
}

/**
 * This home's own secret files and folders (`OwnScope`; review 7D codexo-6 B1, `cli-secrets.ts`):
 * every regular file at the top of its config dir but the allow-list, with HOME's `.claude*` files
 * on the default home, its secret folders (`daemon/auth/`, `remote/`) and the Anthropic store's
 * `credentials/` walked whole; Codex's home's top level. The fixed names are `stat`ed besides.
 */
export function ownSecrets(harness: Harness, home: string, dir: string, dirSet: boolean, anthropic: readonly string[], platform: NodeJS.Platform): { credentials: string[]; credentialDirs: ScanDir[] } {
  const { join } = pathOf(platform);
  if (harness === "codex") return { credentials: CODEX_SECRETS.map((f) => join(dir, f)), credentialDirs: [topOf(dir, "codex")] };
  if (harness !== "claudeCode") return { credentials: [], credentialDirs: [] };
  return {
    credentials: [join(dir, ".credentials.json"), join(dir, ".config.json"), dirSet ? join(dir, ".claude.json") : join(home, ".claude.json")], // GUARD-STAT-ONLY (identity, never opened)
    credentialDirs: [
      // With the variable 2.1.321 also reads the default `~/.claude/ide/` (`zTr`, review 7D codexo-7).
      ...(dirSet ? [{ dir: join(home, ".claude", "ide") }] : [{ dir: home, top: true, prefixes: [".claude"] }]),
      ...claudeDirs(dir, platform),
      ...anthropic.map((a) => ({ dir: join(a, "credentials") })),
    ],
  };
}

/**
 * A CLI home's top level (`cli-secrets.ts`): every regular file a secret but the allow-list, and
 * every subfolder walked whole, each under its own budget, but those classified path-only (and
 * those with nested entries, listed at their top as `nested` says).
 */
const topOf = (dir: string, harness: "claudeCode" | "codex"): ScanDir => {
  const table = harness === "codex" ? CODEX_SUBFOLDERS : CLAUDE_SUBFOLDERS;
  const nested = nestedOf(table);
  return { dir, top: true, except: TOP_LEVEL_ALLOWED, pathOnly: pathOnly(table), ...(nested === undefined ? {} : { nested }) };
};
/** A table's nested entries (`Subfolder.sub`, owner decision #793) as `ScanDir.nested`, or undefined where it has none. */
function nestedOf(table: Readonly<Record<string, Subfolder>>): Record<string, NestedScan> | undefined {
  const out: Record<string, NestedScan> = {};
  for (const [name, f] of Object.entries(table)) {
    if (f.walk !== "whole" || f.sub === undefined) continue;
    const nested = nestedOf(f.sub);
    out[name] = { pathOnly: pathOnly(f.sub), ...(nested === undefined ? {} : { nested }) };
  }
  return Object.keys(out).length === 0 ? undefined : out;
}
/** A Claude config dir's scan (review 7D codexo-7: its subfolders by `CLAUDE_SUBFOLDERS`). */
function claudeDirs(dir: string, _platform: NodeJS.Platform): ScanDir[] {
  return [topOf(dir, "claudeCode")];
}

/**
 * A directory the guard lists for credential identities, each with its own budget (review 7D
 * codexo-5). **Whole** (no `top`): every regular file in it, at any depth, is a secret (linked child
 * folders followed). **Top** (`top`): only its top level is listed, never a folder below it; every
 * regular file there is a secret, unless `prefixes` is given and its name starts with none of them,
 * or its name is in `except` (names fold as the platform does: review 7D codexo-6 S1).
 */
export interface ScanDir {
  readonly dir: string;
  readonly top?: boolean;
  readonly prefixes?: readonly string[];
  readonly except?: readonly string[];
  /** Top only: its subfolders are walked whole (each its own budget) but these, left to path protection; absent, none is. */
  readonly pathOnly?: readonly string[];
  /**
   * Top with `pathOnly` only: subfolders listed at their top instead of walked whole (owner decision
   * #793, `Subfolder.sub`): every regular file in one a secret, every subfolder walked whole but its
   * own `pathOnly` (and its own `nested` likewise). Names fold as the platform does.
   */
  readonly nested?: Readonly<Record<string, NestedScan>>;
}

/** A subfolder of a top-level listing that is itself listed at its top (`ScanDir.nested`). */
export interface NestedScan {
  readonly pathOnly: readonly string[];
  readonly nested?: Readonly<Record<string, NestedScan>>;
}

/**
 * The Anthropic sign-in stores, **the union of every OS's** (review 7D opus-r3 B2, PC run at
 * 3963230d): 2.1.321's own `M()` has no Windows branch — `ANTHROPIC_CONFIG_DIR`, else
 * `$XDG_CONFIG_HOME/anthropic`, else `$HOME/.config/anthropic`, and `cliEnv` sets `HOME` to
 * `USERPROFILE` there — while the SDK's resolver uses `%APPDATA%\Anthropic` (default
 * `~/AppData/Roaming/Anthropic`). Guarding a store an OS does not use costs nothing.
 */
function anthropicStores(home: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv, cwd: string): string[] {
  const { join } = pathOf(platform);
  const out = new Set<string>([join(home, ".config", "anthropic"), join(home, "AppData", "Roaming", "Anthropic")]);
  const xdg = configured(parent.XDG_CONFIG_HOME, platform, cwd);
  if (xdg !== undefined) out.add(join(xdg, "anthropic"));
  const appData = configured(parent.APPDATA, platform, cwd);
  if (appData !== undefined) out.add(join(appData, "Anthropic"));
  const set = configured(parent.ANTHROPIC_CONFIG_DIR, platform, cwd);
  if (set !== undefined) out.add(set);
  return [...out];
}

/**
 * Credential files a variable of finisherd's environment names (review 7D opus-r3 S3, from
 * 2.1.321's auth-variable list): guarded as `ANTHROPIC_CONFIG_DIR` is, by path and identity. A file
 * an Anthropic profile config points at (`authentication.credentials_path`, `identity_token.path`)
 * is not: Finisher never reads those configs (spec §8.6.4, a residual).
 */
const CREDENTIAL_FILE_VARS = ["ANTHROPIC_IDENTITY_TOKEN_FILE", "CLAUDE_SESSION_INGRESS_TOKEN_FILE", "CLAUDE_CODE_HOST_CREDS_FILE"] as const;
/**
 * A directory a variable names that holds a fixed-name secret: 2.1.321's secure-storage folder
 * (`SB()`, default `~/.claude`) keeps `.credentials.json` (and its `.storage-write` lock) there. It
 * is guarded by path, its `.credentials.json` by identity, and it is listed at its top level like a
 * config dir (every file but the allow-list, review 7D codexo-6): never walked whole, since it may be
 * the config dir with all its transcripts.
 */
const CREDENTIAL_DIR_VARS = ["CLAUDE_SECURESTORAGE_CONFIG_DIR"] as const;
/** Every variable whose value the guard reads as a path (`cli-home-core.ts` `relativeEnv` too). */
export const STORE_VARS = [
  "CLAUDE_CONFIG_DIR", "CODEX_HOME", "ANTHROPIC_CONFIG_DIR", "XDG_CONFIG_HOME", "XDG_CACHE_HOME", "XDG_STATE_HOME", "XDG_DATA_HOME",
  "CLAUDE_CODE_FEDERATION_CACHE_DIR", "APPDATA", "LOCALAPPDATA", ...CREDENTIAL_FILE_VARS, ...CREDENTIAL_DIR_VARS,
] as const;

/**
 * Every directory (or file) that holds a CLI's credentials, **defaults always included** (review 7D
 * codexo-2 G1/G2/G4, opus-r3 B2/S3): Claude Code's config dir, the Anthropic stores
 * (`anthropicStores`) and their federation cache (default under each, and
 * `CLAUDE_CODE_FEDERATION_CACHE_DIR`), Codex's home, Claude Code's state paths (`stateDirs`), and the
 * credential files and folders variables name; each configured value trimmed and (when relative)
 * resolved against `cwd`. The child's environment drops these variables and falls back to the
 * defaults, which is why the defaults are always guarded. `~/.claude.json` and its
 * `.tmp.<pid>.<hex>` staging file are guarded by name prefix (`prefixes`).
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
  const anthropic = anthropicStores(home, platform, parent, cwd);
  anthropic.forEach(add);
  for (const a of anthropic) add(join(a, "credentials", "federation"));
  add(configured(parent.CLAUDE_CODE_FEDERATION_CACHE_DIR, platform, cwd));
  stateDirs(home, platform, parent, cwd).forEach(add);
  for (const v of [...CREDENTIAL_FILE_VARS, ...CREDENTIAL_DIR_VARS]) add(configured(parent[v], platform, cwd));
  return [...out];
}

/**
 * The Anthropic store to **grant** the CLI process under the launcher (owner 2026-11-15, for
 * Console and federation sign-ins; review 7D opus-r3 S1): only what the child resolves. `cliEnv`
 * and the session's allow-list drop `ANTHROPIC_CONFIG_DIR`, `XDG_CONFIG_HOME` and
 * `CLAUDE_CODE_FEDERATION_CACHE_DIR`, so 2.1.321's `M()` falls back to `$HOME/.config/anthropic`
 * (its federation cache inside it); granting what the variables name would widen the grant, and an
 * unusual value (`$HOME`, a folder in the project) would make every confined spawn's input refused.
 * A store that does not exist yet stays so: `~/.config` has no write grant, and Finisher creates
 * nothing in the home — the CLI's own sign-in, outside a session, makes it. Not on Windows (O10).
 */
export function anthropicGrantDirs(home: string, platform: NodeJS.Platform): string[] {
  return platform === "win32" ? [] : [pathOf(platform).join(home, ".config", "anthropic")];
}

/**
 * The directories the guard lists for credential identities, unconfined (reviews 7D codexo-2 G1 …
 * codexo-6 B1; `cli-secrets.ts`): the top level of every Claude config dir (`~/.claude`, a
 * configured one, the secure-storage folder) and Codex home, every regular file a secret but the
 * allow-list; HOME's top level for names starting `.claude`; walked whole, the folders whose files
 * are all secrets — each Anthropic store's `credentials/`, the explicit federation cache, each
 * Claude config dir's `daemon/auth/` and `remote/`. Transcript and state trees are never listed.
 */
export function credentialScanDirs(home: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv, cwd: string = process.cwd()): ScanDir[] {
  const { join } = pathOf(platform);
  const out = new Map<string, ScanDir>();
  const at = (d: ScanDir | undefined) => {
    if (d === undefined) return;
    const prev = out.get(d.dir);
    out.set(d.dir, prev === undefined ? d : merged(prev, d));
  };
  at({ dir: home, top: true, prefixes: [".claude"] });
  for (const d of [join(home, ".claude"), configured(parent.CLAUDE_CONFIG_DIR, platform, cwd)]) if (d !== undefined) claudeDirs(d, platform).forEach(at);
  for (const d of [join(home, ".codex"), configured(parent.CODEX_HOME, platform, cwd)]) if (d !== undefined) at(topOf(d, "codex"));
  for (const a of anthropicStores(home, platform, parent, cwd)) at({ dir: join(a, "credentials") });
  const fed = configured(parent.CLAUDE_CODE_FEDERATION_CACHE_DIR, platform, cwd);
  if (fed !== undefined) at({ dir: fed });
  for (const v of CREDENTIAL_DIR_VARS) {
    const d = configured(parent[v], platform, cwd);
    if (d !== undefined) at(topOf(d, "claudeCode"));
  }
  return [...out.values()];
}

/** Two claims of one folder (`credentialScanDirs`): whole beats top; two tops take the union of what each counts. */
function merged(a: ScanDir, b: ScanDir): ScanDir {
  if (a.top !== true || b.top !== true) return { dir: a.dir };
  const prefixes = a.prefixes === undefined || b.prefixes === undefined ? undefined : [...new Set([...a.prefixes, ...b.prefixes])];
  const except = (a.except ?? []).filter((x) => (b.except ?? []).includes(x));
  // Either claim descending makes it descend; both, only into what neither leaves to path protection.
  const pathOnly = a.pathOnly === undefined ? b.pathOnly : b.pathOnly === undefined ? a.pathOnly : a.pathOnly.filter((x) => b.pathOnly!.includes(x));
  const nested = mergedNested(a, b);
  return { dir: a.dir, top: true, ...(prefixes === undefined ? {} : { prefixes }), ...(except.length === 0 ? {} : { except }), ...(pathOnly === undefined ? {} : { pathOnly }), ...(nested === undefined ? {} : { nested }) };
}

type Claim = Pick<ScanDir, "pathOnly" | "nested">;
/** How a top claim covers its subfolder `x`: not at all (path-only, or no descent), at its top (`nested`), or whole. */
const coverOf = (c: Claim, x: string): "none" | "top" | "whole" => (c.pathOnly === undefined || c.pathOnly.includes(x) ? "none" : c.nested?.[x] !== undefined ? "top" : "whole");
/** Two claims' nested entries: a subfolder either walks whole is whole; both at its top, merged alike; one, that one's. */
function mergedNested(a: Claim, b: Claim): Record<string, NestedScan> | undefined {
  const out: Record<string, NestedScan> = {};
  for (const x of new Set([...Object.keys(a.nested ?? {}), ...Object.keys(b.nested ?? {})])) {
    const [ca, cb] = [coverOf(a, x), coverOf(b, x)];
    if (ca === "whole" || cb === "whole" || (ca === "none" && cb === "none")) continue;
    const [na, nb] = [a.nested?.[x], b.nested?.[x]];
    if (ca === "top" && cb === "top") {
      const nested = mergedNested(na!, nb!);
      out[x] = { pathOnly: na!.pathOnly.filter((y) => nb!.pathOnly.includes(y)), ...(nested === undefined ? {} : { nested }) };
    } else out[x] = ca === "top" ? na! : nb!;
  }
  return Object.keys(out).length === 0 ? undefined : out;
}

/** Every known CLI home and credential store Finisher guards (review 7D-3 S1, 7D codexo-2): the stores above, as roots. */
export function knownHomes(home: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv, cwd: string = process.cwd()): string[] {
  return credentialStores(home, platform, parent, cwd);
}

/**
 * A configured path variable as 2.1.321 reads it (bundle `M`, review 7D codexo-2 G2): trimmed, an
 * empty/unset one `undefined`; a relative value resolved against `cwd` (finisherd's, or the
 * workspace when `cliHomeRule` adds the CLI's own reading). One nuance (review 7D opus-r3 nit):
 * 2.1.321's `ASt` does not trim `CLAUDE_CODE_FEDERATION_CACHE_DIR`; trimming here guards both spellings'
 * likely target, and the untrimmed one is a path no one writes.
 */
function configured(value: string | undefined, platform: NodeJS.Platform, cwd: string): string | undefined {
  const t = value?.trim();
  if (t === undefined || t === "") return undefined;
  const { isAbsolute, resolve } = pathOf(platform);
  return isAbsolute(t) ? t : resolve(cwd, t);
}

/**
 * Claude Code's state paths (env-paths' `claude-cli-nodejs`, plus its own `~/.local/state/claude`)
 * as **the union of every OS's**, on every OS (PC run at 3963230d: a per-OS list left
 * `~/.cache/claude-cli-nodejs` open on Windows): guarding an unused path costs nothing. `XDG_*` are
 * read as env-paths reads them on Linux, the defaults kept besides; `%LOCALAPPDATA%`/`%APPDATA%`
 * likewise, with `~/AppData/{Local,Roaming}` kept.
 */
function stateDirs(home: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv, cwd: string): string[] {
  const { join } = pathOf(platform);
  const name = "claude-cli-nodejs";
  const env = (v: string | undefined) => configured(v, platform, cwd);
  const out = new Set<string>();
  for (const cache of [join(home, ".cache"), env(parent.XDG_CACHE_HOME)]) if (cache !== undefined) out.add(join(cache, name));
  for (const state of [join(home, ".local", "state"), env(parent.XDG_STATE_HOME)]) if (state !== undefined) [join(state, "claude"), join(state, name)].forEach((d) => out.add(d));
  for (const config of [join(home, ".config"), env(parent.XDG_CONFIG_HOME)]) if (config !== undefined) out.add(join(config, name));
  for (const data of [join(home, ".local", "share"), env(parent.XDG_DATA_HOME)]) if (data !== undefined) out.add(join(data, name));
  for (const d of ["Caches", "Logs", "Preferences", "Application Support"]) out.add(join(home, "Library", d, name));
  for (const local of [join(home, "AppData", "Local"), env(parent.LOCALAPPDATA)]) if (local !== undefined) ["Cache", "Config", "Data", "Log"].forEach((d) => out.add(join(local, name, d)));
  for (const roaming of [join(home, "AppData", "Roaming"), env(parent.APPDATA)]) if (roaming !== undefined) out.add(join(roaming, name, "Config"));
  return [...out];
}

/** Codex's secret-bearing files in its home (review 7D codexo-2 G1): sign-in, MCP credentials, environment, config (bearer tokens). */
const CODEX_SECRETS = ["auth.json", ".credentials.json", "mcp-auth.json", ".env", "config.toml"] as const; // GUARD-STAT-ONLY (identity, never opened)

/**
 * The fixed-name secret files whose **identity** the guard protects (review 7D codex-o S1, codexo-2
 * G1, opus-r3 S3/S5): `~/.claude.json` (and `$CLAUDE_CONFIG_DIR/.claude.json`), `.credentials.json`
 * under the default and any configured Claude dir, Codex's secrets (`CODEX_SECRETS`) under the default and any configured Codex home, and
 * the files the credential variables name. Only secrets: `settings.json` and `CLAUDE.md` are guarded
 * by path alone. Names finisherd cannot know are listed instead (`credentialScanDirs`).
 */
export function protectedFiles(home: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv, cwd: string = process.cwd()): string[] {
  const { join } = pathOf(platform);
  const out = new Set<string>([join(home, ".claude.json")]);
  for (const d of [join(home, ".claude"), configured(parent.CLAUDE_CONFIG_DIR, platform, cwd)]) {
    if (d === undefined) continue;
    out.add(join(d, ".credentials.json")); // GUARD-STAT-ONLY (identity, never opened)
    // The legacy global state file 2.1.321 may still select (`Q_`: `<config dir>/.config.json`; review 7D codexo-3 S1).
    out.add(join(d, ".config.json"));
  }
  // The state file lives in the config dir when the variable is set (2.1.321: `join(CLAUDE_CONFIG_DIR || homedir(), ".claude.json")`).
  const cfg = configured(parent.CLAUDE_CONFIG_DIR, platform, cwd);
  if (cfg !== undefined) out.add(join(cfg, ".claude.json"));
  for (const d of [join(home, ".codex"), configured(parent.CODEX_HOME, platform, cwd)]) if (d !== undefined) for (const f of CODEX_SECRETS) out.add(join(d, f));
  for (const v of CREDENTIAL_FILE_VARS) {
    const f = configured(parent[v], platform, cwd);
    if (f !== undefined) out.add(f);
  }
  // The secure-storage folder's fixed-name credential (`CREDENTIAL_DIR_VARS`).
  for (const v of CREDENTIAL_DIR_VARS) {
    const d = configured(parent[v], platform, cwd);
    if (d !== undefined) out.add(join(d, ".credentials.json")); // GUARD-STAT-ONLY (identity, never opened)
  }
  return [...out];
}

/**
 * What an **unconfined** session's CLI file tools are refused besides the CLI homes (owner decision
 * 2026-11-15, spec §8.6.4 trade-off 9): the `agent` profile's deny-read list (napi
 * `sandboxAgentDenyRead`: server data, the sensitive home paths, Claude Code's project files), each
 * as written and resolved (review 7D opus-r3 B1), less the session's own folders the profile lets it
 * use (`read`/`write`; review 7D opus-r3 S2: `tmp/` is `TMPDIR`; since #189 Claude Code's own temporary directory is
 * outside server data, `cliTmp`), and the server-data
 * key folder listed for identities.
 */
export interface UnconfinedGuard {
  readonly roots: readonly string[];
  readonly read: readonly string[];
  readonly write: readonly string[];
  readonly dirs: readonly ScanDir[];
  /**
   * The session's own entries its shell reads, each spelling (the profile's `SESSION_READ`,
   * `credential.json` included for `fin`): the holes in Claude Code's `Read` denies for its own
   * Bash sandbox (`claude/read-deny.ts`, #189). Never a hole for the file tools.
   */
  readonly shell: readonly string[];
  /**
   * Claude Code's CLI temporary directory outside server data (`cli-tmp.ts`, #189), each spelling:
   * its parent `fin-cli-<hash>/` (in `roots`, and the Bash sandbox's `denyRead`; never a `Read` deny
   * rule, so cross-session protection there rests on this guard) and the session's own folder.
   */
  readonly cliTmp?: { readonly parent: readonly string[]; readonly own: readonly string[] };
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
  /** The directories the guard lists for credential identities (`CliHome.credentialDirs`). */
  readonly credentialDirs: readonly ScanDir[];
  /** Refused besides, only while the session is unconfined (`UnconfinedGuard`; `permissions.ts` sets `protected` from it then). */
  readonly unconfined?: UnconfinedGuard;
  /** The unconfined guard in force for this request (`ruleFor`), judged as `protected` (`cli-paths.ts`). */
  readonly protected?: UnconfinedGuard;
  /** The confined scope (`CliHome.own`); `ruleFor(rule, false)` narrows to it. */
  readonly own?: OwnScope;
  /** Set on a confined rule (`ruleFor`): identities are judged only for paths inside these. */
  readonly identityWithin?: readonly string[];
  /**
   * What this session may write, as given and resolved (`sandbox.ts`; review 7D codexo-13): no
   * inventory source may lie there, nor in any session's workspace, at any check (`cli-overlap.ts`).
   */
  readonly writable?: readonly string[];
  /**
   * As `writable`, read afresh at each check (the sandbox's: the server's known projects can change;
   * review 7D codexo-14). The permission engine reads it on the main thread and the path worker
   * spells it (`path-job.ts`, #288), so it should name the roots as given and resolve nothing.
   */
  readonly writableNow?: () => readonly string[];
}

const confinedOf = new WeakMap<CliHomeRule, CliHomeRule>();
const unconfinedOf = new WeakMap<CliHomeRule, CliHomeRule>();

/**
 * The rule a request is judged by (owner decision 2026-11-15: two layers; spec §8.6.2), one object
 * per rule and mode so the inventory's cache holds:
 * - **unconfined** (`direct`, Windows, O5's CLI process): the whole guard — every known CLI home and
 *   store, every OS's state paths, the credential variables, identities everywhere — and the
 *   profile's deny-read list (`protected`). It is the only protection there.
 * - **confined** (the CLI process under the launcher with its grant): the OS refuses everything
 *   outside the workspace and the grant, the agent's shell reads the workspace as the CLI does,
 *   so the guard is the CLI home's alone (`OwnScope`): its roots and exceptions, and identities only
 *   for paths inside the home (an alias in a read exception). A rule built without `own` (a test's
 *   hand-made one) stays as it is.
 */
export function ruleFor(rule: CliHomeRule, unconfined: boolean): CliHomeRule {
  const cache = unconfined ? unconfinedOf : confinedOf;
  let r = cache.get(rule);
  if (r !== undefined) return r;
  if (unconfined) r = rule.unconfined === undefined ? rule : { ...rule, protected: rule.unconfined };
  else if (rule.own === undefined) r = rule;
  else {
    const { own } = rule;
    const { unconfined: _u, protected: _p, ...kept } = rule;
    r = { ...kept, roots: own.roots, prefixes: own.prefixes, credentials: own.credentials, credentialDirs: own.credentialDirs, identityWithin: own.roots };
  }
  cache.set(rule, r);
  return r;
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
export function cliHomeRule(h: CliHome, workspace: string, platform: NodeJS.Platform = process.platform, unconfined?: UnconfinedGuard): CliHomeRule {
  const { join } = pathOf(platform);
  const dirs = [...new Set([h.dir, h.real[0]!])];
  // A relative store variable as the CLI takes it: inside its cwd, the workspace (review 7D
  // codexo-2 G2). The stores, files and scan dirs are recomputed there and unioned with finisherd's.
  const rel = h.relativeEnv ?? {};
  const some = Object.keys(rel).length !== 0;
  const roots = [...new Set([...h.roots, ...h.real, ...h.guarded, ...(some ? credentialStores(h.home, platform, rel, workspace) : [])])];
  const prefixes = h.prefixes;
  const credentials = [...new Set([...(h.credentials ?? []), ...(some ? protectedFiles(h.home, platform, rel, workspace) : [])])];
  const seen = new Set((h.credentialDirs ?? []).map((d) => d.dir));
  const credentialDirs = [...(h.credentialDirs ?? []), ...(some ? credentialScanDirs(h.home, platform, rel, workspace) : []).filter((d) => !seen.has(d.dir))];
  const uc = { ...(unconfined === undefined ? {} : { unconfined }), ...(h.own === undefined ? {} : { own: h.own }) };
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
