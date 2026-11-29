// Claude Code's own Bash sandbox (plan 7D Task 20 item 12; auto-modes plan AM-18, owner Q-B and
// Q-W, 2026-11-18; Gitea #296, owner decisions 2026-11-26): the `sandbox` keys an instance's
// settings carry, what the probe learns of the sandbox on this host, what each session's own
// check finds, and the state each instance reports (`notice {bashSandbox}`).
//
// - **The keys** (`sandboxKeys`; the same on 2.1.321 to 2.1.327): `sandbox.enabled: true`;
//   `autoAllowBashIfSandboxed: false` (a sandboxed command is otherwise allowed with no prompt,
//   past the classifier and past manual mode's every-call ask); `allowUnsandboxedCommands: false`
//   (the per-call escape `dangerouslyDisableSandbox` is ignored); and only the one reach `fin`
//   needs to `FIN_SERVER` (owner Q2). The agent listener's loopback TCP is
//   `network.allowedDomains: ["127.0.0.1:<port>"]`, that one port: the sandbox gives `Bash` its
//   own network namespace (Linux) or refuses a raw loopback connect (macOS), and `fin` reaches the
//   port through the sandbox's HTTP proxy with a CONNECT tunnel (`crates/fin/src/proxy_tunnel.rs`).
//   A Linux session with this sandbox is always given the TCP listener (`sandbox.ts`
//   `listenerFor`): Linux has no per-socket allowance (seccomp refuses `socket(AF_UNIX)` unless
//   every socket is allowed), so `allowAllUnixSockets` is never written. macOS keeps the Unix
//   socket by name (`network.allowUnixSockets: [<socket>]`, enforced per path, verified).
//   `allowLocalBinding` and `enableWeakerNestedSandbox` are written `false` (on macOS the first
//   opens every loopback port; the second drops Linux's fresh `/proc`): `get_sandbox_dialog` does
//   not show them and a `--settings` scalar wins over the user's (review B3; both keys in the
//   2.1.321 and 2.1.327 bundles). `failIfUnavailable` is never written (Gitea #49, an opt-in
//   strict mode left as it is).
// - **No keys** on native Windows (Q-W: `Bash` runs through Git Bash unsandboxed), when the
//   setting is off, when the CLI process runs under Finisher's own agent profile (Linux with
//   `CLAUDE_CONFIG_DIR`: there the profile confines `Bash`, and its seccomp filter refuses the
//   `unshare` and Unix sockets Claude Code's sandbox needs, Gitea #259), and when the probe found
//   that the sandbox cannot start on this host (owner Q1: unavailable with the CLI's reason). A
//   sandbox that cannot start does not refuse on Linux: 2.1.321 to 2.1.327 run `Bash` unconfined
//   with only a stderr warning, even with `allowUnsandboxedCommands: false` (no `socat`); on macOS
//   a failed Seatbelt apply refuses `Bash` instead (exit 71). The notice says which.
// - **What the probe learns** (`sandboxStatus`): `claude --settings <file> sandbox status` (a
//   hidden command of 2.1.321 to 2.1.327 printing one JSON line: `enabled`, `unavailableReason`)
//   says whether the sandbox starts here; a missing command or an unreadable answer is
//   "unavailable" (missing `bwrap` or `socat`: "socat not installed").
// - **The proof** (`bash-proof.ts`, owner Q5): an unsigned `claude mcp serve` runs the real `Bash`
//   tool with no model turn; a run that writes inside the workspace, is refused outside it and
//   reaches a listener of the session's `FIN_SERVER` kind is `proof: "pass"`; `fail` is a silent
//   fallback (the outside write landed), `refused` a `Bash` that does not run, `unreached` a
//   confined `Bash` whose `fin` cannot reach the server, `readable` a confined `Bash` that read
//   the canary under the instance's `Read` denies (#189: the CLI version does not enforce them
//   for `Bash`, so server data and the user's credential files stay readable, the residual);
//   no answer leaves it unproven.
// - **The session's own check** (`sandbox-posture.ts`, owner Q3 and Q6): the user's settings merge
//   their arrays with Finisher's, so each instance asks its own CLI `get_sandbox_dialog` (free)
//   at start and reports the truth: loosened (commands that skip the sandbox, extra write folders,
//   extra connections) is not on, naming the setting and the file; extra websites alone stay on,
//   listed. Never a refusal.
import type { ProviderEvent } from "@finisher/contracts";
import { type SessionSandbox, unconfinedOf } from "../sandbox-input.ts";
import { UNCONFINED_BASH_RESIDUAL } from "./residuals.ts";

