// The CLI's own home (spec §8.6.1, §8.6.3, §7.4; plan 7D Task 19, owner decision 2026-11-14
// "the CLI's own home, as-is"): Claude Code runs on `~/.claude` with `~/.claude.json` (or
// `CLAUDE_CONFIG_DIR` from `finisherd`'s environment), Codex on `~/.codex` (or `CODEX_HOME`).
//
// - **The CLI process's environment** (`cliEnv`): `HOME` and `SHELL` (Windows `USERPROFILE`) are
//   `finisherd`'s own, and the home variable is passed only when `finisherd` has it, with the
//   same value, so the CLI finds its home and state as the plain CLI would. Every other process
//   of the session keeps `HOME` = `tmp/home` (`sandbox-env.ts`).
// - **Finisher never touches what is in the home.** `resolveCliHome` takes each root's `realpath`
//   once per sandbox (one per instance): the grant needs the resolved path, and the `cliHome`
//   rule compares a tool's resolved target with it. Nothing under a root is opened, read,
//   listed, written, copied or chmodded (`test/support/cli-home-spy.ts` holds it to that).
// - **The grant** (`grant`) is the CLI process's alone (`SpawnOptions.cliHome`): the home roots
//   and Claude Code's state paths under `HOME` (`~/.cache/claude-cli-nodejs`,
//   `~/.local/state/claude`; 7D Task 19 Step 0).
// - **Where no grant can be written** (`unconfinable`) the CLI runs without one: the whole
//   session `direct` on Windows, the CLI process alone `direct` under O5 (`sandbox.ts`):
//   - Windows (owner question O10): a CLI-only capability means the ACL broker walks the home
//     and rewrites the DACL of every object in it, the credential files included;
//   - Claude Code on `~/.claude` + `~/.claude.json` off Windows (owner question O5): verified on
//     2.1.321 (Task 19 Step 0) that the CLI rewrites `~/.claude.json` by temp-and-rename in
//     `$HOME` with a lock directory beside it, which Landlock cannot grant without `$HOME`
//     itself. With `CLAUDE_CONFIG_DIR` the file is `$CLAUDE_CONFIG_DIR/.claude.json` and the
//     directory grant covers it. macOS is built the same way until Task 18 validates
//     Seatbelt's sibling-name rule (O5(a) would grant it there). TODO(owner O5): the CLI
//     process alone `direct`, the agent's commands under the launcher (review 7D-1 S1).
// - **The `cliHome` rule** (`cliHomeRule`, `permissions.ts`): a CLI file tool's path in the home
//   is denied in every mode, except Claude Code's reads under `skills/`, `plugins/` and
//   `projects/<this session's encoded workspace>/`, and writes only under that folder's
//   `memory/` (its transcript, which `--resume` loads, is the CLI's to write, never a tool's;
//   spec §7.4). A leading `~` is the CLI's to expand, against its own `HOME` (`expandHome`).
import { realpath as fsRealpath } from "node:fs/promises";
import { homedir } from "node:os";
import { posix, win32 } from "node:path";
import type { Harness } from "@finisher/contracts";
import { testHooks } from "@finisher/fin-node";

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
export function cliHomeHarness(harness: Harness, parent: NodeJS.ProcessEnv = process.env, hooks: boolean = testHooks !== undefined): boolean {
  if (harness === "claudeCode" || harness === "codex") return true;
  return harness === "fake" && hooks && typeof parent.FIN_FAKE_HOME === "string" && parent.FIN_FAKE_HOME !== "";
}

const pathOf = (platform: NodeJS.Platform) => (platform === "win32" ? win32 : posix);

/** `finisherd`'s own home directory (`HOME`, Windows `USERPROFILE`, else the OS's). */
function ownHome(platform: NodeJS.Platform, parent: NodeJS.ProcessEnv): string {
  const h = platform === "win32" ? (parent.USERPROFILE ?? parent.HOME) : parent.HOME;
  return h !== undefined && h !== "" ? h : homedir();
}

