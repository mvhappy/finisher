// The CLI's own home, resolved from `finisherd`'s environment (the module docs are `cli-home.ts`'s,
// which re-exports this with fin-node's test-hooks probe set): no native code, so the guard's
// modules and tests load without fin-node.
import { realpath as fsRealpath } from "node:fs/promises";
import { homedir } from "node:os";
import { fullyQualified, pathForPlatform as pathOf } from "./platform-path.ts";
import type { Harness } from "@finisher/contracts";
import { finError } from "../errors.ts";
import { anthropicGrantDirs, type CliHome, credentialScanDirs, knownHomes, ownSecrets, protectedFiles, STORE_VARS, type Unconfinable } from "./cli-home-rule.ts";

// Whether this is a test-hooks build: `cli-home.ts` sets it from fin-node, so the guard modules
// and their tests load without fin-node (review 7D-4: the Windows PC run).
let testHooksBuild: () => boolean = () => false;
/** Sets how `cliHomeHarness` learns of a test-hooks build (`cli-home.ts`). */
export function setTestHooksProbe(probe: () => boolean): void {
  testHooksBuild = probe;
}

/** The variable naming each CLI harness's home when the user set it (spec §8.6.1). */
export const CLI_HOME_ENV: Readonly<Partial<Record<Harness, string>>> = {
  claudeCode: "CLAUDE_CONFIG_DIR",
  codex: "CODEX_HOME",
  // The test harness standing in for a CLI (test-hooks builds only, `cliHomeHarness`).
  fake: "FIN_FAKE_HOME",
};

/**
 * Whether `harness` runs on a CLI home: Claude Code and Codex; the `fake` harness only in a
 * test-hooks build whose `finisherd` environment names `FIN_FAKE_HOME`.
 */
export function cliHomeHarness(harness: Harness, parent: NodeJS.ProcessEnv = process.env, hooks: boolean = testHooksBuild()): boolean {
  if (harness === "claudeCode" || harness === "codex") return true;
  return harness === "fake" && hooks && typeof parent.FIN_FAKE_HOME === "string" && parent.FIN_FAKE_HOME !== "";
}


/** `finisherd`'s own home directory (`HOME`, Windows `USERPROFILE`, else the OS's). */
export function ownHome(platform: NodeJS.Platform, parent: NodeJS.ProcessEnv): string {
  const h = platform === "win32" ? (parent.USERPROFILE ?? parent.HOME) : parent.HOME;
  return h !== undefined && h !== "" ? h : homedir();
}

/**
 * The names the CLI process's environment has over the session's (spec §8.6.1; owner question
 * O7, the recommended allow-list): `HOME` (Windows `USERPROFILE` too) and `SHELL` from
 * `finisherd`'s environment, and the harness's home variable only when `finisherd` has it.
 * TODO(owner O7): the allow-list, not `finisherd`'s whole environment.
 * Its `PATH` is the session's: the user's login `PATH` (owner answer O11, `sandbox-toolchain.ts`).
 */
export function cliEnv(harness: Harness, platform: NodeJS.Platform = process.platform, parent: NodeJS.ProcessEnv = process.env): Record<string, string> {
  const env: Record<string, string> = { HOME: ownHome(platform, parent) };
  if (platform === "win32") env.USERPROFILE = env.HOME!;
  else if (parent.SHELL !== undefined && parent.SHELL !== "") env.SHELL = parent.SHELL;
  const name = CLI_HOME_ENV[harness];
  const v = name === undefined ? undefined : parent[name];
  if (name !== undefined && v !== undefined && v !== "") env[name] = v;
  return env;
}

/** Where the chosen home came from (#874, owner decision B). */
export type HomeSource = "setting" | "finisherd" | "loginShell" | "default";

const SOURCE_FIX: Readonly<Record<Exclude<HomeSource, "default">, (name: string, key: string) => string>> = {
  setting: (_n, key) => `Set ${key} in settings.json to an absolute path (or ~/…).`,
  finisherd: (name) => `Set ${name} to an absolute path in finisherd's environment, then restart finisherd.`,
  loginShell: (name) => `Set ${name} to an absolute path in your shell's startup files (Finisher reads it from your login shell).`,
};

/**
 * The CLI home for `harness` (#874, owner decision B): `setting` (`agents.<harness>.home`), else
 * `finisherd`'s own variable (`CLI_HOME_ENV`), else the login shell's, else the CLI's default (no
 * value). A relative value from any of them is refused `relativeHome`, its fix naming the source
 * (the CLI would take it inside the session's workspace, review 7D-4); one with a CR or LF in it
 * `homeHasNewline` (review of e1c555581).
 */