/** The `sandbox` settings key (`launch.ts`' schema holds it to these values). */
export interface SandboxSettings {
  readonly enabled: true;
  readonly autoAllowBashIfSandboxed: false;
  readonly allowUnsandboxedCommands: false;
  /** Pinned: the dialog does not show it, and a `--settings` scalar wins over the user's (#296 review B3). */
  readonly enableWeakerNestedSandbox: false;
  readonly network: {
    /** Pinned like `enableWeakerNestedSandbox`: on macOS `true` opens every loopback port. */
    readonly allowLocalBinding: false;
    readonly allowUnixSockets?: readonly string[];
    readonly allowedDomains?: readonly string[];
  };
  /** The holes in the instance's `Read` denies for its shell (`read-deny.ts`, #189): never in the probe's keys. */
  readonly filesystem?: { readonly allowRead: readonly string[]; readonly denyRead?: readonly string[]; readonly allowWrite?: readonly string[] };
}

/** The proof's verdict (module docs, `bash-proof.ts`); `readable`: confined, but the canary under a `Read` deny was read (#189). */
export type SandboxProof = "pass" | "fail" | "refused" | "unreached" | "readable";

/** What the probe learned of the sandbox for one flags hash (`ProbeResult.bashSandbox`). */
export interface SandboxProbe {
  /** `sandbox status` said it starts here. */
  readonly enabled: boolean;
  /** Why it does not (the CLI's `unavailableReason`, or `noStatus`), capped. */
  readonly reason?: string;
  /** The probe's confinement proof (module docs), when one ran. */
  readonly proof?: SandboxProof;
  /** The proof read #189's canary (`bash-proof.ts` target (d)); an older cache's result did not. */
  readonly canary?: true;
}

/** The state an instance reports (`notice {bashSandbox}`). */
export type BashSandboxState = "on" | "off" | "unavailable";

/** Why an instance's sandbox is not on. */
export type SandboxReason = "setting" | "windows" | "finisherProfile" | "notStarting" | "unproven" | "silentFallback" | "bashRefused" | "finUnreachable" | "readOpen" | "loosened" | "unchecked";

/** One way the user's (or a policy's) settings loosened Finisher's (`sandbox-posture.ts`). */
export interface Loosened {
  /** The setting, dotted (`sandbox.excludedCommands`). */
  readonly setting: string;
  /** What it adds, where it is a list. */
  readonly values?: readonly string[];
  /** The files it came from, or `managed policy (<sources>)`, or `unknown`. */
  readonly from: readonly string[];
}

/** What the session's own check found (`sandbox-posture.ts` `classifyPosture`). */
export interface Posture {
  /** The sandbox starts for this instance (`enabled`). */
  readonly started: boolean;
  /** The CLI's reason when it does not. */
  readonly reason?: string;
  readonly loosened: readonly Loosened[];
  /** Extra websites beyond Finisher's one allowance. */
  readonly sites: readonly string[];
  /** Finisher's own `Read` deny rules the sandbox ignores (`ignored_glob_patterns`, review S2). */
  readonly ignored?: readonly string[];
}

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
  const base = { enabled: true, autoAllowBashIfSandboxed: false, allowUnsandboxedCommands: false, enableWeakerNestedSandbox: false } as const;
  const network = { allowLocalBinding: false } as const;
  if (finServer === undefined || finServer === "") return { ...base, network };
  // The listener's one host:port, reached through the sandbox's proxy (module docs).
  if (finServer.startsWith("tcp:")) return { ...base, network: { ...network, allowedDomains: [finServer.slice("tcp:".length)] } };
  // A Linux session is given the listener; a socket there gets no allowance (never every socket).
  return os === "darwin" ? { ...base, network: { ...network, allowUnixSockets: [finServer] } } : { ...base, network };
}

/** The placeholder endpoint of each `FIN_SERVER` kind, for the probe's flags hash (paths fixed). */
export const probeServer = (finServer: string | undefined): string => (finServer?.startsWith("tcp:") === true ? "tcp:127.0.0.1:1" : "/fin/server.sock");

/** One instance's sandbox: the keys its settings get and the state it reports. */
export interface InstanceSandbox {
  readonly keys?: SandboxSettings;
  readonly state: BashSandboxState;
  readonly reason?: SandboxReason;
  /** The CLI's own words on why it does not start, or what was loosened, capped. */
  readonly detail?: string;
  /** What the user's settings loosened (the session's own check). */
  readonly loosened?: readonly Loosened[];
  /** Finisher's own `Read` deny rules the sandbox ignores (the session's own check, review S2). */
  readonly ignored?: readonly string[];
  /** Extra websites the user's settings allow (the session's own check). */
  readonly sites?: readonly string[];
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
  const k = keys === undefined ? {} : { keys };
  // Only a pass proved with the refused canary read (#189, review S4): an older cache's is unproven.
  if (i.probe.proof === "pass" && i.probe.canary === true) return { ...k, state: "on" };
  if (i.probe.proof === "pass") return { ...k, state: "unavailable", reason: "unproven" };
  return { ...k, state: "unavailable", reason: PROOF_REASON[i.probe.proof ?? "none"] };
}

