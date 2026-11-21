// The "eval" scenario (7H Task 13): `pnpm eval` end to end on the `fake` variants, in a temp checkout
// whose `archive/` is the run folder's home (never this checkout's). Nothing leaves loopback and no
// session runs on a subscription: the sessions are the server's scripted `fake` harness.
//   1. every admitted task runs on the oracle script (the baseline: five passes) and `report` writes
//      `summary.md`; the ledger counts each session once;
//   2. a second variant, the same oracle with one task's last `fin` line dropped, fails that task
//      alone, and `report --against` the baseline marks it `broke` and nothing else;
//   3. that task rerun with its full oracle passes again: `report --against` the failing run says `fixed`;
//   4. the guard refuses an `openrouter` variant (`EVAL_PAID_PROVIDER`), starts no run and counts no
//      session; the preflight names the API-key variables it removed, never their values;
//   5. a runner killed with SIGKILL while its first session runs (a run folder too deep for a socket,
//      so the server data is kept outside `archive/`): its server survives, `resume` starts no key
//      twice, the ledger counts each key once, every key is scored once and no server is left;
//   6. a second killed deep run is removed with `pnpm eval clean`: its server is stopped and its data
//      and the link to it are gone;
//   7. the leak grep over each run folder (its `server/` content store aside, but its `server.log`
//      read) and the runner's output: no secret of the environment and no marker of a brief appears
//      in `runs.jsonl`, `summary.md`, `attempts.jsonl`, `run.json`, the records or the logs.
import { cpSync, existsSync, lstatSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { ROOT, assertEqual, live, log, removeTmp, scenarioTmp } from "./lib.mjs";

const step = (n, text) => log(`step ${n}: ${text}`);
const CLI = join(ROOT, "packages", "eval", "src", "cli.ts");
const TASKS = ["crossfade-all", "mute-range", "reframe-9x16", "title-card", "undo-wrong-edit"];
const BROKEN = "crossfade-all";
/** Planted secrets: an API key (the runner scrubs it) and a variable it does not, both with a marker of a brief. */
const SECRETS = { ANTHROPIC_API_KEY: "sk-ant-e2e-eval-0d6c1f9a7b", E2E_EVAL_PLANTED: "planted-e2e-eval-3b8e5a21" };
const BRIEF_MARK = "briefmark-e2e-eval-71c4d0";

const read = (file) => readFileSync(file, "utf8");
const jsonl = (file) => (existsSync(file) ? read(file).split("\n").filter(Boolean).map((l) => JSON.parse(l)) : []);
const alive = (pid) => {
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    return e.code === "EPERM";
  }
};

/** Every file under `dir`, skipping the folders named in `skip`. */
function filesUnder(dir, skip = []) {
  return readdirSync(dir, { withFileTypes: true }).flatMap((e) => {
    const p = join(dir, e.name);
    if (e.isDirectory()) return skip.includes(e.name) ? [] : filesUnder(p, skip);
    return e.isFile() ? [p] : [];
  });
}

/** A checkout of its own under `base`: the tasks and the manifest (`evals/`), and an `archive/` the runs go to. */
function makeRoot(base, name) {
  const root = join(base, name);
  mkdirSync(join(root, "archive"), { recursive: true });
  cpSync(join(ROOT, "evals"), join(root, "evals"), { recursive: true });
  return root;
}

