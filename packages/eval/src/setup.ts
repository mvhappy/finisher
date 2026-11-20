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
//   line that carried it, on a scratch project of the same name beside the key's (`<project>-
//   replay-<label>`), then closed. The lines run with the key's project as their working
//   directory, so `asset add media/x.mp4` imports the very file (same absolute path, same
//   fingerprint) and fixtures and generated media are not made twice. Ids are allocated from
//   per-project counters, so the replay's agree with the key's project up to the left-out
//   line, and after it too when that line allocates none (a delete, a trim, a parameter): the
//   task's to keep so. The key's project, its main branch and its history are not touched, and
//   the session's credential cannot reach the scratch project.
// - A line that exits non-zero, prints no JSON, or a labelled line without a txId is a
//   `SetupError`: the key is `infra` (Decision 10), retried once.
import { spawnSync } from "node:child_process";
import { copyFileSync, mkdirSync } from "node:fs";
import { dirname, isAbsolute, join, normalize, sep } from "node:path";
import type { EvalTask } from "./generated/eval-types.ts";
import { type ResolvedFixture, FixtureError, cacheDirFrom, resolveFixtures } from "./fixtures.ts";
import { GENERATE, generateMedia } from "./media.ts";
import { type ServerRef, localCall } from "./server.ts";

export class SetupError extends Error {
  readonly code = "EVAL_SETUP_FAILED";
  constructor(message: string) {
    super(message);
    this.name = "SetupError";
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

/** The variables a `fin` the runner runs must not inherit: it is the `local` principal of the eval server, nobody else. */
const NOT_INHERITED = ["FIN_SERVER", "FIN_CREDENTIAL", "FIN_PROJECT_DIR", "FIN_CALL", "FIN_AUTHOR"];

/** Runs `fin <argv> --project <dir>` (in `cwd`, default the project) against the eval server (its `finisherd.json`), whatever the exit code. */
export function runFin(fin: string, server: ServerRef, projectDir: string, argv: readonly string[], cwd: string = projectDir): FinResult {
  const env: Record<string, string | undefined> = { ...process.env, FIN_SERVER_DATA: server.serverData, FIN_TRAINING: "off" };
  for (const k of NOT_INHERITED) delete env[k];
  const r = spawnSync(fin, [...argv, "--project", projectDir], { cwd, encoding: "utf8", env, timeout: 120_000 });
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

/** Makes the key's project at `dir` (as `local`) and copies the fixtures in; answers its id. */
export async function makeProject(server: ServerRef, dir: string, name: string, fixtures: readonly ResolvedFixture[]): Promise<string> {
  const { projectId } = await localCall<{ projectId: string }>(server, "project.create", { dir, name, rate: "30" });
  for (const f of fixtures) {
    checkAs(f.as);
    const to = join(dir, f.as);
    mkdirSync(dirname(to), { recursive: true });
    copyFileSync(f.path, to);
  }
  return projectId;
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

/** Runs every setup line in order (fail-fast) and answers `setup.json`'s content. */
export async function runSetup(o: { fin: string; server: ServerRef; projectId: string; projectDir: string; lines: readonly (readonly string[])[] }): Promise<SetupInput> {
  const labels: Record<string, string> = {};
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
  return { snapshot: project, labels, txIds };
}

/** The labels the task's `matchesReplay` checks name, each once, in check order. */
export const replayLabels = (task: EvalTask): string[] => [...new Set(task.checks.flatMap((c) => (c.pred.type === "matchesReplay" ? [c.pred.without] : [])))];

/**
 * `replays.json`'s content for the key whose setup ran in `projectDir`, or `undefined` when no
 * check needs one: per label, the setup lines without that line on a scratch project, its main
 * branch read and the project closed.
 */
export async function buildReplays(o: { fin: string; server: ServerRef; task: EvalTask; projectDir: string }): Promise<{ without: Record<string, unknown> } | undefined> {
  const labels = replayLabels(o.task);
  if (labels.length === 0) return undefined;
  const without: Record<string, unknown> = {};
  for (const label of labels) {
    const dir = `${o.projectDir}-replay-${label}`;
    const projectId = await makeProject(o.server, dir, projectName(o.task), []);
    let left = 0;
    for (const [i, line] of o.task.setup.entries()) {
      if (line[0] === GENERATE) continue;
      const parsed = parseSetupLine(line);
      if (parsed.label === label) {
        left++;
        continue;
      }
      const r = runFin(o.fin, o.server, dir, parsed.argv, o.projectDir);
      if (r.status !== 0 || r.json === undefined) throw new SetupError(`replay without ${label}: setup line ${i + 1} (${parsed.argv.slice(0, 2).join(" ")}) exited ${r.status}`);
    }
    if (left !== 1) throw new SetupError(`replay without ${label}: ${left} setup lines carry the label`);
    const { project } = await localCall<{ project: unknown }>(o.server, "snapshot.get", { projectId, branch: "main" });
    without[label] = project;
    await localCall(o.server, "project.close", { projectId });
  }
  return { without };
}
