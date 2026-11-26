// Claude Code's own Bash sandbox (plan 7D Task 20 item 12; auto-modes plan AM-18, owner Q-B and
// Q-W, 2026-11-18): the `sandbox` keys an instance's settings carry, what the probe learns of the
// sandbox on this host, and the state each instance reports (`notice {bashSandbox}`).
//
// - **The keys** (`sandboxKeys`): read from the Claude Code 2.1.322 bundle's settings schema
//   (2.1.321 is not on the Linux VM; TODO(7D Task 18): the same keys on 2.1.321, signed in):
//   `sandbox.enabled: true`; `autoAllowBashIfSandboxed: false` (a sandboxed command is otherwise
//   allowed with no prompt, past the classifier and past manual mode's every-call ask);
//   `allowUnsandboxedCommands: false` (the per-call escape `dangerouslyDisableSandbox` is
//   ignored); and only the reach `fin` needs to `FIN_SERVER`: a Unix socket on Linux needs
//   `network.allowAllUnixSockets` (the schema: "allowUnixSockets … Ignored on Linux (seccomp cannot
//   filter by path)"), on macOS `network.allowUnixSockets: [<socket>]`; the agent listener's
//   loopback TCP `network.allowedDomains: ["127.0.0.1"]` (TODO(7D Task 18): whether the sandbox's
//   proxy lets a loopback port through). `failIfUnavailable` is never written (Gitea #49).
// - **No keys** on native Windows (Q-W: Claude Code's sandbox covers macOS, Linux and WSL2;
//   `Bash` runs through Git Bash unsandboxed), when the setting is off, when the CLI process runs
//   under Finisher's own agent profile (Linux with `CLAUDE_CONFIG_DIR`: there the profile confines
//   `Bash`, and its seccomp filter refuses the `unshare` and Unix sockets Claude Code's sandbox
//   needs, Gitea #259: no filter variant is built), and when the probe found that the sandbox
//   cannot start on this host (a sandbox that cannot start does not refuse: 2.1.322 to 2.1.327 run
//   `Bash` unconfined with only a stderr warning, even with `allowUnsandboxedCommands: false`;
//   checked unsigned with `socat` missing, Gitea #296).
// - **What the probe learns** (`sandboxStatus`): `claude --settings <file> sandbox status` (a
//   hidden command of 2.1.322 printing one JSON line: `enabled`, `unavailableReason`;
//   TODO(7D Task 18): on 2.1.321) says whether the sandbox starts here; a missing command or an
//   unreadable answer is "unavailable". That is what catches a start error (missing `bwrap` or
//   `socat`: the Linux VM's 2.1.322 reported "socat not installed").
// - **`"on"` needs proof, not the setting**: the probe's proof that a sandboxed `Bash` call
//   writes inside the workspace, is refused outside it and reaches `FIN_SERVER` is recorded as
//   `proof: "pass"`. 2.1.321 runs `Bash` only for a model turn: the probe pays for none (7D
//   Decision 8) and an unsigned CLI has no model (a `-p` user line `!cmd` is not run either,
//   checked on 2.1.322), so no proof can be recorded today (`ProbeDeps.bashSandboxProof`,
//   TODO(7D Task 18); an unsigned `claude mcp serve` runs the real `Bash` tool with no model turn,
//   a candidate route that waits on Gitea #296). Every instance with the sandbox available therefore reports
//   `"unavailable"` (`unproven`); a recorded failure (the outside write went through: a silent
//   fallback) is `"unavailable"` (`silentFallback`).
import type { ProviderEvent } from "@finisher/contracts";
import { type SessionSandbox, unconfinedOf } from "../sandbox-input.ts";
import { UNCONFINED_BASH_RESIDUAL } from "./residuals.ts";

/** The `sandbox` settings key (`launch.ts`' schema holds it to these values). */
export interface SandboxSettings {
  readonly enabled: true;
  readonly autoAllowBashIfSandboxed: false;
  readonly allowUnsandboxedCommands: false;
  readonly network?: {
    readonly allowAllUnixSockets?: true;
    readonly allowUnixSockets?: readonly string[];
    readonly allowedDomains?: readonly string[];
  };
}

/** What the probe learned of the sandbox for one flags hash (`ProbeResult.bashSandbox`). */
export interface SandboxProbe {
  /** `sandbox status` said it starts here. */
  readonly enabled: boolean;
  /** Why it does not (the CLI's `unavailableReason`, or `noStatus`), capped. */
  readonly reason?: string;
  /** The probe's confinement proof (module docs), when one ran. */
  readonly proof?: "pass" | "fail";
}

/** The state an instance reports (`notice {bashSandbox}`). */
export type BashSandboxState = "on" | "off" | "unavailable";

/** Why an instance's sandbox is not on. */
export type SandboxReason = "setting" | "windows" | "finisherProfile" | "notStarting" | "unproven" | "silentFallback";

