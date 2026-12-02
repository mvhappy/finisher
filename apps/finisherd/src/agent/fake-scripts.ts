// The scripted (fake) harness's switch and scripts (plan 7A Task 12), split from `wiring.ts`: it
// runs only in a test-hooks build with `FIN_TEST_HOOKS=1`, from the in-process options' scripts,
// a file `FIN_TEST_FAKE_SCRIPTS` names, or a default turn.
import { readFileSync } from "node:fs";
import { testHooks } from "@finisher/fin-node";
import type { FakeScript } from "./fake.ts";

/** The scripted harness exists only in a test-hooks build run with `FIN_TEST_HOOKS=1` (check-test-hooks). */
export function fakeAllowed(env: NodeJS.ProcessEnv = process.env): boolean {
  return env.FIN_TEST_HOOKS === "1" && testHooks !== undefined;
}

/** A plain turn for the fake when a test names no script: one message, then the end of the turn. */
const DEFAULT_FAKE: readonly FakeScript[] = [{ name: "echo", turns: [[{ emit: [{ type: "message", role: "assistant", blocks: [{ type: "text", text: "ok" }] }, { type: "turnCompleted", stopReason: "endTurn" }] }]] }];

/** The variable naming a JSON file of fake scripts, for a test that runs `finisherd` as a process (the e2e `sandbox` scenario). */
export const FAKE_SCRIPTS_ENV = "FIN_TEST_FAKE_SCRIPTS";

/**
 * The fake's scripts: the in-process options', else the file `FIN_TEST_FAKE_SCRIPTS` names, else
 * the default turn. Callers must check `fakeAllowed()` first (the only call site does); a file
 * that is not a non-empty list of scripts stops the boot.
 */
export function fakeScriptsOf(options: readonly FakeScript[] | undefined, env: NodeJS.ProcessEnv = process.env): readonly FakeScript[] {
  if (options !== undefined) return options;
  const file = env[FAKE_SCRIPTS_ENV];
  if (file === undefined || file === "") return DEFAULT_FAKE;
  let parsed: unknown;
  try {
    parsed = JSON.parse(readFileSync(file, "utf8"));
  } catch (e) {
    throw new Error(`${FAKE_SCRIPTS_ENV}: ${(e as Error).message}`);
  }
  const isScript = (x: unknown) => typeof x === "object" && x !== null && Array.isArray((x as { turns?: unknown }).turns);
  if (!Array.isArray(parsed) || parsed.length === 0 || !parsed.every(isScript)) throw new Error(`${FAKE_SCRIPTS_ENV}: ${file} is not a non-empty list of fake scripts`);
  return parsed as FakeScript[];
}
