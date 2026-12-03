// The session sandbox's types and the parts of opening one that start nothing (plan 7C Task 11,
// 7D Task 3b): the mode from the `agent` profile's status, the launcher's endpoint per OS, the
// profile input's check and the Windows grant counting. `sandbox.ts` starts the processes
// (through `sandbox/launch.ts`).
import { lstat, realpath } from "node:fs/promises";
import { isAbsolute, relative, sep } from "node:path";
import type { FinError, Harness } from "@finisher/contracts";
import type { AgentInput, FinEndpoint } from "@finisher/core-types";
import { sandboxAgentCheck, type sandboxAgentDenyEntries, type sandboxAgentGrants } from "@finisher/fin-node";
import type { Effect } from "effect";
import { canonicalEndpoint } from "../auth/crypto.ts";
import { finError } from "../errors.ts";
import type { AclBroker } from "../sandbox/broker.ts";
import type { SandboxedChild } from "../sandbox/launch.ts";
import type { SweepOutcome } from "../sandbox/marked-sweep.ts";
import type { SandboxMechanism, SandboxStatus, SandboxWarning } from "../sandbox/status.ts";
import type { CliHomeRule, Unconfinable } from "./cli-home.ts";
import type { UserToolchainDeps } from "./sandbox-toolchain.ts";

export { type ChildExit, LAUNCHER_UNAVAILABLE, REAP_GRACE_MS, type SandboxedChild } from "../sandbox/launch.ts";

export type SandboxMode = "launcher" | "direct";

export interface SpawnOptions {
  /**
   * Inside the session's workspace or the shared workspace, both granted (spec §8.5): on
   * Windows a container's process needs its working directory granted, and Node reads the
   * nearest `package.json` above it (S9 point 8), so it never starts elsewhere.
   */
  readonly cwd: string;
  readonly stdio: "pipe";
  /** Read roots this process needs beyond the session's (a harness's own files). */
  readonly extraRead?: readonly string[];
  /**
   * Names this process adds over the sandbox's `env` (plan 7D Task 3b): only the harness's
   * (`harnessExtra`: Claude Code's switches, Codex's `NO_COLOR` and `FIN_CALL`), never a session name or a secret;
   * checked (`assertSpawnEnv`, then `assertSessionEnv` on the merge) before anything starts.
   */
  readonly env?: Readonly<Record<string, string>>;
  /**
   * This process is the CLI itself (plan 7D Task 19, spec §8.6.3): set only by the adapters'
   * CLI spawn and by detection's, never by any other process (Claude Code's `Bash` is the CLI's child).
   * Its environment gets `finisherd`'s own `HOME`, `SHELL` and home variable (`cliEnv`, checked
   * in CLI mode) and, under the launcher, its input the grant on the CLI's home (`cli_home`).
   * A sandbox without a CLI home (the probe's, a built-in harness) refuses it.
   */
  readonly cliHome?: true;
  /**
   * Called as the last step before the process is started, after every await of the spawn (the
   * cwd, the extra reads and their grants): a throw refuses the start (review of ec8451e37, #874:
   * the CLI file is the one detection checked; `checkProbed`). It gets the environment the process
   * starts with (#831: the Codex home that decides which code-mode host Codex starts).
   */
  readonly beforeExec?: (env: Readonly<Record<string, string | undefined>>) => void;
  /**
   * A Codex process that can run a model turn, and so start the code-mode host (#831): its
   * `CODEX_HOME` is set explicitly, never left to Codex's own resolution. `throwaway`: a host
   * sandbox's (the probe's) throwaway home's `.codex`, made. `chosen`: the session's CLI process,
   * the chosen home (the default `~/.codex` included) when it is a fully qualified existing folder.
   * Detection's processes (`--version`, the schema, the account read) start no turn and set none.
   */
  readonly codexHome?: "throwaway" | "chosen";
  /**
   * The one program this process starts itself, also in `extraRead` (Codex's code-mode host,
   * #831, after `codex/host.ts` checked it): under the launcher, off Windows, the input's
   * `helper`, the only other file the agent profile may grant inside the harness's own denied
   * CLI home (a standalone Codex's `~/.codex`, as one file, like the program; #874).
   */
  readonly helper?: string;
  /**
   * The program's package manifest (Codex's `codex-package.json`, #831), never in `extraRead`:
   * its resolver tests it to find the package, and so the `helper`. It must be a regular file at
   * this path (no link at it or above it: the spawn refuses one), passed as it is, never
   * resolved. Under the launcher, off Windows, the input's `packageManifest`, which the agent
   * profile grants only as the program's own package's manifest, as one regular file; on
   * Windows under the launcher refused (`SANDBOX_UNAVAILABLE`: its broker grants by name).
   */
  readonly packageManifest?: string;
}

