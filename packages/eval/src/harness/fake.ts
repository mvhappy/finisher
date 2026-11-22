// The `fake` variant (plan 7H Decision 3): the server's scripted `fake` harness
// (`apps/finisherd/src/agent/fake.ts`), zero cost, for CI and for proving each task solvable
// (`fake:oracle`, each oracle line a `fin` call on the session branch) and
// each check discriminating (`fake:null`, no edits).
//
// The fake has no tool runner in a server process (the runtime runs tools only for the built-in
// agent, and for the fake only when a test wires one in), so an oracle line runs as a CLI agent's
// command does: a `Bash` tool call (`toolStarted`, so the record counts it and sees its `fin`
// argv), the fake's `spawn` of `fin <argv>` in the session sandbox with the session's own
// credential, then `toolCompleted`. A line that fails is not seen as failed by the record; the
// checks see what it did not do.
//
// The fake takes its scripts from the file `FIN_TEST_FAKE_SCRIPTS` names when the server boots,
// one per session it opens, in order. So the driver writes, at each boot, the scripts of the
// sessions it will open on that boot, in run order (`scriptsFile`), counts the opens, and boots
// the server again (the same data) before an open the file did not foresee (an infra retry, a
// resumed run). It exists only in a test-hooks build of fin-node run with `FIN_TEST_HOOKS=1`.
import { existsSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import type { Harness } from "../drive.ts";
import type { EvalTask } from "../generated/eval-types.ts";

/** A fake script as the server reads it (`FakeScript`), as plain JSON. */
export interface FakeScriptJson {
  readonly name?: string;
  readonly turns: readonly (readonly unknown[])[];
}

export type FakeSolution = "oracle" | "null";

const TEST_BINARY = fileURLToPath(new URL("../../../fin-node/test/native/", import.meta.url));

const usage = { type: "usage", input: 10, output: 5, cacheRead: 0, cacheWrite: 0, reasoning: 0 };
const say = (text: string) => ({ type: "message", role: "assistant", blocks: [{ type: "text", text }] });

/** A word as a POSIX shell reads it back (single-quoted unless plain). */
const shellWord = (w: string): string => (/^[A-Za-z0-9_./:=@%+-]+$/.test(w) ? w : `'${w.replaceAll("'", "'\\''")}'`);

/** The steps that run `fin <argv>` as the session's agent, as one shell tool call. */
export function finCallSteps(fin: string, argv: readonly string[], id: string): unknown[] {
  const command = ["fin", ...argv].map(shellWord).join(" ");
  return [{ emit: [usage, { type: "toolStarted", providerId: id, tool: "Bash", input: { command } }] }, { spawn: [fin, ...argv] }, { emit: [{ type: "toolCompleted", providerId: id, ok: true, output: "" }] }];
}

/** The script that runs `task`'s oracle lines with `fin`, one after another. */
export function oracleScript(task: EvalTask, fin: string): FakeScriptJson {
  const steps = task.oracle.flatMap((argv, i) => finCallSteps(fin, argv, `o${i + 1}`));
  return { name: `oracle:${task.id}`, turns: [[...steps, { emit: [say("done")] }]] };
}

/** The script that edits nothing. */
export function nullScript(task: EvalTask): FakeScriptJson {
  return { name: `null:${task.id}`, turns: [[{ emit: [usage, say("nothing to do")] }]] };
}

export interface FakeOptions {
  readonly solution?: FakeSolution;
  /** Scripts by task id, in place of the solution's (tests). */
  readonly scripts?: Readonly<Record<string, FakeScriptJson>>;
}

/** `fake[:oracle|null]` → cli `fake` (oracle) or `fake-null`, variant `fake:<solution>`. */
export function fakeHarness(o: FakeOptions = {}): Harness {
  const solution = o.solution ?? "oracle";
  return {
    cli: solution === "oracle" ? "fake" : `fake-${solution}`,
    variant: `fake:${solution}`,
    harness: "fake",
    serverEnv: () => ({ FIN_TEST_HOOKS: "1", FIN_NODE_BINARY_DIR: process.env.FIN_NODE_BINARY_DIR ?? TEST_BINARY }),
    startFields: () => ({ harness: "fake" }),
    fakeScript: (task, fin) => o.scripts?.[task.id] ?? (solution === "oracle" ? oracleScript(task, fin) : nullScript(task)),
  };
}

/** Writes `scripts` to `<dir>/fake-scripts.json` and answers the server's variable, or nothing for none. */
export function scriptsFile(dir: string, scripts: readonly FakeScriptJson[]): Record<string, string> {
  if (scripts.length === 0) return {};
  const file = join(dir, "fake-scripts.json");
  writeFileSync(file, `${JSON.stringify(scripts)}\n`);
  return { FIN_TEST_FAKE_SCRIPTS: file };
}

/** Whether a test-hooks fin-node exists where the fake variant looks for it. */
export const fakeAvailable = (): boolean => existsSync(process.env.FIN_NODE_BINARY_DIR ?? TEST_BINARY);
