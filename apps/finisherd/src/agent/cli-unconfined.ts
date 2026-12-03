// What an unconfined session's CLI file tools are refused besides the CLI homes (owner decision
// 2026-11-15, spec §8.6.4 trade-off 9; `CliHomeRule.unconfined`). Built at the sandbox's open.
//
// - **One source:** the `agent` profile's own deny-read list for this session's input
//   (`sandboxAgentDenyRead`, `fin_sandbox::profile::agent_deny_read`; the Rust drift test
//   `the_guards_deny_list_is_the_policys_on_every_os` holds the policy to it): server data, the
//   OS's sensitive home paths, Claude Code's project files. Not the profile itself: its reads are an
//   allow-list, and what that leaves out (other projects, personal files, a credential file not on
//   the list) stays readable while unconfined (spec §8.6.4, the residuals).
// - **Both spellings** (review 7D opus-r3 B1): the list for the profile's home and for the home the
//   CLI process is given, each entry as written and resolved by its nearest existing ancestor
//   (`realpath` only), so a linked `HOME`, a linked `~/.ssh` or linked server data is refused by its
//   real path too.
// - **The session's own folders** stay usable (review 7D opus-r3 S2): `settings/`, `tmp/`
//   (`TMPDIR`), `provider/` and `git/` to read, `tmp/` and `provider/` to write, as the profile has
//   them; `credential.json` stays refused. Claude Code's own Bash sandbox gets them and
//   `credential.json` as holes in its `Read` denies (`shell`, `claude/read-deny.ts`, #189).
// - **Claude Code's CLI temporary directory** (`CLAUDE_CODE_TMPDIR`, `cli-tmp.ts`, judge
//   2026-11-29): outside server data; its parent `fin-cli-<hash>/` is a root, the session's own
//   folder read, written and a shell hole.
// - Entries a CLI home's own rule already covers (`~/.claude`, `~/.claude.json`, `~/.codex`: the
//   profile's `cliHome` entries) are left to it, with its exceptions; any other kind of entry in
//   that home (a secret file, a sensitive path) stays on the guard (#874). `<server-data>/auth/` is listed for its keys' inodes.
import { dirname, join } from "node:path";
import type { AgentInput } from "@finisher/core-types";
import { sandboxAgentDenyEntries } from "@finisher/fin-node";
import { type CliHome, resolveNearest, type UnconfinedGuard } from "./cli-home.ts";
import { hostEnv, within } from "./cli-paths.ts";

/** The session's own folders the `agent` profile lets it read and write (`agent.rs` `SESSION_READ`). */
const SESSION_READ = ["settings", "tmp", "provider", "git"] as const;
const SESSION_WRITE = ["tmp", "provider"] as const;
/** What the session's shell reads of its own folder (`agent.rs` `SESSION_READ`, `fin`'s credential first): Claude Code's Bash holes (#189). */
const SHELL_READ = ["credential.json", ...SESSION_READ] as const;

/** The session's deny-read list (`sandboxAgentDenyEntries`), each entry as written and resolved. */
export async function denyRootsOf(input: AgentInput, os: string, platform: NodeJS.Platform, denyEntries: typeof sandboxAgentDenyEntries = sandboxAgentDenyEntries): Promise<string[]> {
  const listed = [...new Set(denyEntries(os, input).map((e) => e.path))];
  return [...new Set([...listed, ...(await Promise.all(listed.map((p) => resolveNearest(p, undefined, platform))))])];
}

/**
 * The guard (module docs); with `cliTmp` (Claude Code's CLI temporary directory, `cli-tmp.ts`,
 * #189), its parent `fin-cli-<hash>/` joins the roots (other sessions' folders there are refused)
 * and the session's own folder its read, write and shell lists.
 */
export async function unconfinedGuard(input: AgentInput, os: string, home: CliHome, platform: NodeJS.Platform, denyEntries: typeof sandboxAgentDenyEntries = sandboxAgentDenyEntries, cliTmp?: string): Promise<UnconfinedGuard> {
  const env = hostEnv(platform);
  const both = async (paths: readonly string[]) => [...new Set([...paths, ...(await Promise.all(paths.map((p) => resolveNearest(p, undefined, platform))))])];
  const tmp = cliTmp === undefined ? undefined : { parent: await both([dirname(cliTmp)]), own: await both([cliTmp]) };
  const inputs = home.home === input.home ? [input] : [input, { ...input, home: home.home }];
  const cliOwn = [...home.guarded, ...home.prefixes];
  // Only a `cliHome` entry in the CLI's own home is the CLI-home rule's; every other entry stays.
  const kept = inputs.flatMap((i) => denyEntries(os, i)).filter((e) => !(e.source === "cliHome" && cliOwn.some((c) => within(e.path, c, env))));
  const roots = await both([...new Set(kept.map((e) => e.path))]);
  const own = (names: readonly string[]) => both(names.map((n) => join(input.sessionDir, n)));
  const auth = await both([join(input.serverData, "auth")]);
  const plus = async (names: readonly string[]) => [...(await own(names)), ...(tmp?.own ?? [])];
  return {
    roots: [...roots, ...(tmp?.parent ?? [])],
    read: await plus(SESSION_READ),
    write: await plus(SESSION_WRITE),
    dirs: auth.map((dir) => ({ dir })),
    shell: await plus(SHELL_READ),
    ...(tmp === undefined ? {} : { cliTmp: tmp }),
  };
}