const PROOF_REASON: Readonly<Record<Exclude<SandboxProof, "pass"> | "none", SandboxReason>> = { fail: "silentFallback", refused: "bashRefused", unreached: "finUnreachable", readable: "readOpen", none: "unproven" };

/**
 * The settings that let commands run outside the sandbox, or re-open what the instance's `Read`
 * denies refuse (`sandbox.filesystem.allowRead`, #189): loosened so, `Bash` may read as if unconfined.
 */
const SKIPS_SANDBOX = new Set(["sandbox.excludedCommands", "sandbox.allowUnsandboxedCommands", "sandbox.enabled", "sandbox.filesystem.allowRead"]);

/** `loosened by your Claude settings: <setting> (<values>) in <files>; …`, capped. */
const loosenedText = (l: readonly Loosened[]): string =>
  `loosened by your Claude settings: ${l.map((x) => `${x.setting}${x.values === undefined ? "" : ` (${x.values.join(", ")})`} in ${x.from.join(", ")}`).join("; ")}`.slice(0, 1024);

/**
 * The instance's state after its own check (module docs): only an instance whose keys were
 * written is checked. No readable answer never claims "on" (`unchecked`); a sandbox that does
 * not start for this instance is `notStarting` whatever the probe proved; what the user's
 * settings loosened turns a proved "on" into `loosened` (an unproven instance keeps its reason
 * and lists it); extra websites alone are listed with the state as it is.
 */
export function settleSandbox(sb: InstanceSandbox, p: Posture | undefined): InstanceSandbox {
  if (sb.keys === undefined) return sb;
  if (p === undefined) return sb.state === "on" ? { ...sb, state: "unavailable", reason: "unchecked" } : sb;
  if (!p.started) return { keys: sb.keys, state: "unavailable", reason: "notStarting", ...(p.reason === undefined ? {} : { detail: p.reason.slice(0, 512) }) };
  const sites = p.sites.length === 0 ? {} : { sites: p.sites };
  // Its `Read` denies dropped (review S2): reads are open to `Bash`, whatever the probe proved.
  const ignored = p.ignored ?? [];
  // A refused `Bash`, or one with `fin` cut off, keeps its reason (re-check 6): the rules are listed.
  if (ignored.length > 0 && (sb.reason === "bashRefused" || sb.reason === "finUnreachable")) return { ...sb, ignored, ...sites };
  if (ignored.length > 0) {
    const detail = `the sandbox ignores ${ignored.length} of Finisher's Read deny rules: ${ignored.join(", ")}`.slice(0, 1024);
    return { keys: sb.keys, state: "unavailable", reason: "readOpen", detail, ignored, ...(p.loosened.length === 0 ? {} : { loosened: p.loosened }), ...sites };
  }
  if (p.loosened.length === 0) return { ...sb, ...sites };
  const loosened = { loosened: p.loosened, ...sites };
  if (sb.state !== "on") return { ...sb, ...loosened };
  return { keys: sb.keys, state: "unavailable", reason: "loosened", detail: loosenedText(p.loosened), ...loosened };
}

/** The instance's notice (once per instance, `auto.ts` `startNotices`): its state and, unconfined, the residual's id. */
export function sandboxNotice(s: InstanceSandbox): ProviderEvent {
  const unconfined = unconfinedBash(s);
  return {
    type: "notice",
    name: "bashSandbox",
    details: {
      harness: "claudeCode",
      state: s.state,
      ...(s.reason === undefined ? {} : { reason: s.reason }),
      ...(s.detail === undefined ? {} : { detail: s.detail }),
      ...(s.loosened === undefined ? {} : { loosened: s.loosened }),
      ...(s.sites === undefined ? {} : { sites: s.sites }),
      ...(s.ignored === undefined ? {} : { ignored: s.ignored }),
      unconfined,
      ...(unconfined ? { residual: UNCONFINED_BASH_RESIDUAL.id } : {}),
    },
  };
}

/**
 * `Bash` may run with no sandbox at all, neither Claude Code's nor Finisher's profile (the
 * residual): not where Finisher's profile confines it, where it is refused, where it is confined
 * but `fin` is cut off, nor where the user's settings only widened it (unless they let commands
 * skip it or re-open denied reads). A confined `Bash` that read the proof's canary (`readOpen`,
 * #189) counts as unconfined: server data and the credential files are open to it.
 */
export function unconfinedBash(s: InstanceSandbox): boolean {
  if (s.reason === "finisherProfile") return false;
  // Commands the user's settings let skip the sandbox run unconfined, whatever else holds (review O6).
  if ((s.loosened ?? []).some((l) => SKIPS_SANDBOX.has(l.setting))) return true;
  // Dropped `Read` denies leave reads open to a `Bash` that runs (re-check 6).
  if ((s.ignored ?? []).length > 0 && s.reason !== "bashRefused") return true;
  return !(s.state === "on" || s.reason === "bashRefused" || s.reason === "finUnreachable" || s.reason === "loosened");
}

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