export interface SessionSandbox {
  /**
   * The session environment (spec §8.5), `FIN_PROJECT_DIR` included; a host sandbox's has no
   * `FIN_*` connection, project, credential or sign-in store variable (`hostEnv`).
   */
  readonly env: Readonly<Record<string, string>>;
  /** The `agent` profile's status when the sandbox opened (the mechanism's, whatever `mode` is). */
  readonly status: SandboxMechanism;
  /** How its processes start; under the launcher, the CLI process alone may start `direct` (`cliUnconfined`). */
  readonly mode: SandboxMode;
  /**
   * Set when the sandbox runs under the launcher but its CLI process starts `direct`, because
   * the CLI's home cannot be granted to it alone (owner question O5, `cli-home.ts`): every other
   * process (Finisher's shell) stays under the launcher with the home denied.
   */
  readonly cliUnconfined?: Unconfinable;
  /** The `agent` profile's persistent warning (`SANDBOX_DISABLED` where it runs unconfined). */
  readonly warning?: SandboxWarning;
  /** `workspace/<sessionId>/`, the session's working directory (a host sandbox's own). */
  readonly workspace: string;
  /**
   * `workspace` as configured (`<project>/workspace/<sessionId>`), never resolved: with
   * `workspace`, the session workspace its requests are judged against (`session-workspace.ts`,
   * #374). Absent on a host sandbox and a test's own: requests resolve the workspace per request.
   */
  readonly workspaceGiven?: string;
  /** `workspace/shared/`, resolved as `workspace` is (it may be a link elsewhere); absent on a host sandbox (#365). */
  readonly shared?: string;
  /** Claude Code's CLI temporary directory outside server data (`cli-tmp.ts`, #189): `CLAUDE_CODE_TMPDIR`. */
  readonly cliTmp?: string;
  /**
   * The `cliHome` rule of this instance's CLI home (`permissions.ts`, spec §7.4): its roots,
   * resolved when the sandbox opened. Absent for a harness without one and for the probe.
   */
  readonly cliHome?: CliHomeRule;
  spawn(argv: readonly string[], opts: SpawnOptions): Effect.Effect<SandboxedChild, FinError>;
}

/**
 * What a provider request of `sb`'s session is told about confinement (`permissions.ts`, owner
 * Q3a): `true` where nothing confines its processes (`direct`, or a launcher that confines
 * nothing), `"cli"` where only the CLI process runs unconfined (its file tools' writes are held
 * to the workspace; Finisher's shell is confined), else `false`.
 */
export function unconfinedOf(sb: Pick<SessionSandbox, "mode" | "status" | "cliUnconfined"> | undefined): boolean | "cli" {
  if (sb === undefined) return false;
  if (sb.mode === "direct" || sb.status.kind !== "enforced") return true;
  return sb.cliUnconfined === undefined ? false : "cli";
}

/** What the launcher observed (spec §8.8): no path, only the root kind. */
export interface SandboxViolation {
  readonly sessionId: string;
  readonly op: "apply";
  readonly profile: "agent";
  readonly rootKind: "none";
}

