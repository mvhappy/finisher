// The land check's vitest step and its rerun (scripts/land-check.sh).
//
//   node scripts/land-vitest.mjs run <report.json> <vitest args>…
//   node scripts/land-vitest.mjs rerun <report.json>
//
// `run` is `vitest run <args>` (`pnpm exec vitest`; LAND_VITEST_CMD overrides it) with the default
// reporter and a JSON report at <report.json>; it keeps the output in <report.json>.log and the
// exit status in <report.json>.exit, and exits with vitest's status. A run killed by a signal
// (#1107: pnpm passes its child's on) exits 128+n and says so: the signal, how long it ran and the
// test files that had started and not ended (scripts/land-vitest-progress.mjs, in
// <report.json>.progress), also written to <report.json>.died for the rerun's refusal.
// `rerun` runs the files the report lists as failed once more, alone, and passes only when that
// run exits 0 with each of them passing. It refuses (fails, saying why) when the first run did not
// pin every failure on a file: no report, no failed file, or an error vitest reports beside the
// files (its `Unhandled Errors` banner, an `Unhandled Rejection` or `Uncaught Exception`, the
// `Errors  N error(s)` summary line, `Worker exited unexpectedly`), which a rerun of the failed
// files would not see again. Each file that passed on the rerun is flaky: a FLAKY block in the log
// names it with the tests that had failed, and $LAND_FLAKY_FILE gets one line per test (also when
// another file failed again). Vitest's file filters match by substring, so the rerun may run a
// few more files than failed; the verdict reads only the failed ones.
// Both give the tests their own TMPDIR on /dev/shm when it has room (vitestTmpdir), removed when
// vitest ends: finisherd's tests run servers whose SQLite journals fsync, and on a disk that
// serialises the host.
import { spawn } from "node:child_process";
import { appendFileSync, chmodSync, createWriteStream, existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { constants } from "node:os";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";
import { diskWarning, SHM, shmRoom } from "./land-tmpfs.mjs";

/** vitest 5's markers of an error it does not pin on a test file (seen on 5.0.5). */
export const UNPINNED = [
  /⎯+ Unhandled Errors? ⎯+/,
  /⎯+ Unhandled Rejection ⎯+/,
  /⎯+ Uncaught Exception ⎯+/,
  /^\s*Errors\s+\d+ errors?\s*$/m,
  /Worker exited unexpectedly/,
  /Vitest caught \d+ unhandled errors?/,
  /⎯+ Unhandled Source Errors? ⎯+/,
  // This wrapper's own line for a run killed by a signal (#1107): no file is to blame.
  /land-vitest: vitest was killed by SIG[A-Z0-9]+/,
];
const ANSI = /\u001b\[[0-9;]*m/g;

/** The first marker of an unpinned error in vitest's output, or null. */
export function unpinned(output) {
  const text = output.replace(ANSI, "");
  for (const re of UNPINNED) {
    const m = re.exec(text);
    if (m) return m[0].trim();
  }
  return null;
}

/** The failed files of a vitest JSON report and the titles of their failed tests. */
export function failedFiles(report, cwd = process.cwd()) {
  return (report.testResults ?? [])
    .filter((r) => r.status === "failed")
    .map((r) => ({
      file: relative(cwd, r.name) || r.name,
      tests: (r.assertionResults ?? []).filter((a) => a.status === "failed").map((a) => a.fullName ?? a.title),
    }));
}

/** `file > test` names of failed files (the file alone when no test is named). */
export const testNames = (files) => files.flatMap((f) => (f.tests.length ? f.tests.map((t) => `${f.file} > ${t}`) : [f.file]));

/** The rerun's verdict: files that passed now (flaky) and those that did not. A rerun that exited
 * non-zero, or whose report is missing or does not list a file, passes none of them. */
export function rerunVerdict(first, second, exit = 0) {
  if (second === null || exit !== 0) {
    const passedAnyway = second === null ? new Set() : new Set((second.testResults ?? []).filter((r) => r.status === "passed").map((r) => relative(process.cwd(), r.name) || r.name));
    // Files that passed still count as flaky for the record; the step fails on the exit status.
    return { flaky: first.filter((f) => passedAnyway.has(f.file)), failed: first.filter((f) => !passedAnyway.has(f.file)), exitFailed: exit !== 0 };
  }
  const again = new Set(failedFiles(second).map((f) => f.file));
  const ran = new Set((second.testResults ?? []).map((r) => relative(process.cwd(), r.name) || r.name));
  return { flaky: first.filter((f) => !again.has(f.file) && ran.has(f.file)), failed: first.filter((f) => again.has(f.file) || !ran.has(f.file)), exitFailed: false };
}

const readJson = (file) => {
  try {
    return JSON.parse(readFileSync(file, "utf8"));
  } catch {
    return null;
  }
};

/** The progress reporter (`start`/`end` lines per test file). */
const PROGRESS = fileURLToPath(new URL("./land-vitest-progress.mjs", import.meta.url));

/** The exit status of a run that ended with `code` or by `signal` (a shell's 128+n). */
export function statusOf(code, signal) {
  if (code !== null) return code;
  return signal ? 128 + (constants.signals[signal] ?? 0) : 1;
}

/** The test files a progress file shows started and not ended, in start order. */
export function running(progress) {
  const open = new Set();
  for (const line of progress.split("\n")) {
    const [kind, ...rest] = line.split(" ");
    const file = rest.join(" ");
    if (kind === "start") open.add(file);
    else if (kind === "end") open.delete(file);
  }
  return [...open];
}

/** Vitest's main pid from a progress file, or null. */
export function vitestPid(progress) {
  const m = /^pid (\d+)$/m.exec(progress ?? "");
  return m ? Number(m[1]) : null;
}

/** Whether `pid` is still a live process (`kill(pid, 0)`; EPERM: alive, someone else's now). */
function alive(pid) {
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    return e.code === "EPERM";
  }
}

/**
 * What a run killed by `signal` after `ms` says, naming the files `progress` shows running and
 * whether vitest's own main process outlived the command (LAND_VITEST_CMD: pnpm, which passes its
 * child's death on): gone, it died first (or with it); alive, the signal hit the command above it.
 */
export function diedLine(signal, ms, progress, isAlive = alive) {
  const files = running(progress ?? "");
  const pid = vitestPid(progress);
  const main = pid === null ? "" : isAlive(pid) ? `; vitest's main process ${pid} is still running: the signal hit the command above it` : `; vitest's main process ${pid} is gone`;
  // Vitest reports progress in batches, after a file is collected: "at the last report".
  const where = progress === null ? "no progress file" : files.length ? `test files running at the last progress report: ${files.join(" ")}` : "no test file running at the last progress report";
  return `vitest was killed by ${signal} after ${Math.round(ms / 1000)}s (${where}${main})`;
}

/** The room /dev/shm needs before this step puts its tests' temp dirs there (a run peaks well under it). */
export const VITEST_SHM_FLOOR_MIB = 2048;

/**
 * Where this step's tests keep their temp dirs: `{ dir, made, note }`. FIN_TEST_TMPDIR when set (as
 * for the Rust tests); the caller's TMPDIR when set (dir null: the env's stays); else, on Linux with
 * /dev/shm a writable, exec tmpfs with VITEST_SHM_FLOOR_MIB free, a new dir there that this run removes
 * (made). It is named as Rust's tempfile names its dirs (.tmpXXXXXX), so a run killed before its
 * cleanup leaves one the disk reaper sweeps. note: the line the log gets, a warning on the disk.
 */
export function vitestTmpdir({ env = process.env, mkdtemp = mkdtempSync, ...probe } = {}) {
  const keep = { dir: null, made: false, note: null };
  if (env.FIN_TEST_TMPDIR) return { ...keep, dir: env.FIN_TEST_TMPDIR, note: `land-vitest: the tests' temp dirs are in FIN_TEST_TMPDIR (${env.FIN_TEST_TMPDIR})` };
  if (env.TMPDIR) return keep;
  const room = shmRoom(probe);
  if (room === null) return keep;
  if (!room.writable || room.noexec || room.freeMiB < VITEST_SHM_FLOOR_MIB) return { ...keep, note: diskWarning("land-vitest", room, VITEST_SHM_FLOOR_MIB, "the vitest step") };
  try {
    const dir = mkdtemp(`${SHM}/.tmp`);
    return { dir, made: true, note: `land-vitest: the tests' temp dirs are in ${dir} (tmpfs, ${room.freeMiB} MiB free), removed when vitest ends` };
  } catch (e) {
    return { ...keep, note: `land-vitest: WARNING: cannot make a temp dir in ${SHM} (${e.code ?? e.message}): the tests' temp dirs go to the disk` };
  }
}

/**
 * Removes a temp dir the tests used, read-only subdirs too (a test's fixtures): their owner gets
 * rwx back first. Symlinks are not followed. Resolves to null, or why it could not.
 */
export function removeTree(dir) {
  try {
    rmSync(dir, { recursive: true, force: true });
    return null;
  } catch {}
  const open = (d) => {
    try {
      chmodSync(d, 0o700);
      for (const e of readdirSync(d, { withFileTypes: true })) if (e.isDirectory()) open(join(d, e.name));
    } catch {}
  };
  open(dir);
  try {
    rmSync(dir, { recursive: true, force: true });
    return null;
  } catch (e) {
    return e.message;
  }
}

/** Runs vitest with the JSON report, echoing and keeping its output; resolves its exit status. */
function vitest(report, args) {
  return new Promise((resolve) => {
    for (const f of [report, `${report}.log`, `${report}.exit`, `${report}.progress`, `${report}.died`]) rmSync(f, { force: true });
    const [cmd, ...pre] = (process.env.LAND_VITEST_CMD ?? "pnpm exec vitest").split(" ");
    const log = createWriteStream(`${report}.log`);
    const started = Date.now();
    const tmp = vitestTmpdir();
    const say = (line) => (console.log(line), log.write(`${line}\n`));
    if (tmp.note) say(tmp.note);
    let finished = false;
    const done = (status) => {
      if (finished) return;
      finished = true;
      const why = tmp.made ? removeTree(tmp.dir) : null;
      if (why) console.log(`land-vitest: WARNING: the tests' temp dir ${tmp.dir} stays: ${why}`);
      resolve(status);
    };
    const env = { ...process.env, LAND_VITEST_PROGRESS: `${report}.progress`, ...(tmp.dir ? { TMPDIR: tmp.dir } : {}) };
    let child;
    try {
      child = spawn(cmd, [...pre, "run", "--reporter=default", `--reporter=${PROGRESS}`, "--reporter=json", `--outputFile.json=${report}`, ...args], { stdio: ["ignore", "pipe", "pipe"], env });
    } catch (e) {
      say(`land-vitest: cannot start ${cmd}: ${e.message}`);
      log.end(() => (writeFileSync(`${report}.exit`, "127\n"), done(127)));
      return;
    }
    child.stdout.on("data", (d) => (process.stdout.write(d), log.write(d)));
    child.stderr.on("data", (d) => (process.stderr.write(d), log.write(d)));
    child.on("error", (e) => (log.write(`${e.message}\n`), done(127)));
    // Read at `exit`, not `close`: a vitest that outlived the command still holds its pipes, and
    // `close` waits for them.
    let died = null;
    child.on("exit", (code, signal) => {
      if (code === null && signal) died = diedLine(signal, Date.now() - started, existsSync(`${report}.progress`) ? readFileSync(`${report}.progress`, "utf8") : null);
    });
    child.on("close", (code, signal) => {
      const status = statusOf(code, signal);
      if (died !== null) {
        const line = `land-vitest: ${died}`;
        console.log(line);
        log.write(`${line}\n`);
        writeFileSync(`${report}.died`, `${line}\n`);
      }
      log.end(() => {
        writeFileSync(`${report}.exit`, `${status}\n`);
        const r = readJson(report);
        if (r && process.env.LAND_FAILED_FILE) writeFileSync(process.env.LAND_FAILED_FILE, testNames(failedFiles(r)).map((n) => `${n}\n`).join(""));
        done(status);
      });
    });
  });
}

async function rerun(report) {
  const first = readJson(report);
  if (first === null) {
    const died = existsSync(`${report}.died`) ? `; ${readFileSync(`${report}.died`, "utf8").trim().replace(/^land-vitest: /, "")}` : "";
    console.log(`land-vitest: no report at ${report} (vitest ended before writing it${died}): nothing to rerun`);
    return 1;
  }
  const log = existsSync(`${report}.log`) ? readFileSync(`${report}.log`, "utf8") : null;
  if (log === null) {
    console.log(`land-vitest: no output of the first run at ${report}.log: no rerun`);
    return 1;
  }
  const marker = unpinned(log);
  if (marker) {
    console.log(`land-vitest: the first run reported an error outside any test file ("${marker}"): a rerun of the failed files would not see it, so no rerun`);
    return 1;
  }
  const failed = failedFiles(first);
  if (failed.length === 0) {
    console.log("land-vitest: the run failed but no test file did (a setup or unhandled error): nothing to rerun");
    return 1;
  }
  const again = `${report}.rerun.json`;
  console.log(`land-vitest: rerunning ${failed.length} failed file(s), alone: ${failed.map((f) => f.file).join(" ")}`);
  const exit = await vitest(again, ["--passWithNoTests", ...failed.map((f) => f.file)]);
  const v = rerunVerdict(failed, readJson(again), exit);
  const names = testNames(v.flaky);
  for (const f of v.flaky) {
    console.log(`\nFLAKY: ${f.file}\n  failed beside the other tests, passed when rerun alone${f.tests.map((t) => `\n  - ${t}`).join("")}`);
  }
  for (const f of v.failed) console.log(`land-vitest: FAILED again ${f.file}${f.tests.length ? ` (${f.tests.join("; ")})` : ""}`);
  if (v.exitFailed) console.log(`land-vitest: the rerun exited ${exit}${unpinned(readFileSync(`${again}.log`, "utf8")) ? " with an error outside any test file" : ""}: it does not pass`);
  if (process.env.LAND_FLAKY_FILE) appendFileSync(process.env.LAND_FLAKY_FILE, names.map((n) => `${n}\n`).join(""));
  // The tests that failed for good (land-check.sh's closing block): the vitest rerun's own run wrote
  // its failures over the first run's; keep just the ones the step fails on.
  if (process.env.LAND_FAILED_FILE) writeFileSync(process.env.LAND_FAILED_FILE, testNames(v.failed).map((n) => `${n}\n`).join(""));
  const ok = v.failed.length === 0 && !v.exitFailed;
  console.log(`land-vitest: rerun: ${v.flaky.length} file(s) passed (flaky), ${v.failed.length} failed again${v.exitFailed ? `, exit ${exit}` : ""}`);
  return ok ? 0 : 1;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [cmd, file, ...rest] = process.argv.slice(2);
  const usage = () => {
    console.error("usage: land-vitest.mjs run <report.json> <vitest args>… | rerun <report.json>");
    return 2;
  };
  const go = cmd === "run" && file ? vitest(file, rest) : cmd === "rerun" && file ? rerun(file) : Promise.resolve(usage());
  go.then((c) => (process.exitCode = c));
}