export async function run() {
  const started = Date.now();
  const tmp = scenarioTmp("fin-e2e-eval-");
  live.tmp = tmp;
  const cache = join(tmp, "xdg");
  mkdirSync(cache);
  const baseEnv = { ...process.env, ...SECRETS, XDG_CACHE_HOME: cache };
  delete baseEnv.FIN_EVAL_TEST_CRASH;
  const servers = new Set(); // pids of eval servers the scenario saw
  const outputs = []; // every run's console output: the leak grep reads it
  /** `pnpm eval <args>` in `root`; its output is kept for the grep. */
  const evalCmd = (root, args, env = {}) => {
    const r = spawnSync(process.execPath, [CLI, ...args, "--root", root], { cwd: ROOT, env: { ...baseEnv, ...env }, encoding: "utf8", timeout: 170_000 });
    outputs.push({ name: `eval ${args[0]}`, text: `${r.stdout}${r.stderr}` });
    return { status: r.status, signal: r.signal, out: `${r.stdout}${r.stderr}` };
  };
  /** `pnpm eval report`, in this process: the command has no `--root` (it reads the checkout's `archive/`), so `main` takes the temp checkout as its context. */
  const reportCmd = async (root, args) => {
    const { main } = await import(pathToFileURL(CLI).href);
    const lines = [];
    const status = await main(["report", ...args], { log: (l) => lines.push(l), error: (l) => lines.push(l) }, { root });
    outputs.push({ name: "eval report", text: lines.join("\n") });
    return { status, out: lines.join("\n") };
  };
  /** The run folder `runId` has under `root`. */
  const runDirOf = (root, runId) => {
    const evals = join(root, "archive", "evals");
    const day = readdirSync(evals).find((d) => existsSync(join(evals, d, runId)));
    if (day === undefined) throw new Error(`no run folder ${runId} under ${evals}`);
    return join(evals, day, runId);
  };
  const serverPid = (runDir) => {
    try {
      return JSON.parse(read(join(runDir, "server", "server.json"))).pid;
    } catch {
      return undefined;
    }
  };
  const ledgerOf = (root, runId) => (existsSync(join(root, "archive", "evals", "ledger.json")) ? JSON.parse(read(join(root, "archive", "evals", "ledger.json"))).sessions : []).filter((s) => s.runId === runId);
  const passes = (runDir) => jsonl(join(runDir, "runs.jsonl")).map((r) => `${r.task}:${r.score.status === "ok" ? (r.score.success ? "pass" : "fail") : r.score.status}`).sort();
  const allPass = TASKS.map((t) => `${t}:pass`);
  const runs = []; // [runDir, root] of every run, for the grep
  const logs = []; // server logs read before a run's server data goes
  const keepLog = (runDir, name) => {
    const file = join(runDir, "server", "server.log");
    if (existsSync(file)) logs.push({ name, text: readFileSync(file, "latin1") });
  };
  /** The `fin-eval-*` folders a deep run keeps its server data in (under the scenario's cache folder). */
  const shortFolders = () => (existsSync(join(cache, "fin-eval")) ? readdirSync(join(cache, "fin-eval")).filter((n) => n.startsWith("fin-eval-")) : []);
  const lstatOf = (p) => {
    try {
      return lstatSync(p);
    } catch {
      return undefined;
    }
  };

  try {
    // Tasks: the checkout's five, each brief marked; a second copy whose BROKEN oracle misses its last line.
    const root = makeRoot(tmp, "r");
    const tasksA = join(tmp, "tasks-ok");
    const tasksB = join(tmp, "tasks-broken");
    for (const dir of [tasksA, tasksB]) cpSync(join(root, "evals", "tasks"), dir, { recursive: true });
    for (const dir of [tasksA, tasksB]) {
      for (const id of readdirSync(dir)) {
        const file = join(dir, id, "task.json");
        const task = JSON.parse(read(file));
        task.brief = `${task.brief} (${BRIEF_MARK})`;
        if (dir === tasksB && id === BROKEN) task.oracle = task.oracle.slice(0, -1);
        writeFileSync(file, `${JSON.stringify(task, null, 2)}\n`);
      }
    }
    assertEqual(readdirSync(tasksA).sort(), TASKS, "the admitted tasks");

    step(1, "the oracle on every admitted task");
    const plan = evalCmd(root, ["plan", "--cli", "fake", "--tasks", tasksA]);
    assertEqual(plan.status, 0, `plan: ${plan.out}`);
    if (!plan.out.includes("ANTHROPIC_API_KEY")) throw new Error(`the preflight does not name the API-key variable it removed:\n${plan.out}`);
    const base = evalCmd(root, ["run", "--cli", "fake", "--tasks", tasksA, "--run-id", "base", "--yes"]);
    assertEqual(base.status, 0, `run base: ${base.out}`);
    const baseDir = runDirOf(root, "base");
    runs.push([baseDir, root]);
    assertEqual(passes(baseDir), allPass, "the baseline results");
    assertEqual(jsonl(join(baseDir, "attempts.jsonl")).filter((l) => l.type === "scored").length, 5, "scored lines");
    assertEqual(ledgerOf(root, "base").map((s) => s.key).sort(), TASKS.map((t) => `fake:${t}:1`), "the ledger counts each session once");
    assertEqual((await reportCmd(root, ["base"])).status, 0, "report base");
    const baseSummary = read(join(baseDir, "summary.md"));
    for (const t of TASKS) if (!baseSummary.includes(t)) throw new Error(`summary.md has no row for ${t}`);

    step(2, "a variant that fails one task: report --against marks it broke");
    const broke = evalCmd(root, ["run", "--cli", "fake", "--tasks", tasksB, "--run-id", "broke", "--yes"]);
    assertEqual(broke.status, 0, `run broke: ${broke.out}`);
    const brokeDir = runDirOf(root, "broke");
    runs.push([brokeDir, root]);
    assertEqual(passes(brokeDir), TASKS.map((t) => `${t}:${t === BROKEN ? "fail" : "pass"}`), "the failing variant's results");
    assertEqual((await reportCmd(root, ["broke", "--against", "base"])).status, 0, "report broke --against base");
    const marks = (file) => read(file).split("\n").filter((l) => l.startsWith("|") && / → (broke|fixed) /.test(l));
    const brokeMarks = marks(join(brokeDir, "summary.md"));
    if (brokeMarks.length !== 1 || !brokeMarks[0].includes(BROKEN) || !/\bbroke\b/.test(brokeMarks[0])) throw new Error(`expected one \`broke\` row, for ${BROKEN}:\n${brokeMarks.join("\n")}`);

    step(3, "the fix: report --against the failing run says fixed");
    const fixed = evalCmd(root, ["run", "--cli", "fake", "--tasks", tasksA, "--only", BROKEN, "--run-id", "fixed", "--yes"]);
    assertEqual(fixed.status, 0, `run fixed: ${fixed.out}`);
    const fixedDir = runDirOf(root, "fixed");
    runs.push([fixedDir, root]);
    assertEqual(passes(fixedDir), [`${BROKEN}:pass`], "the fixed run's results");
    assertEqual((await reportCmd(root, ["fixed", "--against", "broke"])).status, 0, "report fixed --against broke");
    const fixedMarks = marks(join(fixedDir, "summary.md"));
    if (fixedMarks.length !== 1 || !fixedMarks[0].includes(BROKEN) || !/\bfixed\b/.test(fixedMarks[0])) throw new Error(`expected one \`fixed\` row, for ${BROKEN}:\n${fixedMarks.join("\n")}`);

    step(4, "the guard refuses an openrouter variant");
    const before = existsSync(join(root, "archive", "evals", "ledger.json")) ? read(join(root, "archive", "evals", "ledger.json")) : "";
    const paid = evalCmd(root, ["run", "--cli", "openrouter:some/model", "--tasks", tasksA, "--run-id", "paid", "--yes"]);
    if (paid.status === 0 || !paid.out.includes("EVAL_PAID_PROVIDER")) throw new Error(`an openrouter variant was not refused with EVAL_PAID_PROVIDER (exit ${paid.status}):\n${paid.out}`);
    assertEqual(
      (() => {
        try {
          return runDirOf(root, "paid");
        } catch {
          return undefined;
        }
      })(),
      undefined,
      "a run folder for the refused run",
    );
    assertEqual(existsSync(join(root, "archive", "evals", "ledger.json")) ? read(join(root, "archive", "evals", "ledger.json")) : "", before, "the ledger after the refusal");
    for (const value of Object.values(SECRETS)) if (plan.out.includes(value)) throw new Error("the preflight printed an API-key value");

    step(5, "a runner killed mid-run, then resumed (a deep run folder: the server data is kept outside archive/)");
    const deep = makeRoot(tmp, "d".repeat(72));
    const crash = { FIN_TEST_HOOKS: "1", FIN_EVAL_TEST_CRASH: "running" };
    const killed = evalCmd(deep, ["run", "--cli", "fake", "--tasks", tasksA, "--run-id", "kill", "--yes"], crash);
    assertEqual(killed.signal, "SIGKILL", `the runner was not killed: ${killed.out}`);
    const killDir = runDirOf(deep, "kill");
    runs.push([killDir, deep]);
    const firstPid = serverPid(killDir);
    if (firstPid === undefined || !alive(firstPid)) throw new Error("the eval server did not outlive the killed runner");
    servers.add(firstPid);
    assertEqual(jsonl(join(killDir, "runs.jsonl")), [], "results before the resume");
    assertEqual(jsonl(join(killDir, "attempts.jsonl")).filter((l) => l.type === "started").map((l) => l.key), [`fake:${TASKS[0]}:1`], "the session started before the kill");
    assertEqual(ledgerOf(deep, "kill").map((s) => s.key), [`fake:${TASKS[0]}:1`], "the ledger after the kill");
    // The scrub is real: the runner removed the API key, kept the other planted variable (Linux: the server's own environment).
    const environ = `/proc/${firstPid}/environ`;
    if (existsSync(environ)) {
      const env = readFileSync(environ, "latin1").split("\0");
      if (env.some((e) => e.startsWith("ANTHROPIC_API_KEY="))) throw new Error("the eval server sees ANTHROPIC_API_KEY");
      if (!env.includes(`E2E_EVAL_PLANTED=${SECRETS.E2E_EVAL_PLANTED}`)) throw new Error("the planted variable did not reach the eval server (the grep would prove nothing)");
    }
    keepLog(killDir, "server.log before the resume");
    const resumed = evalCmd(deep, ["resume", "kill"]);
    assertEqual(resumed.status, 0, `resume: ${resumed.out}`);
    assertEqual(passes(killDir), allPass, "the resumed run's results");
    const attempts = jsonl(join(killDir, "attempts.jsonl"));
    assertEqual(attempts.filter((l) => l.type === "started").map((l) => l.key).sort(), TASKS.map((t) => `fake:${t}:1`), "each key started once");
    assertEqual(attempts.filter((l) => l.type === "scored").map((l) => l.key).sort(), TASKS.map((t) => `fake:${t}:1`), "each key scored once");
    assertEqual(ledgerOf(deep, "kill").map((s) => s.key).sort(), TASKS.map((t) => `fake:${t}:1`), "the ledger counts each key once after the resume");
    if (alive(firstPid)) throw new Error("the killed run's server is still running after the resume");
    assertEqual(lstatOf(join(killDir, "server")), undefined, "the deep run's server data link after its last key");
    assertEqual(shortFolders(), [], "server data kept outside archive/ after the resume");

    step(6, "pnpm eval clean removes a deep run's server data and stops its server");
    const gone = evalCmd(deep, ["run", "--cli", "fake", "--tasks", tasksA, "--only", "title-card", "--run-id", "gone", "--yes"], crash);
    assertEqual(gone.signal, "SIGKILL", `the second runner was not killed: ${gone.out}`);
    const goneDir = runDirOf(deep, "gone");
    runs.push([goneDir, deep]);
    const gonePid = serverPid(goneDir);
    if (gonePid === undefined || !alive(gonePid)) throw new Error("the second eval server did not outlive its runner");
    servers.add(gonePid);
    assertEqual(shortFolders().length, 1, "the deep run's server data outside archive/");
    keepLog(goneDir, "server.log before clean");
    const cleaned = evalCmd(deep, ["clean", "gone"]);
    assertEqual(cleaned.status, 0, `clean: ${cleaned.out}`);
    if (alive(gonePid)) throw new Error("clean left the server running");
    assertEqual(shortFolders(), [], "server data after clean");
    assertEqual(lstatOf(join(goneDir, "server")), undefined, "the run folder's link after clean");

    step(7, "the leak grep over the run folders and the logs");
    // The grep is not vacuous: the brief did reach the session, so it is in the content store the grep leaves aside.
    const store = filesUnder(join(baseDir, "server")).filter((f) => /control\.db/.test(f));
    if (!store.some((f) => readFileSync(f, "latin1").includes(BRIEF_MARK))) throw new Error("the brief is not in the eval server's content store");
    const needles = [...Object.values(SECRETS), BRIEF_MARK];
    let files = 0;
    const sources = [...outputs, ...logs];
    for (const [dir, checkout] of runs) {
      for (const f of filesUnder(dir, ["server"])) sources.push({ name: f.slice(dir.length), text: readFileSync(f, "latin1"), file: true });
      const slog = join(dir, "server", "server.log");
      if (existsSync(slog)) sources.push({ name: "server.log", text: readFileSync(slog, "latin1") });
      const ledger = join(checkout, "archive", "evals", "ledger.json");
      if (existsSync(ledger)) sources.push({ name: "ledger.json", text: read(ledger) });
    }
    for (const s of sources) {
      files += s.file ? 1 : 0;
      for (const n of needles) if (s.text.includes(n)) throw new Error(`the planted ${n === BRIEF_MARK ? "brief marker" : "secret"} is in ${s.name}`);
    }
    for (const name of ["runs.jsonl", "summary.md", "attempts.jsonl", "run.json"]) {
      if (!sources.some((s) => s.name.endsWith(`/${name}`) || s.name === name)) throw new Error(`the leak grep did not read ${name}`);
    }
    log(`leak grep: ${needles.length} needles over ${sources.length} sources (${files} run files), no hit`);

    step(8, "no eval server is left running");
    for (const dir of [baseDir, brokeDir, fixedDir, killDir, goneDir]) {
      const pid = serverPid(dir);
      if (pid !== undefined) servers.add(pid);
    }
    for (const pid of servers) if (alive(pid)) throw new Error(`eval server ${pid} is still running`);
  } finally {
    // A failed run may leave a server of the scenario's: stop it by its pid.
    for (const pid of servers) if (alive(pid)) process.kill(pid, "SIGKILL");
    removeTmp(tmp);
  }
  log(`eval scenario done in ${((Date.now() - started) / 1000).toFixed(1)} s`);
}