export interface SessionSandboxDeps extends UserToolchainDeps {
  /** Server data, links resolved. */
  readonly serverData: string;
  readonly projectDirOf: (projectId: string) => string | undefined;
  /**
   * Every project folder the server knows (the registry and `app.db`), read afresh at each check:
   * their workspaces are every session's writable area (review 7D codexo-14, `cli-overlap.ts`).
   */
  readonly projectDirs?: () => readonly string[];
  /** Every session folder an agent can write (each session that has not ended: `<project>/workspace/<id>`), from the server's metadata (review 7D codexo-15 S2). */
  readonly sessionRoots?: () => readonly string[];
  /** Our own `fin`, readable inside the sandbox. */
  readonly finPath: string;
  /** The local socket (or the pipe on Windows): `FIN_SERVER` where no listener is used. */
  readonly localEndpoint: string;
  /** The agent listener's endpoint, started on first need (Linux). */
  readonly agentListener?: () => Promise<string>;
  /**
   * A `direct` session of this harness on Linux is given the agent listener as `FIN_SERVER`, not
   * the local socket (Gitea #296, owner Q2): Claude Code's own Bash sandbox lets `fin` reach one
   * loopback host:port through its proxy, and allows no single Unix socket on Linux.
   */
  readonly listenerFor?: (harness: Harness) => boolean;
  /** The roots of the libraries the project references. */
  readonly libraryRoots?: (projectId: string) => Promise<readonly string[]>;
  readonly status?: () => SandboxStatus;
  readonly launcher?: () => string;
  readonly onViolation?: (v: SandboxViolation) => void;
  readonly platform?: NodeJS.Platform;
  readonly parent?: NodeJS.ProcessEnv;
  /** How long a killed process group may take to go at scope close (default 5 s). */
  readonly killGraceMs?: number;
  /** The server's log: a marked sweep at scope close that did not finish (`sandbox/marked-sweep.ts`). */
  readonly log?: (message: string) => void;
  /** The marked sweep at scope close (default `sweepMarked`; tests). */
  readonly markedSweep?: (marker: string) => Promise<{ readonly outcome: SweepOutcome; readonly killed: readonly number[] }>;
  /** Windows: the server's ACL broker (plan 7C Task 10). */
  readonly acl?: AclBroker;
  /** Windows: admits a container SID on the server's pipe (`PipeServer.allow`). */
  readonly allowPipe?: (sid: string) => void;
  /** The ACEs a launch needs (default: fin-node's `sandboxAgentGrants`). */
  readonly agentGrants?: typeof sandboxAgentGrants;
  /** The profile's deny entries for the unconfined guard (default: fin-node's `sandboxAgentDenyEntries`). */
  readonly agentDenyEntries?: typeof sandboxAgentDenyEntries;
  /** A container's SID by name (default: fin-node's `sandboxContainerSid`; tests). */
  readonly containerSid?: (name: string) => string | null;
  /** The open scopes per session owner (default: one per broker). */
  readonly sessionGrants?: SessionGrants;
  /**
   * Where the server's one host project folder (`fin-host-<hash>`, `ensureHostProject`) is made
   * (default: the OS temporary directory); each host sandbox uses `workspace/host-<ulid>/` in it.
   */
  readonly hostRoot?: string;
}

/**
 * The session sandboxes open per session (Windows, Task 10 review 2): a session's grants are
 * revoked when its last open scope closes, and a scope that opens while that revoke runs waits
 * for it before granting (a grant the broker still held would otherwise be skipped as covered,
 * then removed by the revoke).
 */
export class SessionGrants {
  readonly #open = new Map<string, number>();
  readonly #revoking = new Map<string, Promise<unknown>>();

  /** A scope of `owner` opens: waits for a revoke of `owner` still running. */
  async enter(owner: string): Promise<void> {
    this.#open.set(owner, (this.#open.get(owner) ?? 0) + 1);
    await this.#revoking.get(owner);
  }