/**
 * The names the CLI process's environment has over the session's (spec §8.6.1; owner question
 * O7, the recommended allow-list): `HOME` (Windows `USERPROFILE` too) and `SHELL` from
 * `finisherd`'s environment, and the harness's home variable only when `finisherd` has it.
 * TODO(owner O7): the allow-list, not `finisherd`'s whole environment.
 * TODO(owner O11): its `PATH` is the session's (`finisherd`'s own, §8.5) and the read lists are
 * not widened for the user's extensions, which run best effort (their failures are notices).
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
  /** Set where the session runs `direct` instead of granting the home (module docs). */
  readonly unconfinable?: Unconfinable;
}

/**
 * `p` resolved as far as it exists: its nearest existing ancestor's `realpath`, the components
 * past it as written (a grant through a link is refused by Landlock, `ELOOP`; review 7D-1 S6).
 * Only `realpath` is called, on `p` and its ancestors.
 */
async function resolveNearest(p: string, realpath: (p: string) => Promise<string>, platform: NodeJS.Platform): Promise<string> {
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
): Promise<CliHome | undefined> {
  if (!cliHomeHarness(harness, parent)) return undefined;
  const { join } = pathOf(platform);
  const home = ownHome(platform, parent);
  const name = CLI_HOME_ENV[harness]!;
  const set = parent[name] !== undefined && parent[name] !== "" ? parent[name] : undefined;
  const dir = set ?? join(home, harness === "codex" ? ".codex" : harness === "claudeCode" ? ".claude" : ".fake");
  const roots = harness === "claudeCode" && set === undefined ? [dir, join(home, ".claude.json")] : [dir];
  const real = await Promise.all(roots.map((r) => resolveNearest(r, realpath, platform)));
  const stateAt = harness === "claudeCode" && platform !== "win32" ? [join(home, ".cache", "claude-cli-nodejs"), join(home, ".local", "state", "claude")] : [];
  const state = await Promise.all(stateAt.map((p) => resolveNearest(p, realpath, platform)));
  // TODO(owner O5): Claude Code on `~/.claude.json` off Windows runs its CLI process `direct`.
  // TODO(owner O10): Windows grants no CLI home (the whole session `direct`).
  const unconfinable: Unconfinable | undefined =
    platform === "win32" && harness !== "fake" ? "O10" : harness === "claudeCode" && set === undefined && platform !== "win32" ? "O5" : undefined;
  return { harness, home, dir, roots, real, grant: [...real, ...state], ...(unconfinable === undefined ? {} : { unconfinable }) };
}

/** The `cliHome` rule's paths for one instance (spec §7.4), each as written and as resolved. */
export interface CliHomeRule {
  /** The CLI process's `HOME`, which a leading `~` names (`expandHome`). */
  readonly home: string;
  /** The home's roots: a path inside one is denied unless an exception below takes it. */
  readonly roots: readonly string[];
  /** Read: Claude Code's `skills/`, `plugins/` and `projects/<this session's encoded workspace>/`. */
  readonly read: readonly string[];
  /** Read and write: that `projects/` folder's `memory/` (auto memory). */
  readonly write: readonly string[];
}

/**
 * `p` with a leading `~` expanded as the CLI expands it (2.1.321's path helper: `~` and `~/…`
 * against `homedir()`, `~\…` too on Windows), else `p`. `~user` is no home of the CLI's.
 */
export function expandHome(p: string, home: string, platform: NodeJS.Platform = process.platform): string {
  if (p === "~") return home;
  if (p.startsWith("~/") || (platform === "win32" && p.startsWith("~\\"))) return pathOf(platform).join(home, p.slice(2));
  return p;
}

/** Whether `p` starts with the `~` a CLI expands (`expandHome`). */
export const namesHome = (p: string, platform: NodeJS.Platform = process.platform): boolean => expandHome(p, "\0", platform) !== p;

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
  const roots = [...new Set([...h.roots, ...h.real])];
  if (h.harness !== "claudeCode") return { home: h.home, roots, read: [], write: [] };
  const project = dirs.map((d) => join(d, "projects", encodeProjectPath(workspace)));
  return {
    home: h.home,
    roots,
    read: [...dirs.flatMap((d) => [join(d, "skills"), join(d, "plugins")]), ...project],
    write: project.map((d) => join(d, "memory")),
  };
}