export function chooseCliHome(
  harness: Harness,
  platform: NodeJS.Platform,
  parent: NodeJS.ProcessEnv,
  o: { readonly setting?: string | undefined; readonly login?: Readonly<Partial<Record<string, string>>> | undefined } = {},
): { readonly value?: string; readonly source: HomeSource } {
  const name = CLI_HOME_ENV[harness];
  if (name === undefined) return { source: "default" };
  const given = (v: string | undefined) => (v !== undefined && v.trim() !== "" ? v : undefined);
  const pick: Array<[Exclude<HomeSource, "default">, string | undefined]> = [
    ["setting", given(o.setting)],
    ["finisherd", given(parent[name])],
    ["loginShell", given(o.login?.[name])],
  ];
  const hit = pick.find(([, v]) => v !== undefined);
  if (hit === undefined) return { source: "default" };
  const [source, value] = hit as [Exclude<HomeSource, "default">, string];
  const label = source === "setting" ? `agents.${harness}.home` : name;
  // Review of e1c555581: refused with a reason, never read as another home or the default.
  if (/[\r\n]/.test(value)) {
    throw finError("PROVIDER_UNAVAILABLE", `${label} has a line break in it, which no home folder's path has`, { harness, reason: "homeHasNewline", name: label }, SOURCE_FIX[source](name, `agents.${harness}.home`));
  }
  // Fully qualified (#831): a Windows `\x` is the current drive's, not one home.
  if (!fullyQualified(value, platform)) {
    const key = `agents.${harness}.home`;
    throw finError(
      "PROVIDER_UNAVAILABLE",
      `${source === "setting" ? key : name} is a relative path, which the CLI would take inside the session's workspace`,
      { harness, reason: "relativeHome", name: source === "setting" ? key : name },
      SOURCE_FIX[source](name, key),
    );
  }
  return { value, source };
}

/** `parent` with the harness's home variable set to the chosen home (`chooseCliHome`), or as it is for the default. */
export function withCliHome(harness: Harness, parent: NodeJS.ProcessEnv, choice: { readonly value?: string }): NodeJS.ProcessEnv {
  const name = CLI_HOME_ENV[harness];
  if (name === undefined || choice.value === undefined || parent[name] === choice.value) return parent;
  return { ...parent, [name]: choice.value };
}

/**
 * `p` resolved as far as it exists: its nearest existing ancestor's `realpath`, the components
 * past it as written (a grant through a link is refused by Landlock, `ELOOP`; review 7D-1 S6).
 * Only `realpath` is called, on `p` and its ancestors.
 */
export async function resolveNearest(p: string, realpath: (p: string) => Promise<string> = fsRealpath, platform: NodeJS.Platform = process.platform): Promise<string> {
  const { dirname, join } = pathOf(platform);
  const rest: string[] = [];
  let cur = p;
  for (;;) {
    try {
      return join(await realpath(cur), ...rest.reverse());
    } catch {
      const up = dirname(cur);
      if (up === cur) return p;
      rest.push(cur.slice(up.length).replace(/^[\\/]+/, ""));
      cur = up;
    }
  }
}

/**
 * The CLI's home for `harness` from `finisherd`'s environment, each root resolved once
 * (`realpath`; Finisher calls nothing else on a path in the home), or `undefined` for a harness
 * without one. A missing home is not an error: the CLI then reports itself signed out.
 */
