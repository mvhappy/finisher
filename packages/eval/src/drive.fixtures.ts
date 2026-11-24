// Synthetic tasks and helpers for the runner's tests (plan 7H Task 7). The real tasks are Task 11's;
// these are tiny, need no media, and each exercises one path of the driver. Run as a script
// (`node drive.fixtures.ts <options.json>`), it drives a run in its own process, so the resume
// tests can kill a runner with SIGKILL at a chosen point (`FIN_EVAL_TEST_CRASH`).
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath } from "node:url";
import { findBinary } from "./attempts.ts";
import { type DriveOptions, drive, type LoadedTask } from "./drive.ts";
import type { EvalTask } from "./generated/eval-types.ts";
import { type FakeScriptJson, fakeHarness } from "./harness/fake.ts";

export const REPO = fileURLToPath(new URL("../../../", import.meta.url));
export const FIN = findBinary("fin", REPO);
export const FIN_EVAL = findBinary("fin-eval", REPO);

const base = { v: 1, kind: "structure", fixtures: [], mode: "draft", role: "editor", budget: {} } satisfies Partial<EvalTask>;

/** A 1080x1920 timeline added beside the setup's: the oracle adds it, the null solution does not. */
export const FORMAT: EvalTask = {
  ...base,
  id: "tiny-format",
  title: "Tiny format",
  catches: "a timeline added with the asked format",
  brief: "Add a timeline named Vertical at 1080x1920.",
  // `--label base` is the runner's; `marker add`'s own `--label m1` stays.
  setup: [["--label", "base", "marker", "add", "--at", "1s", "--label", "m1"]],
  checks: [
    { id: "format", required: true, pred: { type: "timelineFormat", timeline: "@added", width: 1080, height: 1920 } },
    { id: "nothing-else", required: true, pred: { type: "unchangedExcept", kinds: ["timelineAdded"] } },
  ],
  oracle: [["timeline", "add", "--name", "Vertical", "--resolution", "1080x1920"]],
};

/** A setup line that fails: the key is infra, retried once. */
export const BAD_SETUP: EvalTask = { ...FORMAT, id: "tiny-bad-setup", catches: "a setup that cannot run", setup: [["item", "delete", "no-such-item"]] };

/** A fixture the manifest lists and the cache lacks: skipped. */
export const NEEDS_FIXTURE: EvalTask = { ...FORMAT, id: "tiny-fixture", catches: "a fixture not in the cache", fixtures: [{ ref: "absent", as: "media/absent.wav" }] };

/** A caption over the words fixture: the eval server has no fonts, so it is unmeasured. */
export const CAPTION: EvalTask = {
  ...FORMAT,
  id: "tiny-caption",
  catches: "a caption that must be measured",
  fixtures: [{ ref: "words", as: "media/words.json" }],
  setup: [
    ["track", "add", "--kind", "caption"], // t3_<tag>: a new project has t1 (video) and t2 (audio), genesis ids, bare
    ["caption", "import", "--words", "media/words.json", "--track", "t3_<tag>", "--style", "preset:bold"],
  ],
  checks: [{ id: "fits", required: true, pred: { type: "noOverflow" } }],
  oracle: [],
};

export const WORDS = Buffer.from(`${JSON.stringify([{ text: "hello", start: "0", end: "0.4" }, { text: "world", start: "0.5", end: "0.9" }])}\n`);

const sha = (b: Buffer): string => createHash("sha256").update(b).digest("hex");

