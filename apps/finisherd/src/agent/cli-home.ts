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
//   written, copied or chmodded (one exception, #290: `codex/exec-rules.ts` lists Codex's
//   `rules/` and reads its regular `*.rules` files' text; entries are `lstat`ed, a link entry is
//   not opened, but a hard link named `x.rules` is a regular file and is read: spec §8.6.2); the guard `stat`s the fixed-name secret files and lists only the
//   few credential folders whose secret names it cannot know, for their inodes (`cli-inventory.ts`;
//   `test/support/cli-home-spy.ts` holds it to that).
// - **The grant** (`grant`) is the CLI process's alone (`SpawnOptions.cliHome`): the home roots,
//   Claude Code's state paths on this OS (`~/.cache/claude-cli-nodejs` on Linux,
//   `~/Library/{Caches,Logs}/claude-cli-nodejs` on macOS, `~/.local/state/claude` on both; 7D Task
//   19 Step 0) and the Anthropic store the child resolves, `~/.config/anthropic` (owner 2026-11-15).
// - **Where no grant can be written** (`unconfinable`) the CLI runs without one: the whole
//   session `direct` on Windows, the CLI process alone `direct` under O5 (`sandbox.ts`):
//   - Windows (owner question O10): a CLI-only capability means the ACL broker walks the home
//     and rewrites the DACL of every object in it, the credential files included;
//   - Claude Code on `~/.claude` + `~/.claude.json` off Windows (owner question O5): verified on
//     2.1.321 (Task 19 Step 0) that the CLI rewrites `~/.claude.json` by temp-and-rename in
//     `$HOME` with a lock directory beside it, which Landlock cannot grant without `$HOME`
//     itself. With `CLAUDE_CONFIG_DIR` the file is `$CLAUDE_CONFIG_DIR/.claude.json` and the
//     directory grant covers it. Owner, 2026-11-16 (O5): this is the "launcher can't start"
//     case, as built: the CLI process alone `direct`, the agent's commands under the launcher
//     (review 7D-1 S1); Linux stays guard-only. TODO(7D O5(b)): after 7D lands, macOS grants
//     `~/.claude.json`, its temp files and its lock by name (Seatbelt), tested on the Mac.
// - **The `cliHome` rule** (`cliHomeRule`, `permissions.ts`): a CLI file tool's path in the home
//   is denied in every mode, except Claude Code's reads under `skills/`, `plugins/` and
//   `projects/<this session's encoded workspace>/`, and writes only under that folder's
//   `memory/` (its transcript, which `--resume` loads, is the CLI's to write, never a tool's;
//   spec §7.4). A leading `~` is the CLI's to expand, against its own `HOME` (`cli-paths.ts`).
//   Two layers (final owner decision 2026-11-15): with the CLI process under the launcher the
//   rule covers only its own home (`CliHome.own`); unconfined it covers every known home and the
//   profile's deny-read list besides (`cli-home-rule.ts` `ruleFor`).
import { mountPoints, testHooks } from "@finisher/fin-node";
import { setTestHooksProbe } from "./cli-home-core.ts";
import { setHostMountTable } from "./cli-kernel.ts";

setTestHooksProbe(() => testHooks !== undefined);
// Read when darwin asks (a module that stands fin-node in need not provide it).
setHostMountTable(hostMountTableFor(process.platform, () => mountPoints()));

/**
 * The mount table the guard's search check reads on `platform` (review 7D codexo-16 A1): fin-node's
 * `getfsstat` on darwin; none elsewhere (Linux reads `/proc/self/mountinfo` itself, Windows needs none).
 */
export function hostMountTableFor(platform: NodeJS.Platform, points: () => readonly string[]): (() => readonly string[]) | undefined {
  return platform === "darwin" ? points : undefined;
}

export { CLI_HOME_ENV, cliEnv, cliHomeHarness, ownHome, resolveCliHome, resolveNearest } from "./cli-home-core.ts";
export { type CliHome, type CliHomeRule, cliHomeRule, encodeProjectPath, knownHomes, type OwnScope, ruleFor, type Unconfinable, type UnconfinedGuard } from "./cli-home-rule.ts";