export async function resolveCliHome(
  harness: Harness,
  platform: NodeJS.Platform = process.platform,
  parent: NodeJS.ProcessEnv = process.env,
  realpath: (p: string) => Promise<string> = fsRealpath,
  cwd: string = process.cwd(),
): Promise<CliHome | undefined> {
  if (!cliHomeHarness(harness, parent)) return undefined;
  const { join } = pathOf(platform);
  const home = ownHome(platform, parent);
  const name = CLI_HOME_ENV[harness]!;
  const set = parent[name] !== undefined && parent[name] !== "" ? parent[name] : undefined;
  // A relative home would be the CLI's own cwd's, the workspace the agent writes (review 7D-4).
  if (set !== undefined && !fullyQualified(set, platform)) {
    throw finError("PROVIDER_UNAVAILABLE", `${name} is a relative path, which the CLI would take inside the session's workspace`, { harness, reason: "relativeHome", name }, `Set ${name} to an absolute path in finisherd's environment, then restart finisherd.`);
  }
  const dir = set ?? join(home, harness === "codex" ? ".codex" : harness === "claudeCode" ? ".claude" : ".fake");
  const roots = harness === "claudeCode" && set === undefined ? [dir, join(home, ".claude.json")] : [dir];
  const real = await Promise.all(roots.map((r) => resolveNearest(r, realpath, platform)));
  // The state paths the CLI writes on this OS (review 7D opus-r3 nit: macOS has its own env-paths
  // folders, not Linux's `~/.cache`); its own `~/.local/state/claude` on both.
  const stateAt =
    harness !== "claudeCode" || platform === "win32"
      ? []
      : platform === "darwin"
        ? [join(home, "Library", "Caches", "claude-cli-nodejs"), join(home, "Library", "Logs", "claude-cli-nodejs"), join(home, ".local", "state", "claude")]
        : [join(home, ".cache", "claude-cli-nodejs"), join(home, ".local", "state", "claude")];
  const state = await Promise.all(stateAt.map((p) => resolveNearest(p, realpath, platform)));
  // O5 (owner, 2026-11-16, (a)): Claude Code on `~/.claude.json` off Windows runs its CLI process
  // `direct`. TODO(7D O5(b)): macOS's name-specific Seatbelt grant, after 7D lands.
  // TODO(owner O10): Windows grants no CLI home (the whole session `direct`).
  const unconfinable: Unconfinable | undefined =
    platform === "win32" && harness !== "fake" ? "O10" : harness === "claudeCode" && set === undefined && platform !== "win32" ? "O5" : undefined;
  const known = knownHomes(home, platform, parent, cwd);
  const knownReal = await Promise.all(known.map((p) => resolveNearest(p, realpath, platform)));
  const prefix = join(home, ".claude.json");
  const prefixes = [...new Set([prefix, await resolveNearest(prefix, realpath, platform)])];
  // The as-written credential paths (not resolved: the guard stats them for identity, and
  // `stat` follows symlinks, so resolving here only adds a touch under the home during detection).
  const creds = protectedFiles(home, platform, parent, cwd);
  const credDirs = credentialScanDirs(home, platform, parent, cwd);
  // The Anthropic store the child resolves, granted to the CLI process under the launcher (owner
  // 2026-11-15, review 7D opus-r3 S1); the agent's file tools stay refused by the guard.
  const anthropicAt = harness === "claudeCode" ? anthropicGrantDirs(home, platform) : [];
  const anthropic = await Promise.all(anthropicAt.map((a: string) => resolveNearest(a, realpath, platform)));
  // Confined, the guard covers what the grant opens, as written and resolved (owner 2026-11-15),
  // and the Anthropic store the CLI uses on every OS, `$HOME/.config/anthropic` (2.1.321's `M()` has
  // no Windows branch; PC run at f5d0799d), granted or not (Windows: O10).
  const storeAt = harness === "claudeCode" ? [join(home, ".config", "anthropic")] : [];
  const store = await Promise.all(storeAt.map((a) => resolveNearest(a, realpath, platform)));
  const mine = ownSecrets(harness, home, dir, set !== undefined, storeAt, platform);
  const own = {
    roots: [...new Set([...roots, ...real, ...stateAt, ...state, ...anthropicAt, ...anthropic, ...storeAt, ...store])],
    prefixes: harness === "claudeCode" && set === undefined ? prefixes : [],
    ...mine,
  };
  return {
    harness,
    home,
    dir,
    roots,
    real,
    grant: [...new Set([...real, ...state, ...anthropic])],
    guarded: [...new Set([...roots, ...real, ...known, ...knownReal])],
    prefixes,
    credentials: creds,
    credentialDirs: credDirs,
    relativeEnv: relativeEnv(platform, parent),
    ...(unconfinable === undefined ? {} : { unconfinable }),
    own,
  };
}

/**
 * The store variables `finisherd`'s environment sets to a **relative** path (review 7D codexo-2
 * G2): the CLI would take each inside its own cwd, the workspace, so `cliHomeRule` re-resolves
 * them there. Trimmed, as the CLI reads them (bundle `M`).
 */
function relativeEnv(platform: NodeJS.Platform, parent: NodeJS.ProcessEnv): Record<string, string> {
  const out: Record<string, string> = {};
  for (const k of STORE_VARS) {
    const t = parent[k]?.trim();
    if (t !== undefined && t !== "" && !pathOf(platform).isAbsolute(t)) out[k] = t;
  }
  return out;
}
