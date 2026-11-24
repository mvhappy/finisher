// A Claude Code instance's options and the port its CLI requests go to (`session.ts`, moved
// out of it to keep it within the size limit): what `ClaudeInstance.start` takes, the interrupt's
// and the close's timings, and `RequestPort` (`claude/permissions.ts` is the real one).
import type { FinError, ProviderEvent } from "@finisher/contracts";
import type { CallGate, ProjectedUsage, ProviderRef, RuntimeAnswer } from "../adapter.ts";
import type { EventSink } from "../cli/instances.ts";
import type { SandboxedChild } from "../sandbox.ts";
import type { LaunchPlan } from "./launch.ts";
import type { Denial, UsageSource } from "./map.ts";
import type { CheckOptions } from "./probe-check.ts";
import type { CliRequest, SystemInit } from "./protocol.ts";

/** Decision 16: how long the turn's `result` may take after the `interrupt` request. */
export const INTERRUPT_WAIT_MS = 5_000;
/** How long the turn's `result` (or the exit) may take after SIGINT, before the group kill. */
export const SIGINT_GRACE_MS = 2_000;
/** How long a closed instance may take to exit after its stdin's end (writing its transcript, which `--resume` reads) before it is killed. */
export const CLOSE_GRACE_MS = 2_000;
/**
 * How long a killed instance may take to be gone (the sandbox's group kill: SIGHUP under the
 * launchers, `REAP_GRACE_MS`, then SIGKILL) before `close` reports it still running.
 */
export const CLOSE_EXIT_WAIT_MS = 5_000;

/**
 * Where the CLI's requests other than the MCP handshake go (`can_use_tool`, an MCP `tools/call`,
 * `hook_callback`, a newer CLI's): `claudePermissions()` (Task 8) unless a test passes its own.
 */
export interface RequestPort {
  /**
   * A CLI request: the events it becomes (a `request` for the runtime), an answer line to write
   * now, or one to write when `later` settles.
   */
  request(requestId: string, r: CliRequest): { readonly events?: readonly ProviderEvent[]; readonly answer?: string; readonly later?: Promise<string | undefined> };
  /** The runtime's answer to a `request` event: the line to write, or why there is none. */
  respond(id: string, a: RuntimeAnswer): string | FinError;
  /** The CLI withdrew `requestId` (`control_cancel_request`). */
  cancel(requestId: string): readonly ProviderEvent[];
  /** Whether a prompt of this turn named the denied call (else its denial is the CLI's own). */
  asked?(d: Denial): boolean;
  /** Whether Finisher allowed a prompt for this call (`auto.ts`'s backstop; absent: never); `tool`/`input` match an id-less prompt. */
  approved?(toolUseId: string, tool?: string, input?: unknown): boolean;
  /** Whether a prompt of this turn named this call (`auto.ts`'s backstop; absent: never). */
  prompted?(toolUseId: string, tool?: string, input?: unknown): boolean;
  /** A `result` ended the turn: forget its prompts (the events of those it withdrew, `requestCancelled`). */
  turnEnded?(): readonly ProviderEvent[] | void;
}

export interface InstanceOptions {
  /** This instance's id (a ULID): every event carries it. */
  readonly instance: string;
  /** Default: the instance's own stream (`session().events`). */
  readonly sink?: EventSink;
  readonly child: SandboxedChild;
  readonly plan: Pick<LaunchPlan, "argv" | "tools" | "mcpTools" | "mode" | "asked">;
  /** The session's UUID (`--session-id`/`--resume=`): every user line names it. */
  readonly uuid: string;
  /** The init predicate's options (`signInIgnored` from the `initialize` answer). */
  readonly check?: CheckOptions;
  /** The adapter's own events (a dropped tool's notice), released with the first ones the gate lets through. */
  readonly notices?: readonly ProviderEvent[];
  /** The `initialize` answer's body (`control_response.response.response`). */
  readonly onInitialize?: (body: unknown) => void;
  /** The first init that passed the gate: the events it adds (an `untestedVersion` notice). */
  readonly onInit?: (init: SystemInit) => readonly ProviderEvent[];
  readonly requests?: RequestPort;
  /** Each `tool_use` as `map.ts` decodes it, before the runtime sees it (a shell call's window, AM-5). */
  readonly announce?: (providerId: string, tool: string, input: unknown) => void;
  readonly usage?: UsageSource;
  /** The runtime's budget check, once per turn (Task 9, Decision 15), with the turn's projection. */
  readonly gate?: CallGate;
  readonly projection?: () => ProjectedUsage;
  readonly interruptWaitMs?: number;
  readonly sigintGraceMs?: number;
  readonly closeGraceMs?: number;
  readonly exitWaitMs?: number;
  readonly ref: ProviderRef;
}
