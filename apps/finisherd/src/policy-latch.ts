// A policy the server installs late (8I Task 11b/11c review): the analyzer offer and the hook
// stops come from the customise wiring, after the job engine has started recovering queued work.
// The server announces each one before the engine starts (`server.ts`); until it is installed, a
// check that needs it waits (`wait`) or refuses, never allows. A start that fails or a server that
// closes aborts it: waiters fail `SERVER_SHUTTING_DOWN`, so nothing waits for a later server.
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "./errors.ts";

export interface PolicyLatch {
  /** Waits until the policy is installed; fails once the latch is aborted. */
  wait(): Effect.Effect<void, FinError>;
  /** The policy is installed: waiters go on. */
  open(): void;
  /** The server stops before it was installed: waiters fail. A no-op once open. */
  abort(): void;
}

export function policyLatch(what: string): PolicyLatch {
  let settle: (e: FinError | undefined) => void = () => {};
  let settled: FinError | undefined | null = null;
  const done = new Promise<FinError | undefined>((r) => {
    settle = (e) => {
      if (settled !== null) return;
      settled = e;
      r(e);
    };
  });
  return {
    wait: () => Effect.flatMap(Effect.promise(() => done), (e) => (e === undefined ? Effect.void : Effect.fail(e))),
    open: () => settle(undefined),
    abort: () => settle(finError("SERVER_SHUTTING_DOWN", `the server stopped before ${what} was installed`, {}, "retry once the server is back")),
  };
}
