// A key's starting project (plan 7H Decisions 1, 2): a fresh project in the run folder, the
// task's fixtures copied in from the cache, then the task's setup lines, each a `fin` argv run as
// the eval server's `local` principal and checked for exit 0.
//
// - **Fixtures** are copied to `<project>/<as>` (`as`: a plain relative path), so setup lines
//   name them relative to the project (`["asset", "add", "media/tone.wav"]`). A fixture missing
//   from the cache (or no cache) is a `FixtureMissing`: the key is `skipped: fixture`.
// - **Labels:** `fin` has no transaction label, so a setup line that starts with `--label <name>`
//   names the transaction it commits; the runner takes the two words out, runs the rest and
//   records `labels[name] = txId` (a `fin` command's own `--label`, as `marker add`'s, comes
//   after the command and is left alone). A labelled line that commits nothing fails setup.
// - **Generated media:** a line `--generate <kind> <path>` writes a generated file into the project
//   (`media.ts`; no media is committed) and commits nothing; the `fin asset add` lines import it.
// - **`setup.json`** (Decision 16) is `{snapshot, labels, txIds}`: the main branch after the last
//   line, the labels, and every txId the lines committed, oldest first (the units `onlyUndone`
//   protects).
// - **`replays.json`** (Decision 16; the `matchesReplay` predicate) is `{without: {<label>:
//   snapshot}}`: per label a `matchesReplay` check names, the setup lines replayed without the
//   line that carried it, on a scratch project of the same name beside the key's (a fresh
//   `<project>-replay-XXXXXX` folder this call makes, so its removal deletes nothing else), then closed. The key's
//   fixtures and generated media are copied into it first (a clone where the file system has
//   them: same bytes, same fingerprint, nothing made twice) and the lines run there, so
//   `asset add media/x.mp4` records the same `{root: project, path}` location as in the key's
//   project (run from the key's folder, the file lies outside the replay's project and is
//   recorded under a linked folder: #715). Only those files are copied: a setup line that
//   reads a file an earlier `fin` line wrote into the folder fails in the replay, and a fixture
//   or generated path must not carry `<tag>` (the replay's tag differs). Ids are allocated from
//   per-project counters, so the replay's agree with the key's project up to the left-out
//   line, and after it too when that line allocates none (a delete, a trim, a parameter): the
//   task's to keep so. The runner checks what it can: every id of the key's project after setup
//   must be in the replay (an id the left-out line allocated, or one a later line got shifted,
//   is not), else `ReplayTaskError`. The key's project, its main branch and its history are not
//   touched, and the session's credential cannot reach the scratch project, which is closed and
//   removed once read, or when its replay fails.
// - **Tagged ids** (spec 4 §4.9.7 question 11; `tag.ts`): a project mints `<kind><n>_<tag>`
//   (genesis `t1`, `t2`, `tl1` stay bare), the tag random per project, so a task names a minted
//   id `t3_<tag>`. When `<tag>` appears anywhere in the task, `makeProject` learns the project's
//   tag right after `project.create` from one `tx.commit {dryRun: true}` (a `track.add` bound to
//   `$x`, nothing kept): the text after the last `_` of `bindings.$x`; a failed dry run is a
//   `SetupError`. The key's setup and oracle lines, its prompt and `fin-eval score`'s task are a
//   resolved copy of the task (`<key>/task.json`, every string value with the key's tag; the task
//   file is untouched); a replay's lines get the replay project's own tag, and its snapshot is
//   retagged to the key's (whole strings and keys `<kind><n>_<replay tag>` only) before the id
//   check and `replays.json`. After setup, a project that minted ids none of which carries the
//   learnt tag is a `SetupError`; a `<tag>` the substitution cannot reach (an object key) is a
//   `TagTaskError` (`EVAL_TASK_ERROR`).
// - A line that exits non-zero, prints no JSON, or a labelled line without a txId is a
//   `SetupError`: the key is `infra` (Decision 10), retried once. A replay a task cannot have
//   (its label on other than one line, ids that shift, or a later line that fails without the
//   left-out one, having passed in the full setup) is a `ReplayTaskError`, a task error
//   that stops the run: a retry would fail the same way.
import { spawnSync } from "node:child_process";
import { constants, copyFileSync, mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { dirname, isAbsolute, join, normalize, sep } from "node:path";
import type { EvalTask } from "./generated/eval-types.ts";
import { type ResolvedFixture, FixtureError, cacheDirFrom, resolveFixtures } from "./fixtures.ts";
import { GENERATE, generateMedia } from "./media.ts";
import { type ServerRef, localCall } from "./server.ts";
import { learnTag, retag, tagProblem, withTag } from "./tag.ts";

export class SetupError extends Error {
  readonly code = "EVAL_SETUP_FAILED";
  constructor(message: string) {
    super(message);
    this.name = "SetupError";
  }
}

/** The task's replay cannot be what `matchesReplay` needs: a task error (`EVAL_TASK_ERROR`), not infra. */
export class ReplayTaskError extends Error {
  readonly code = "EVAL_TASK_ERROR";
  constructor(message: string) {
    super(message);
    this.name = "ReplayTaskError";
  }
}

/** A fixture the task needs is not in the cache: the key is skipped, never failed. */
export class FixtureMissing extends Error {
  readonly ref: string;
  constructor(ref: string, message: string) {
    super(message);
    this.name = "FixtureMissing";
    this.ref = ref;
  }
}

export interface SetupInput {
  readonly snapshot: unknown;
  readonly labels: Record<string, string>;
  readonly txIds: string[];
}

export interface FinResult {
  readonly status: number | null;
  readonly json: unknown;
  readonly stderr: string;
}

/** How long the replay's `project.close` may take: an unanswered close must not hold back the error that led to it. */
const CLOSE_DEADLINE_MS = 30_000;

/** `p`, or a rejection naming `what` after `ms` (the RPC itself has no deadline). */
function withDeadline<T>(p: Promise<T>, ms: number, what: string): Promise<T> {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const late = new Promise<never>((_, reject) => {
    timer = setTimeout(() => reject(new SetupError(`${what} did not answer in ${ms / 1000} s`)), ms);
  });
  return Promise.race([p, late]).finally(() => clearTimeout(timer));
}

/** `fin`'s exit codes for an unavailable server and an internal error (`crates/fin/src/output.rs`): infra, not the task's. */
const EXIT_UNAVAILABLE = 5;
const EXIT_INTERNAL = 6;

/** The variables a `fin` the runner runs must not inherit: it is the `local` principal of the eval server, nobody else. */
const NOT_INHERITED = ["FIN_SERVER", "FIN_CREDENTIAL", "FIN_PROJECT_DIR", "FIN_CALL", "FIN_AUTHOR"];

/** Runs `fin <argv> --project <dir>` (in the project folder) against the eval server (its `finisherd.json`), whatever the exit code. */
export function runFin(fin: string, server: ServerRef, projectDir: string, argv: readonly string[]): FinResult {
  const env: Record<string, string | undefined> = { ...process.env, FIN_SERVER_DATA: server.serverData, FIN_TRAINING: "off" };
  for (const k of NOT_INHERITED) delete env[k];
  const r = spawnSync(fin, [...argv, "--project", projectDir], { cwd: projectDir, encoding: "utf8", env, timeout: 120_000 });
  if (r.error) return { status: null, json: undefined, stderr: r.error.message };
  let json: unknown;
  try {
    json = JSON.parse(r.stdout);
  } catch {
    json = undefined;
  }
  return { status: r.status, json, stderr: r.stderr };
}

/** A fixture's `as`: a plain relative path inside the project. */
function checkAs(as: string): void {
  const n = normalize(as);
  if (as === "" || isAbsolute(as) || n.split(sep).includes("..") || n !== as.split("/").join(sep)) throw new SetupError(`fixture name ${JSON.stringify(as)} is not a plain relative path`);
}

/** Each fixture of `task` in the cache, or `FixtureMissing` naming the first ref that is not there. */
export function taskFixtures(task: EvalTask, opts: { root: string; env: Readonly<Record<string, string | undefined>> }): ResolvedFixture[] {
  if (task.fixtures.length === 0) return [];
  let cacheDir: string;
  try {
    cacheDir = cacheDirFrom(opts.env);
  } catch (e) {
    throw new FixtureMissing(task.fixtures[0]!.ref, (e as Error).message);
  }
  // An unknown ref is `EVAL_FIXTURE_UNKNOWN`, a task error (`pnpm eval check`'s to catch).
  return task.fixtures.map((u) => {
    try {
      return resolveFixtures([u], { root: opts.root, cacheDir })[0]!;
    } catch (e) {
      if (e instanceof FixtureError && e.code === "EVAL_FIXTURE_MISSING") throw new FixtureMissing(u.ref, e.message);
      throw e;
    }
  });
}

/** The name of a key's project (and of its replays, which must match it). */
export const projectName = (task: EvalTask): string => `eval ${task.id}`;

/** Makes the key's project at `dir` (as `local`) and copies the fixtures in; answers its id and, when `withTag`, the tag it mints under. */
export async function makeProject(server: ServerRef, dir: string, name: string, fixtures: readonly ResolvedFixture[], withTag = false): Promise<{ projectId: string; tag: string | undefined }> {
  const { projectId } = await localCall<{ projectId: string }>(server, "project.create", { dir, name, rate: "30" });
  let tag: string | undefined;
  if (withTag) {
    try {
      tag = await learnTag(server, projectId);
    } catch (e) {
      throw new SetupError(`the project's tag: ${(e as Error).message}`);
    }
  }
  for (const f of fixtures) {
    checkAs(f.as);
    const to = join(dir, f.as);
    mkdirSync(dirname(to), { recursive: true });
    copyFileSync(f.path, to);
  }
  return { projectId, tag };
}

/** A setup line without its leading `--label <name>`, and the name. */
export function parseSetupLine(line: readonly string[]): { argv: string[]; label?: string } {
  if (line[0] !== "--label") return { argv: [...line] };
  const label = line[1];
  if (label === undefined || label === "" || label.startsWith("-") || line.length < 3) throw new SetupError(`setup line ${JSON.stringify(line)}: --label needs a name and a command after it`);
  return { argv: line.slice(2), label };
}

const txIdOf = (json: unknown): string | undefined => {
  const t = (json as { txId?: unknown } | null)?.txId;
  return typeof t === "string" && t !== "" ? t : undefined;
};

/** Runs every setup line in order (fail-fast) and answers `setup.json`'s content; with `tag`, its ids must show it. */
export async function runSetup(o: { fin: string; server: ServerRef; projectId: string; projectDir: string; lines: readonly (readonly string[])[]; tag?: string | undefined }): Promise<SetupInput> {
  // Null-prototype: a label named `__proto__` is an own key like any other.
  const labels: Record<string, string> = Object.create(null) as Record<string, string>;
  const txIds: string[] = [];
  for (const [i, line] of o.lines.entries()) {
    if (line[0] === GENERATE) {
      // `--generate <kind> <path>`: generated media written into the project (`media.ts`), no `fin` run.
      const [, kind = "", path = ""] = line;
      if (line.length !== 3) throw new SetupError(`setup line ${i + 1}: ${GENERATE} takes a kind and a path`);
      checkAs(path);
      mkdirSync(dirname(join(o.projectDir, path)), { recursive: true });
      try {
        generateMedia(kind, join(o.projectDir, path));
      } catch (e) {
        throw new SetupError(`setup line ${i + 1}: ${(e as Error).message}`);
      }
      continue;
    }
    const { argv, label } = parseSetupLine(line);
    const r = runFin(o.fin, o.server, o.projectDir, argv);
    const code = (r.json as { error?: { code?: unknown } } | undefined)?.error?.code;
    if (r.status !== 0 || r.json === undefined) throw new SetupError(`setup line ${i + 1} (${argv.slice(0, 2).join(" ")}) exited ${r.status}${typeof code === "string" ? ` (${code})` : ""}`);
    const txId = txIdOf(r.json);
    if (txId !== undefined) txIds.push(txId);
    if (label !== undefined) {
      if (txId === undefined) throw new SetupError(`setup line ${i + 1} is labelled ${label} but committed no transaction`);
      if (Object.hasOwn(labels, label)) throw new SetupError(`setup label ${label} is used twice`);
      labels[label] = txId;
    }
  }
  const { project } = await localCall<{ project: unknown }>(o.server, "snapshot.get", { projectId: o.projectId, branch: "main" });
  const problem = o.tag === undefined ? undefined : tagProblem(snapshotIds(project), o.tag, "setup");
  if (problem !== undefined) throw new SetupError(problem);
  return { snapshot: project, labels, txIds };
}

/** The labels the task's `matchesReplay` checks name, each once, in check order. */
export const replayLabels = (task: EvalTask): string[] => [...new Set(task.checks.flatMap((c) => (c.pred.type === "matchesReplay" ? [c.pred.without] : [])))];

/**
 * Every id `snapshot` holds (a project as JSON): each `id` and `link` value below the project
 * itself, and the keys of its id-keyed maps (bins, assets, styles).
 */
export function snapshotIds(snapshot: unknown): Set<string> {
  const out = new Set<string>();
  const walk = (v: unknown): void => {
    if (Array.isArray(v)) {
      for (const x of v) walk(x);
      return;
    }
    if (v === null || typeof v !== "object") return;
    for (const [k, x] of Object.entries(v)) {
      if ((k === "id" || k === "link") && typeof x === "string") out.add(x);
      else walk(x);
    }
  };
  if (snapshot === null || typeof snapshot !== "object") return out;
  for (const [k, x] of Object.entries(snapshot)) {
    if (k === "id") continue;
    if ((k === "bins" || k === "assets" || k === "styles") && x !== null && typeof x === "object") for (const id of Object.keys(x)) out.add(id);
    walk(x);
  }
  return out;
}

/**
 * Why the replay's ids disagree with the key's project after setup, or `undefined`: an id of
 * the key's project the replay lacks was allocated by the left-out line, or shifted by it.
 */
export function replayIdProblem(label: string, key: unknown, replay: unknown): string | undefined {
  const have = snapshotIds(replay);
  const missing = [...snapshotIds(key)].filter((id) => !have.has(id)).sort();
  if (missing.length === 0) return undefined;
  return `replay without ${label}: the key's project holds ${missing.slice(0, 8).join(", ")}${missing.length > 8 ? ", …" : ""}, which the replay lacks: the left-out line must allocate no ids (a later line's ids would shift)`;
}

/** Copies the key's fixtures and generated media (`from`, the key's project folder) to the same relative paths in the replay's `to`. */
function copyProjectMedia(task: EvalTask, from: string, to: string): void {
  const rels = [...task.fixtures.map((f) => f.as), ...task.setup.filter((line) => line[0] === GENERATE).map((line) => line[2] ?? "")];
  for (const rel of new Set(rels)) {
    checkAs(rel);
    mkdirSync(dirname(join(to, rel)), { recursive: true });
    try {
      copyFileSync(join(from, rel), join(to, rel), constants.COPYFILE_FICLONE);
    } catch (e) {
      throw new SetupError(`replay: copying ${rel} from the key's project: ${(e as Error).message}`);
    }
  }
}

/**
 * `replays.json`'s content for the key whose setup ran in `projectDir`, or `undefined` when no
 * check needs one: per label, the setup lines without that line on a scratch project, its main
 * branch read (retagged to the key's `tag`, when the task names one) and the project closed.
 */
export async function buildReplays(o: { fin: string; server: ServerRef; task: EvalTask; projectDir: string; setup: unknown; tag?: string | undefined }): Promise<{ without: Record<string, unknown> } | undefined> {
  const labels = replayLabels(o.task);
  if (labels.length === 0) return undefined;
  // Null-prototype: a label named `__proto__` is an own key like any other.
  const without: Record<string, unknown> = Object.create(null) as Record<string, unknown>;
  for (const label of labels) {
    const left = o.task.setup.filter((line) => line[0] !== GENERATE && parseSetupLine(line).label === label).length;
    if (left !== 1) throw new ReplayTaskError(`replay without ${label}: ${left} setup lines carry the label (exactly one must)`);
    // A fresh folder this call owns (never an existing one: its removal below must delete nothing else).
    const dir = mkdtempSync(`${o.projectDir}-replay-`);
    let projectId: string | undefined;
    let ok = false;
    try {
      const made = await makeProject(o.server, dir, projectName(o.task), [], o.tag !== undefined);
      projectId = made.projectId;
      const replayTag = made.tag;
      copyProjectMedia(o.task, o.projectDir, dir);
      for (const [i, line] of o.task.setup.entries()) {
        if (line[0] === GENERATE) continue;
        const parsed = parseSetupLine(line);
        if (parsed.label === label) continue;
        const r = runFin(o.fin, o.server, dir, replayTag === undefined ? parsed.argv : withTag(parsed.argv, replayTag));
        // No answer, a timeout, the server unavailable or an internal error: infra, retried.
        if (r.status === null || r.json === undefined || r.status === EXIT_UNAVAILABLE || r.status === EXIT_INTERNAL) {
          throw new SetupError(`replay without ${label}: setup line ${i + 1} (${parsed.argv.slice(0, 2).join(" ")}) exited ${r.status}: ${r.stderr.split("\n")[0] ?? ""}`);
        }
        // Refused, having passed in the full setup: it needs the left-out line (a task error, not infra).
        if (r.status !== 0) throw new ReplayTaskError(`replay without ${label}: setup line ${i + 1} (${parsed.argv.slice(0, 2).join(" ")}) exited ${r.status}: it needs the left-out line`);
      }
      const read = (await localCall<{ project: unknown }>(o.server, "snapshot.get", { projectId, branch: "main" })).project;
      const tagged = replayTag === undefined ? undefined : tagProblem(snapshotIds(read), replayTag, `replay without ${label}`);
      if (tagged !== undefined) throw new SetupError(tagged);
      // The replay's ids under the key's tag, as the key's project names them.
      const project = replayTag === undefined || o.tag === undefined ? read : retag(read, replayTag, o.tag);
      const problem = replayIdProblem(label, o.setup, project);
      if (problem !== undefined) throw new ReplayTaskError(problem);
      without[label] = project;
      ok = true;
    } finally {
      // Closed and removed whatever happened (only its snapshot is kept); a project never made
      // leaves only the folder, removed too. On a failure, a close that fails too leaves the
      // folder (the server may still hold it) and does not hide the first error.
      const closed = projectId === undefined ? true : await withDeadline(localCall(o.server, "project.close", { projectId }), CLOSE_DEADLINE_MS, "project.close of the replay").then(
        () => true,
        (e: unknown) => {
          if (ok) throw e;
          return false;
        },
      );
      if (closed) rmSync(dir, { recursive: true, force: true });
    }
  }
  return { without };
}