/**
 * The CLI process runs under Finisher's own agent profile, which confines its `Bash` (module
 * docs; review S1): the profile enforced and the CLI process not `direct` (`unconfinedOf` false).
 * A launcher with Landlock off confines nothing, so it is not.
 */
export function underFinisherProfile(box: Pick<SessionSandbox, "mode" | "status" | "cliUnconfined"> | undefined): boolean {
  return box !== undefined && unconfinedOf(box) === false;
}

/** The keys for `os` with `fin` reaching `finServer` (module docs); undefined on Windows. */
export function sandboxKeys(os: NodeJS.Platform, finServer: string | undefined): SandboxSettings | undefined {
  if (os === "win32") return undefined;
  const base = { enabled: true, autoAllowBashIfSandboxed: false, allowUnsandboxedCommands: false } as const;
  if (finServer === undefined || finServer === "") return base;
  if (finServer.startsWith("tcp:")) return { ...base, network: { allowedDomains: ["127.0.0.1"] } };
  return os === "darwin" ? { ...base, network: { allowUnixSockets: [finServer] } } : { ...base, network: { allowAllUnixSockets: true } };
}

/** The placeholder endpoint of each `FIN_SERVER` kind, for the probe's flags hash (paths fixed). */
export const probeServer = (finServer: string | undefined): string => (finServer?.startsWith("tcp:") === true ? "tcp:127.0.0.1:1" : "/fin/server.sock");

/** One instance's sandbox: the keys its settings get and the state it reports. */
export interface InstanceSandbox {
  readonly keys?: SandboxSettings;
  readonly state: BashSandboxState;
  readonly reason?: SandboxReason;
  /** The CLI's own words on why it does not start, capped. */
  readonly detail?: string;
}

export interface SandboxInputs {
  /** `agents.claudeCode.bashSandbox` (default on). */
  readonly setting: boolean;
  readonly os: NodeJS.Platform;
  /** The CLI process runs under Finisher's agent profile (the launcher), not `direct`. */
  readonly underProfile: boolean;
  /** The probe's finding for this flags hash; absent: not probed (an older cache). */
  readonly probe?: SandboxProbe;
  readonly finServer?: string;
}

/** The keys and state of one instance (module docs). */
export function instanceSandbox(i: SandboxInputs): InstanceSandbox {
  if (!i.setting) return { state: "off", reason: "setting" };
  if (i.os === "win32") return { state: "unavailable", reason: "windows" };
  if (i.underProfile) return { state: "unavailable", reason: "finisherProfile" };
  if (i.probe === undefined || !i.probe.enabled) return { state: "unavailable", reason: "notStarting", ...(i.probe?.reason === undefined ? {} : { detail: i.probe.reason }) };
  const keys = sandboxKeys(i.os, i.finServer);
  if (i.probe.proof === "pass") return { ...(keys === undefined ? {} : { keys }), state: "on" };
  return { ...(keys === undefined ? {} : { keys }), state: "unavailable", reason: i.probe.proof === "fail" ? "silentFallback" : "unproven" };
}

/** The instance's notice (once per instance, `auto.ts` `startNotices`): its state and, unconfined, the residual's id. */
export function sandboxNotice(s: InstanceSandbox): ProviderEvent {
  const unconfined = unconfinedBash(s);
  return {
    type: "notice",
    name: "bashSandbox",
    details: { harness: "claudeCode", state: s.state, ...(s.reason === undefined ? {} : { reason: s.reason }), ...(s.detail === undefined ? {} : { detail: s.detail }), unconfined, ...(unconfined ? { residual: UNCONFINED_BASH_RESIDUAL.id } : {}) },
  };
}

/** `Bash` runs with no sandbox at all: neither Claude Code's nor Finisher's profile (the residual). */
export const unconfinedBash = (s: InstanceSandbox): boolean => s.state !== "on" && s.reason !== "finisherProfile";

/**
 * `sandbox status`'s one JSON line as the probe's finding (module docs): enabled only when the
 * CLI says `enabled: true` with no `unavailableReason`; anything else is unavailable.
 */
export function parseSandboxStatus(stdout: string): SandboxProbe {
  let o: unknown;
  try {
    o = JSON.parse(stdout.trim().split("\n").at(-1) ?? "");
  } catch {
    return { enabled: false, reason: "noStatus" };
  }
  if (typeof o !== "object" || o === null) return { enabled: false, reason: "noStatus" };
  const r = o as { enabled?: unknown; unavailableReason?: unknown };
  const reason = typeof r.unavailableReason === "string" && r.unavailableReason !== "" ? r.unavailableReason.slice(0, 512) : undefined;
  if (r.enabled === true && reason === undefined) return { enabled: true };
  return { enabled: false, reason: reason ?? "notEnabled" };
}
