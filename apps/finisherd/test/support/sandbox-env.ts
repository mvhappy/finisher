// The job host reads fin-sandbox's test hooks when it starts (`FIN_TEST_SANDBOX_STATUS`,
// `FIN_TEST_SANDBOX_READY`, `test-hooks` builds only): a test that needs an unconfined host (a kind
// that starts more processes, an assertion about an unconfined host) or the worker row sets them
// before its engine starts and restores them when the test ends (plan 7C Task 19, #424).
import { expect, onTestFinished } from "vitest";

const KEYS = { status: "FIN_TEST_SANDBOX_STATUS", ready: "FIN_TEST_SANDBOX_READY" } as const;

/** Sets the hooks for the rest of the current test. */
export function sandboxEnv(env: { readonly status?: "disabled"; readonly ready?: string }): void {
  for (const [k, name] of Object.entries(KEYS) as Array<[keyof typeof KEYS, string]>) {
    const value = env[k];
    if (value === undefined) continue;
    const saved = process.env[name];
    process.env[name] = value;
    onTestFinished(() => {
      if (saved === undefined) delete process.env[name];
      else process.env[name] = saved;
    });
  }
}

/** The job host confines nothing in this test: its kind needs more processes or it asserts an unconfined host. */
export const unconfinedHost = (): void => sandboxEnv({ status: "disabled" });

/**
 * Whether this host enforces the worker profile (the worker row forced on and Landlock working).
 * Else the test is skipped (reported as skipped, never as a pass), and fails under `FIN_REQUIRE_LANDLOCK=1` (as `warm-sandbox.test.ts`).
 */
export function workerEnforced(caps: { readonly profiles: { readonly worker: string } }, name: string, skip: (note?: string) => void): void {
  if (caps.profiles.worker === "enforced") return;
  expect(process.env.FIN_REQUIRE_LANDLOCK === "1", `${name}: FIN_REQUIRE_LANDLOCK=1 but the worker profile is ${caps.profiles.worker}`).toBe(false);
  skip(`the worker profile is ${caps.profiles.worker} on this host`);
}

/**
 * Whether this host enforces the `agent` profile (its row forced with `sandboxEnv({ ready: "agent" })`
 * until it is in `READY`, #551, and Landlock working): the twin of a test pinned to a host without
 * the row. Else it is skipped, and fails under `FIN_REQUIRE_LANDLOCK=1` (plan 7C Task 20, #425).
 */
export function agentEnforced(status: { readonly agent: { readonly kind: string } }, name: string, skip: (note?: string) => void): void {
  if (status.agent.kind === "enforced") return;
  expect(process.env.FIN_REQUIRE_LANDLOCK === "1", `${name}: FIN_REQUIRE_LANDLOCK=1 but the agent profile is ${status.agent.kind}`).toBe(false);
  skip(`the agent profile is ${status.agent.kind} on this host`);
}