  /** A scope of `owner` closes: `revoke` runs when it was the last. */
  async leave(owner: string, revoke: () => Promise<unknown>): Promise<void> {
    const n = (this.#open.get(owner) ?? 1) - 1;
    if (n > 0) {
      this.#open.set(owner, n);
      return;
    }
    this.#open.delete(owner);
    const p = (this.#revoking.get(owner) ?? Promise.resolve()).then(revoke).catch(() => 0);
    this.#revoking.set(owner, p);
    await p;
    if (this.#revoking.get(owner) === p) this.#revoking.delete(owner);
  }
}

const GRANTS = new WeakMap<AclBroker, SessionGrants>();

export function grantsOf(acl: AclBroker): SessionGrants {
  let g = GRANTS.get(acl);
  if (g === undefined) {
    g = new SessionGrants();
    GRANTS.set(acl, g);
  }
  return g;
}

/** How a profile's status (`agent` by default, or `hook`) starts processes, or the refusal. */
export function sandboxMode(m: SandboxMechanism, os: string, profile: "agent" | "hook" = "agent"): SandboxMode | FinError {
  switch (m.kind) {
    case "enforced":
      return "launcher";
    case "disabled":
      // F2: the launcher runs the program unconfined where Landlock is off; any other reason
      // (a profile not ready on this OS) is refused by the launcher, so it is not used.
      return m.reason === "landlockDisabled" ? "launcher" : "direct";
    case "unavailable":
      return finError(
        "SANDBOX_UNAVAILABLE",
        `the ${profile} sandbox cannot be applied on this host, so ${profile} processes do not start`,
        { profile, os, need: m.need },
        `This host needs ${m.need}.`,
      );
  }
}

export const canonical = (p: string) => realpath(p).catch(() => p);

/**
 * `p` itself when it is a regular file at that very path (`lstat`, and no link above it: its
 * realpath is `p`), else `PROVIDER_UNAVAILABLE {reason: codeModeHostMismatch}`: a Codex package
 * manifest is granted as the file it is, never a link's target (#831).
 */
export async function ownFile(p: string): Promise<string> {
  const [st, real] = await Promise.all([lstat(p).catch(() => undefined), realpath(p).catch(() => undefined)]);
  if (st?.isFile() === true && real === p) return p;
  throw finError(
    "PROVIDER_UNAVAILABLE",
    `Codex's package manifest ${p} is not a regular file at its own path${real !== undefined && real !== p ? ` (it leads to ${real})` : ""}, so the install is broken`,
    { harness: "codex", reason: "codeModeHostMismatch", at: p },
    "update or repair your Codex install (`npm install -g @openai/codex@latest`, or Codex's own installer again); then try again",
  );
}

/** `p` is `dir` or inside it (both canonical). */
export function within(p: string, dir: string): boolean {
  const r = relative(dir, p);
  return r === "" || (r !== ".." && !r.startsWith(`..${sep}`) && !isAbsolute(r));
}

/**
 * `FIN_SERVER` of a `direct` session: the local socket, or the agent listener where `listenerFor`
 * asks for it on Linux (#296). A listener that cannot start falls back to the socket, logged: the
 * session opens and its Bash sandbox reports `fin` unreachable, never a refusal for the sandbox
 * (review O10). On macOS the socket is resolved as the launcher's is, so the per-path
 * `allowUnixSockets` names the path `fin` binds (review O9).
 */
export async function directServer(deps: Pick<SessionSandboxDeps, "localEndpoint" | "agentListener" | "listenerFor" | "log">, harness: Harness, platform: NodeJS.Platform): Promise<{ env: string; fin: undefined }> {
  if (platform === "linux" && deps.agentListener !== undefined && deps.listenerFor?.(harness) === true) {
    try {
      return { env: await deps.agentListener(), fin: undefined };
    } catch (e) {
      deps.log?.(`finisherd: the agent listener did not start (${String(e).slice(0, 200)}); a ${harness} session gets the local socket, and its Bash sandbox cannot reach fin`);
    }
  }
  return { env: platform === "darwin" ? resolvedSocket(deps.localEndpoint, platform) : deps.localEndpoint, fin: undefined };
}

/** A socket path resolved as the handshake binds it (`/tmp`, `/var` are links on macOS); unresolvable, as given. */
function resolvedSocket(socket: string, platform: NodeJS.Platform): string {
  try {
    return canonicalEndpoint(socket, platform);
  } catch {
    return socket;
  }
}

/** `FIN_SERVER` and the policy's `fin` endpoint under the launcher, per OS. */
export async function launcherServer(deps: Pick<SessionSandboxDeps, "localEndpoint" | "agentListener">, platform: NodeJS.Platform): Promise<{ env: string; fin: FinEndpoint | undefined }> {
  if (platform === "win32") return { env: deps.localEndpoint, fin: { kind: "pipe" } };
  if (platform === "darwin") {
    // Resolved, as the handshake binds it: a sandboxed `fin` may not resolve a link on the way
    // (`/tmp`, `/var`), and the endpoint it compares would then be the link's (`endpointMismatch`).
    // Not there (yet): `fin` meets the same unresolved path.
    const socket = resolvedSocket(deps.localEndpoint, platform);
    return { env: socket, fin: { kind: "unixSocket", path: socket } };
  }
  if (deps.agentListener === undefined) throw finError("SANDBOX_UNAVAILABLE", "the agent listener is not available", { profile: "agent", os: "linux", need: "the agent listener" });
  const endpoint = await deps.agentListener();
  const port = Number(/^tcp:127\.0\.0\.1:(\d+)$/.exec(endpoint)?.[1]);
  if (!Number.isInteger(port) || port <= 0) throw finError("INTERNAL", "the agent listener's endpoint is not loopback TCP", { endpoint });
  return { env: endpoint, fin: { kind: "tcp", port } };
}

export function checkInput(input: AgentInput, os: string): void {
  const reason = sandboxAgentCheck(input);
  if (reason !== null) throw finError("SANDBOX_UNAVAILABLE", `the agent sandbox cannot be built: ${reason}`, { profile: "agent", os, need: reason });
}
