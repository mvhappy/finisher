// What the capability probe (plan 7D Decision 8, Task 5's `probe.ts`) learns about one
// `(version, flags hash, OS)`, as the launch plan (Task 4) reads it. Kept apart from `probe.ts`
// so the launch plan does not depend on the probe's process code; `probe.ts` re-exports it.
import type { CliModel } from "../catalogue/cli-models.ts";
import type { SandboxProbe } from "./bash-sandbox.ts";

/** The probe's settings canary (Decision 4): `outputStyle` in its settings, `output_style` in `initialize` and init. */
export const CANARY_STYLE = "Explanatory";

export interface ProbeResult {
  readonly version: string;
  /**
   * How permission prompts reach Finisher (Decision 10): `stdio` (`can_use_tool` control
   * requests, `--permission-prompt-tool stdio`) or `mcp` (the documented fallback: the
   * `finisher` SDK MCP server's `approve` tool, `--permission-prompt-tool mcp__finisher__approve`).
   */
  readonly permissionPath: "stdio" | "mcp";
  /**
   * The CLI's tool set as the unsigned probe's init listed it (every tool Finisher maps, Task 4's
   * `CLI_TOOLS`). Empty when the probe was `initPending` and when a session's init completed it:
   * a session's subset is never recorded here.
   */
  readonly tools: readonly string[];
  readonly models: readonly CliModel[];
  readonly capabilities: readonly string[];
  /**
   * `--restricted` replaces `--setting-sources user` (Decision 1): set only for a version whose
   * probe saw it keep the SDK MCP server, the `--tools` names, `--settings` and the sign-in.
   * *Task 5 review:* the probe never sets it, so it stays off (and the flags hash covers only the
   * `--setting-sources user` launch) until Task 0's signed-in half confirms the sign-in survives;
   * the task that turns it on probes and hashes the `--restricted` launch too.
   */
  readonly restricted?: boolean;
  /**
   * Claude Code's own Bash sandbox on this host for this flags hash (`bash-sandbox.ts`): whether
   * `sandbox status` says it starts, and the confinement proof when one ran. Absent where the
   * flags write no sandbox keys (the setting off, Windows, the CLI under Finisher's profile).
   */
  readonly bashSandbox?: SandboxProbe;
  /**
   * The unsigned probe launched `--permission-mode auto` and its init said `default` (an unsigned
   * CLI may not show auto mode): the first real instance's init completes it (7D Task 20 item 4,
   * Decision 8's `initPending` pattern). TODO(7D Task 18): the unsigned and signed-in init's
   * `permissionMode` under `--permission-mode auto`.
   */
  readonly autoPending?: true;
  /**
   * Step 2 is pending the first instance (Decision 8): `initialize` showed an account other than
   * exactly the unsigned one, so the probe sent no prompt; the first real instance's init must
   * pass `checkInit` before `completeProbe` clears this (`tools` stays empty).
   */
  readonly initPending?: true;
}
