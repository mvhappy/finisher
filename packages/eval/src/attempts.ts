// The run's progress (plan 7H Decision 18): `attempts.jsonl` beside `runs.jsonl`, append-only,
// each line synced before the step it records goes on. Per key `<cli>:<task>:<attempt>`:
//
//   {type: "project", key, projectId}   a fresh project was made for the key (its fixtures copied)
//   {type: "setup", key}                every setup line exited 0 and `setup.json` is written
//   {type: "started", key, sessionId}   `agent.session.start` answered
//   {type: "scored", key}               the key's result is in `runs.jsonl`
//
// A later `project` line for a key replaces the earlier one (a project whose setup never
// finished is made again). `pnpm eval resume` reads this file to continue a run without
// running a finished key again: a key is scored when this file or `runs.jsonl` says so (a
// crash between the result and its `scored` line leaves the result, which is enough).
//
// `run.json` is the run's plan, written once when it starts: the CLIs, the tasks folder and the
// tasks, and the candidate `fin` with its BLAKE3. `resume` runs the same plan, and refuses a
// candidate `fin` whose bytes changed since.
import { spawnSync } from "node:child_process";
import { closeSync, existsSync, fsyncSync, mkdirSync, openSync, readdirSync, readFileSync, writeFileSync, writeSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { EvalTask } from "./generated/eval-types.ts";

export type AttemptLine =
  | { readonly type: "project"; readonly key: string; readonly projectId: string }
  | { readonly type: "setup"; readonly key: string }
  | { readonly type: "started"; readonly key: string; readonly sessionId: string }
  | { readonly type: "scored"; readonly key: string };

/** What the file says of one key, its latest project's lines only. */
export interface KeyState {
  readonly projectId?: string;
  readonly setupDone: boolean;
  readonly sessionId?: string;
  readonly scored: boolean;
}

const KEY = /^[A-Za-z0-9][A-Za-z0-9_.-]{0,63}:[a-z0-9-]{1,64}:[1-9][0-9]{0,2}$/;
const ID = /^[0-9A-Za-z_-]{1,64}$/;

export class AttemptsError extends Error {
  readonly code = "EVAL_ATTEMPTS_FILE";
  constructor(message: string) {
    super(message);
    this.name = "AttemptsError";
  }
}

function checkLine(v: unknown): asserts v is AttemptLine {
  const l = v as Record<string, unknown> | null;
  if (l === null || typeof l !== "object" || typeof l.key !== "string" || !KEY.test(l.key)) throw new AttemptsError("not an attempts line");
  const keys = Object.keys(l).sort().join(",");
  if (l.type === "project" && keys === "key,projectId,type" && typeof l.projectId === "string" && ID.test(l.projectId)) return;
  if (l.type === "setup" && keys === "key,type") return;
  if (l.type === "started" && keys === "key,sessionId,type" && typeof l.sessionId === "string" && ID.test(l.sessionId)) return;
  if (l.type === "scored" && keys === "key,type") return;
  throw new AttemptsError(`not an attempts line: ${JSON.stringify(Object.keys(l))}`);
}

/**
 * The lines of `file`, oldest first. A torn last line (a crash mid-write; no newline after it)
 * is dropped, since its step never went on; any other bad line names itself.
 */
export function readAttempts(file: string): AttemptLine[] {
  if (!existsSync(file)) return [];
  const text = readFileSync(file, "utf8");
  const lines = text.split("\n");
  if (!text.endsWith("\n")) lines.pop();
  const out: AttemptLine[] = [];
  lines.forEach((line, i) => {
    if (line === "") return;
    try {
      const v: unknown = JSON.parse(line);
      checkLine(v);
      out.push(v);
    } catch (e) {
      throw new AttemptsError(`${file}: line ${i + 1} is not an attempts line${e instanceof AttemptsError ? `: ${e.message}` : ""}`);
    }
  });
  return out;
}

/** Appends `line` and syncs it before returning. */
export function appendAttempt(file: string, line: AttemptLine): void {
  checkLine(line);
  mkdirSync(dirname(file), { recursive: true });
  const fd = openSync(file, "a");
  try {
    writeSync(fd, `${JSON.stringify(line)}\n`);
    fsyncSync(fd);
  } finally {
    closeSync(fd);
  }
}

/** The state of `key` from `lines`: a `project` line resets what followed an earlier one. */
export function keyState(lines: readonly AttemptLine[], key: string): KeyState {
  let s: { projectId?: string; setupDone: boolean; sessionId?: string; scored: boolean } = { setupDone: false, scored: false };
  for (const l of lines) {
    if (l.key !== key) continue;
    if (l.type === "project") s = { projectId: l.projectId, setupDone: false, scored: s.scored };
    else if (l.type === "setup") s.setupDone = true;
    else if (l.type === "started") s.sessionId = l.sessionId;
    else s.scored = true;
  }
  return s;
}

/** `run.json`. */
export interface RunPlan {
  readonly v: 1;
  readonly runId: string;
  readonly date: string;
  readonly createdAt: number;
  /** The `--cli` specs, in order (`fake`, `fake:null`, `local:<model>`). */
  readonly clis: readonly string[];
  readonly tasksDir: string;
  /** The task ids, in run order. */
  readonly tasks: readonly string[];
  /** The candidate `fin` (`--fin`) and its BLAKE3. */
  readonly fin?: { readonly path: string; readonly blake3: string };
  /** The server's real data folder when `server/` links to it (a run folder too deep for a socket, `server.ts` `shortServerData`). */
  readonly serverData?: string;
  /** Each signed-in CLI's home and account (`homes.ts`; #831). */
  readonly homes?: ReadonlyArray<{ readonly cli: string; readonly harness: string; readonly home: string; readonly authMethod?: string; readonly accountHash?: string }>;
}

/** Writes `run.json` for a new run; a run id already used is refused. */
export function writePlan(runDir: string, plan: RunPlan): void {
  const file = join(runDir, "run.json");
  if (existsSync(file)) throw new AttemptsError(`run ${plan.runId} exists already: resume it (pnpm eval resume ${plan.runId}) or pick another --run-id`);
  mkdirSync(runDir, { recursive: true });
  writeFileSync(file, `${JSON.stringify(plan, null, 2)}\n`);
}

export function readPlan(runDir: string): RunPlan {
  const file = join(runDir, "run.json");
  if (!existsSync(file)) throw new AttemptsError(`${runDir} has no run.json: not a run this runner started`);
  const plan = JSON.parse(readFileSync(file, "utf8")) as RunPlan;
  if (plan.v !== 1) throw new AttemptsError(`${file}: version ${String(plan.v)} is not 1`);
  return plan;
}

const REPO = fileURLToPath(new URL("../../../", import.meta.url));

/** A built binary: under `CARGO_TARGET_DIR` first, then `root`'s `target/`, then this checkout's; release before debug. */
export function findBinary(name: string, root: string, env: Readonly<Record<string, string | undefined>> = process.env): string {
  const exe = process.platform === "win32" ? `${name}.exe` : name;
  const roots = [...new Set([...(env.CARGO_TARGET_DIR ? [resolve(REPO, env.CARGO_TARGET_DIR)] : []), join(root, "target"), join(REPO, "target")])];
  const found = roots.flatMap((r) => [join(r, "release", exe), join(r, "debug", exe)]).find((p) => existsSync(p));
  if (found === undefined) throw new AttemptsError(`no ${exe} built under ${roots.join(" or ")}: run cargo build --release -p ${name}`);
  return found;
}

/**
 * The tasks of `tasksDir` (each `<id>/task.json`, checked by `fin-eval check-task`), in id
 * order; `only` keeps those named (an unknown one is refused).
 */
export function loadTasks(tasksDir: string, finEval: string, only: readonly string[] = []): Array<{ task: EvalTask; dir: string }> {
  if (!existsSync(tasksDir)) throw new AttemptsError(`no tasks folder ${tasksDir}`);
  const ids = readdirSync(tasksDir, { withFileTypes: true })
    .filter((d) => d.isDirectory() && existsSync(join(tasksDir, d.name, "task.json")))
    .map((d) => d.name)
    .sort();
  const unknown = only.filter((id) => !ids.includes(id));
  if (unknown.length > 0) throw new AttemptsError(`no task ${unknown.join(", ")} in ${tasksDir}`);
  return ids
    .filter((id) => only.length === 0 || only.includes(id))
    .map((id) => {
      const dir = join(tasksDir, id);
      const r = spawnSync(finEval, ["check-task", dir], { encoding: "utf8" });
      if (r.status !== 0) throw new AttemptsError(`task ${id} is not valid: ${(r.stderr || r.error?.message || "").trim()}`);
      const task = JSON.parse(readFileSync(join(dir, "task.json"), "utf8")) as EvalTask;
      if (task.id !== id) throw new AttemptsError(`task ${id}: its id is ${JSON.stringify(task.id)}, not its folder's`);
      return { task, dir };
    });
}

/** The BLAKE3 of a file, by fin-node (the one implementation). */
export async function blake3Of(file: string): Promise<string> {
  const { blake3Hex } = (await import(new URL("../../fin-node/index.js", import.meta.url).href)) as { blake3Hex(d: Uint8Array): string };
  return blake3Hex(readFileSync(file));
}

export const newRunId = (now = new Date()): string => `r${now.toISOString().replace(/[-:]/g, "").slice(0, 15)}-${Math.random().toString(16).slice(2, 6)}`;
