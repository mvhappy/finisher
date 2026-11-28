// Which CLI home and account a run used (#831; owner decision 2026-11-28): eval runs use the
// owner's own signed-in homes (`CLAUDE_CONFIG_DIR`, else `~/.claude`; `CODEX_HOME`, else
// `~/.codex`), and `run.json` records which, with the plan's sign-in facts. The account hash is
// keyed by the server's data folder, so it names an account within one run only.
import { homedir } from "node:os";
import { join } from "node:path";
import type { SignInCheck } from "./guard.ts";
import { shownPath } from "./server.ts";

export interface RunHome {
  readonly cli: string;
  readonly harness: string;
  /** The home, `~/…` under the home folder. */
  readonly home: string;
  readonly authMethod?: string;
  readonly accountHash?: string;
}

const HOMES: Readonly<Record<string, { readonly env: string; readonly dir: string }>> = {
  claudeCode: { env: "CLAUDE_CONFIG_DIR", dir: ".claude" },
  codex: { env: "CODEX_HOME", dir: ".codex" },
};

/** The home and sign-in of each harness that has one, in harness order. */
export function homesOf(
  harnesses: ReadonlyArray<{ readonly cli: string; readonly harness: string }>,
  signIns: readonly SignInCheck[],
  env: Readonly<Record<string, string | undefined>> = process.env,
): RunHome[] {
  const out: RunHome[] = [];
  for (const h of harnesses) {
    const known = HOMES[h.harness];
    if (known === undefined) continue;
    const home = shownPath(env[known.env] || join(homedir(), known.dir));
    const s = signIns.find((x) => x.harness === h.harness);
    out.push({ cli: h.cli, harness: h.harness, home, ...(s?.authMethod === undefined ? {} : { authMethod: s.authMethod }), ...(s?.accountHash === undefined ? {} : { accountHash: s.accountHash }) });
  }
  return out;
}
