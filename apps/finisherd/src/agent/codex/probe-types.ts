// What the Codex capability probe (plan 7E Decision 8, Task 8's `probe.ts`, reworked by Task 9S)
// learns about one `(pinned version, flags hash, OS, FIN_SERVER kind)`, as the launch plan
// (Task 7) reads it. Kept apart from `probe.ts` so the launch plan does not depend on the probe's
// process code (7D's pattern).
import type { CliModel } from "../catalogue/cli-models.ts";

/**
 * The session's mode (AM-1, owner D2b): `auto` when `agents.codex.guardian` is on (the guardian
 * reviews what the sandbox does not permit), `manual` when off (every request to a person).
 */
export type CodexMode = "auto" | "manual";

/**
 * What the probe's sandbox proof found for one mode (Task 9S item 4): `ok` (writes in the
 * workspace as the mode allows, refused outside it, `fin`'s server reached), `unavailable`
 * (Codex's own sandbox does not start here), `blocksFin` (it starts but `fin`'s server is not
 * reached), `notProbed` (Windows, Q-W: Codex's own Windows sandbox, no proof).
 */
export type CodexSandboxProof = "ok" | "unavailable" | "blocksFin" | "notProbed";

/** How `fin` reaches the server from a session (`FIN_SERVER`): the kind the proof reached. */
export type FinServerKind = "socket" | "pipe" | "tcp";

export interface CodexProbe {
  /** The version `initialize`'s `userAgent` names: the pin's. */
  readonly version: string;
  /** The mode it was taken for (review S4: `codexLaunch` refuses a probe of the other mode). */
  readonly mode: CodexMode;
  /** The `FIN_SERVER` kind its proof reached (review S4: `codexLaunch` refuses another kind's). */
  readonly finServer: FinServerKind;
  /** Whether it ran under Finisher's launcher (`probeSandbox`; #189): the key's, carried for the instance's completion. */
  readonly sandbox: "launcher" | "direct";
  /**
   * The sandbox proof for the probed mode (AM-8 reads it: `unavailable`/`blocksFin` → the
   * fallback, in both modes and for every `FIN_SERVER` kind; review B1, #292).
   */
  readonly codexSandbox: CodexSandboxProof;
  /** `model/list` as the probe saw it, signed out (Decision 10). */
  readonly models: readonly CliModel[];
}