/** A checkout of its own: `archive/`, `evals/fixtures.json` (words cached, absent not), a cache and a tasks folder. */
export function makeRoot(tasks: readonly EvalTask[]): { root: string; cache: string; tasksDir: string } {
  // Under /tmp where the user's TMPDIR is deep, as the e2e scenarios do (socket paths).
  const t = realpathSync(tmpdir());
  const root = realpathSync(mkdtempSync(join(Buffer.byteLength(t) > 40 && existsSync("/tmp") ? "/tmp" : t, "fe-")));
  const cache = join(root, "cache");
  const meta = { source: "test", release: "r1", licence: "CC0-1.0", licenceUrl: "https://example.org/l", licenceReadAt: "2026-11-18", attribution: "Example", url: "https://example.org/f" };
  const ABSENT = Buffer.from("absent");
  const items = [
    { id: "words", file: "words.json", sha256: sha(WORDS), bytes: WORDS.length, ...meta },
    { id: "absent", file: "absent.wav", sha256: sha(ABSENT), bytes: ABSENT.length, ...meta },
  ];
  mkdirSync(join(root, "evals"), { recursive: true });
  writeFileSync(join(root, "evals", "fixtures.json"), JSON.stringify({ v: 1, items }));
  mkdirSync(join(cache, sha(WORDS).slice(0, 16)), { recursive: true });
  writeFileSync(join(cache, sha(WORDS).slice(0, 16), "words.json"), WORDS);
  const tasksDir = join(root, "tasks");
  for (const task of tasks) {
    mkdirSync(join(tasksDir, task.id), { recursive: true });
    writeFileSync(join(tasksDir, task.id, "task.json"), JSON.stringify(task, null, 2));
  }
  mkdirSync(join(root, "archive"));
  return { root, cache, tasksDir };
}

export const loaded = (tasksDir: string, tasks: readonly EvalTask[]): LoadedTask[] => tasks.map((task) => ({ task, dir: join(tasksDir, task.id) }));

/**
 * Sessions the run's server holds (all projects). Opened read-write, though it only reads: the
 * first reader after a stopped server recovers its WAL, which a read-only connection cannot. On Windows a server that was just
 * stopped (or killed) keeps its files for a moment after its pid is gone, and the first reader's
 * WAL recovery fails `SQLITE_IOERR_TRUNCATE` (#488, 1546): an I/O error is retried for 10 s.
 */
export function sessionCount(runDir: string): number {
  const until = Date.now() + 10_000;
  for (;;) {
    const db = new DatabaseSync(join(runDir, "server", "control.db"));
    try {
      return (db.prepare("SELECT count(*) AS n FROM sessions").get() as { n: number }).n;
    } catch (e) {
      // SQLITE_IOERR and its extended codes (low byte 10).
      if (((e as { errcode?: number }).errcode ?? 0) % 256 !== 10 || Date.now() > until) throw e;
    } finally {
      db.close();
    }
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 100);
  }
}

/**
 * Whether a runner process killed itself (`crashPoint`'s `process.kill(pid, "SIGKILL")`): on POSIX
 * it ends by that signal; Windows has no signals, so it ends with none and a non-zero exit code.
 */
export function killedItself(r: { readonly status: number | null; readonly signal: string | null }, platform: NodeJS.Platform = process.platform): boolean {
  return platform === "win32" ? r.signal === null && r.status !== null && r.status !== 0 : r.signal === "SIGKILL";
}

/** What a scripted runner process takes: a drive's plain options and the fake's scripts. */
export interface ScriptedRun {
  readonly root: string;
  readonly runId: string;
  readonly runDir: string;
  readonly tasksDir: string;
  readonly tasks: readonly EvalTask[];
  readonly cache: string;
  readonly scripts?: Record<string, FakeScriptJson>;
  readonly abandonRunning?: boolean;
}

export function scriptedOptions(s: ScriptedRun, log: (l: string) => void): DriveOptions {
  return {
    root: s.root,
    runId: s.runId,
    runDir: s.runDir,
    tasks: loaded(s.tasksDir, s.tasks),
    harnesses: [fakeHarness(s.scripts ? { scripts: s.scripts } : {})],
    fin: FIN,
    finEval: FIN_EVAL,
    env: { FIN_MEDIA_FIXTURES: s.cache },
    ...(s.abandonRunning ? { abandonRunning: true } : {}),
    log,
  };
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const s = JSON.parse(readFileSync(process.argv[2]!, "utf8")) as ScriptedRun;
  const r = await drive(scriptedOptions(s, (l) => process.stdout.write(`${l}\n`)));
  process.stdout.write(`results ${r.results.length}\n`);
}
