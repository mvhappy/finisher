// The eval server's data outside `archive/` (plan 7H Decision 13; batch B review): a run folder
// too deep for a socket keeps its server data at a short real path, which holds the sessions'
// content, so it is removed once every key is scored and by `pnpm eval clean`; a run folder
// stores no host path; a resume whose link dangles says the data is gone. The short folder is
// made under a test cache folder (`XDG_CACHE_HOME`), never the user's.
import { spawnSync } from "node:child_process";
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { basename, delimiter, dirname, isAbsolute, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { afterAll, describe, expect, it } from "vitest";
import { runCheck } from "./check.ts";
import { main } from "./cli.ts";
import { FORMAT, killedItself, makeRoot } from "./drive.fixtures.ts";
import { readResults } from "./results.ts";
import { evalClean } from "./run.ts";
import { finOnPath } from "./fin-path.ts";
import { berlinDate, liveServerPid, portablePath, resolvePortable, runDirOf, serverEnv, shortServerData, socketFits } from "./server.ts";

const CLI = fileURLToPath(new URL("./cli.ts", import.meta.url));
const roots: string[] = [];
const servers: number[] = [];
afterAll(async () => {
  for (const pid of servers) {
    try {
      process.kill(pid, "SIGKILL");
    } catch {
      // gone
    }
  }
  // Windows keeps a killed process's files open until it has exited (#488): wait, then retry.
  const until = Date.now() + 10_000;
  while (servers.some(alive) && Date.now() < until) await new Promise((r) => setTimeout(r, 50));
  for (const r of roots) rmSync(r, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
});

const json = (p: string): Record<string, unknown> => JSON.parse(readFileSync(p, "utf8")) as Record<string, unknown>;
const out = () => {
  const lines: string[] = [];
  const errs: string[] = [];
  return { lines, errs, o: { log: (s: string) => lines.push(s), error: (s: string) => errs.push(s) } };
};
const alive = (pid: number): boolean => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};
const isLink = (p: string): boolean => {
  try {
    return lstatSync(p).isSymbolicLink();
  } catch {
    return false;
  }
};

/** A checkout deep enough that `<run>/server/run/fin.sock` cannot be a socket path, and a short cache folder of its own. */
function deepRoot(n: number) {
  const { root, cache, tasksDir } = makeRoot([FORMAT]);
  roots.push(root);
  const deep = join(root, "d".repeat(40));
  mkdirSync(deep);
  for (const d of ["evals", "archive"]) renameSync(join(root, d), join(deep, d));
  const runId = `${"r".repeat(62)}${String(n).padStart(2, "0")}`;
  const env = { FIN_MEDIA_FIXTURES: cache, XDG_CACHE_HOME: join(root, "c") };
  return { root: deep, tasksDir, runId, runDir: runDirOf(deep, berlinDate(), runId), env };
}

async function withEnv<T>(vars: Record<string, string>, fn: () => T | Promise<T>): Promise<T> {
  const prev = Object.fromEntries(Object.keys(vars).map((k) => [k, process.env[k]]));
  Object.assign(process.env, vars);
  try {
    return await fn();
  } finally {
    for (const [k, v] of Object.entries(prev)) {
      if (v === undefined) delete process.env[k];
      else process.env[k] = v;
    }
  }
}

/** A checkout whose run folder's socket fits, as every run folder's does on Windows (`socketFits`): the server data stays in `<run>/server`, a real folder. */
function shallowRoot(n: number) {
  const { root, cache, tasksDir } = makeRoot([FORMAT]);
  roots.push(root);
  const runId = `shallow${n}`;
  return { root, tasksDir, runId, runDir: runDirOf(root, berlinDate(), runId), env: { FIN_MEDIA_FIXTURES: cache, XDG_CACHE_HOME: join(root, "c") } };
}

/** A runner of `d` killed after its session ended: the server data and its server stay. */
function crashedRun(d: ReturnType<typeof deepRoot> | ReturnType<typeof shallowRoot>): string {
  const env = { ...process.env, ...d.env, FIN_TEST_HOOKS: "1", FIN_EVAL_TEST_CRASH: "afterEnd" };
  const r = spawnSync(process.execPath, [CLI, "run", "--cli", "fake", "--root", d.root, "--tasks", d.tasksDir, "--run-id", d.runId, "--yes"], { encoding: "utf8", env, timeout: 150_000 });
  expect(killedItself(r), `${r.stdout}${r.stderr}`).toBe(true);
  const pid = liveServerPid(join(d.runDir, "server"));
  if (pid !== undefined) servers.push(pid);
  // `run.json` names the server data only when it is not `<run>/server` itself.
  const named = json(join(d.runDir, "run.json")).serverData as string | undefined;
  return named === undefined ? join(d.runDir, "server") : resolvePortable(named, d.root);
}

describe("fin on the sessions' PATH (#831)", () => {
  it("fin_dir_first: the configured fin's directory leads the server's PATH, once", () => {
    const fin = join(sep, "t", "release", "fin");
    const dir = dirname(fin);
    expect(finOnPath(fin, ["/usr/bin", "/bin"].join(delimiter))).toBe([dir, "/usr/bin", "/bin"].join(delimiter));
    expect(finOnPath(fin, ["/usr/bin", dir].join(delimiter))).toBe([dir, "/usr/bin"].join(delimiter));
    expect(finOnPath(fin, undefined)).toBe(dir);
  });

  it.skipIf(process.platform === "win32")("fin_dir_real: a target directory reached through a link is named by its real path (the sandbox grants that one)", () => {
    const root = realpathSync(mkdtempSync(join(tmpdir(), "fin-path-")));
    try {
      mkdirSync(join(root, "real", "release"), { recursive: true });
      writeFileSync(join(root, "real", "release", "fin"), "");
      symlinkSync(join(root, "real"), join(root, "link"));
      expect(finOnPath(join(root, "link", "release", "fin"), "/bin")).toBe([join(root, "real", "release"), "/bin"].join(delimiter));
    } finally {
      rmSync(root, { recursive: true, force: true });
    }
  });

  it("server_env_path_key: the PATH key is found whatever its case (Windows' Path), updated, and never doubled", () => {
    const fin = join(sep, "t", "release", "fin");
    const dir = dirname(fin);
    const win = serverEnv(fin, {}, { Path: ["/w", "/x"].join(delimiter), HOME: "/h" });
    expect(Object.keys(win).filter((k) => k.toUpperCase() === "PATH")).toEqual(["Path"]);
    expect(win.Path).toBe([dir, "/w", "/x"].join(delimiter));
    // Two spellings (an `env` that set `PATH` over the runner's `Path`): one key is left.
    const both = serverEnv(fin, { PATH: "/p" }, { Path: "/w" });
    expect(Object.keys(both).filter((k) => k.toUpperCase() === "PATH")).toHaveLength(1);
    expect(Object.values(both)).toContain([dir, "/w"].join(delimiter));
    expect(serverEnv(fin, {}, { PATH: "/usr/bin" }).PATH).toBe([dir, "/usr/bin"].join(delimiter));
  });
});

describe("paths in the run folder", () => {
  it("portable_paths: relative to the checkout, ~/… under the home folder, else as is", () => {
    // Absolute on this OS (`C:\\co` on Windows), outside the home folder.
    const co = resolve("/co");
    const tmp = resolve("/tmp/fin-eval-abc123");
    expect(portablePath(join(co, "tasks"), co)).toBe("tasks");
    expect(portablePath(co, co)).toBe(".");
    expect(portablePath(join(homedir(), ".cache", "fin-eval", "fin-eval-abc123"), co)).toBe("~/.cache/fin-eval/fin-eval-abc123");
    expect(portablePath(tmp, co)).toBe(tmp);
    for (const p of [join(co, "tasks"), co, join(homedir(), "x", "y"), resolve("/tmp/z")]) expect(resolvePortable(portablePath(p, co), co)).toBe(p);
    // An older run folder's absolute path is read as is.
    expect(resolvePortable("/abs/old", "/co")).toBe("/abs/old");
  });

  it("dangling_link_is_gone: a server link whose target is gone is refused by name, not EEXIST", (ctx) => {
    const { root } = makeRoot([]);
    roots.push(root);
    const link = join(root, "archive", "server");
    try {
      symlinkSync(join(root, "missing-target"), link, "dir");
    } catch (e) {
      // A symlink on Windows needs SeCreateSymbolicLinkPrivilege (elevation or Developer Mode), and a
      // dangling junction is no stand-in for one: a non-elevated run skips this case.
      if (process.platform === "win32" && (e as NodeJS.ErrnoException).code === "EPERM") ctx.skip("no symlink privilege on this host (EPERM)");
      throw e;
    }
    expect(() => shortServerData(link)).toThrow(expect.objectContaining({ code: "EVAL_SERVER", message: expect.stringContaining("is gone: start a new run") }));
  });
});

/**
 * The link to a short folder exists only where a socket path is limited: on Windows every one fits
 * (`socketFits`), so no run there links its server data (`clean_stops_server_in_archive` takes its path).
 */
const linked = it.skipIf(process.platform === "win32");

describe("server data outside archive/", () => {
  linked("deep_run_data_removed_once_scored: a scored run leaves no server data or link, and no host path", async () => {
    const d = deepRoot(1);
    expect(Buffer.byteLength(d.runDir)).toBeGreaterThan(108);
    const { lines, errs, o } = out();
    expect(await withEnv(d.env, () => main(["run", "--cli", "fake", "--root", d.root, "--tasks", d.tasksDir, "--run-id", d.runId, "--yes"], o)), errs.join("\n")).toBe(0);
    expect(readResults(join(d.runDir, "runs.jsonl")).map((r) => [r.score.status, r.score.success])).toEqual([["ok", true]]);
    const plan = json(join(d.runDir, "run.json"));
    const serverData = resolvePortable(plan.serverData as string, d.root);
    expect(serverData.startsWith(join(d.env.XDG_CACHE_HOME, "fin-eval", "fin-eval-"))).toBe(true);
    expect(lines.join("\n")).toContain(`server data: ${join(d.env.XDG_CACHE_HOME, "fin-eval", "fin-eval-XXXXXX")}`); // the preflight
    expect(lines.join("\n")).toContain(`removed the run's server data ${serverData} (every key is scored)`);
    expect(existsSync(serverData)).toBe(false);
    expect(isLink(join(d.runDir, "server"))).toBe(false);
    expect(JSON.stringify(plan)).not.toContain(homedir());
    // Each key's project.json names its project folder relative to the run folder (no host path).
    const projects = readdirSync(d.runDir, { recursive: true, encoding: "utf8" }).filter((f) => basename(f) === "project.json"); // not the project folder's own finisher.project.json
    expect(projects.length).toBeGreaterThan(0);
    for (const f of projects) {
      const dir = json(join(d.runDir, f)).dir as string;
      expect(isAbsolute(dir), `${f}: ${dir}`).toBe(false);
      expect(existsSync(resolvePortable(dir, d.runDir)), dir).toBe(true);
    }
  }, 180_000);

  it("check_deep_run_data_removed: pnpm eval check leaves no server data outside archive/", async () => {
    const d = deepRoot(3);
    mkdirSync(join(d.root, "evals", "tasks", FORMAT.id), { recursive: true });
    writeFileSync(join(d.root, "evals", "tasks", FORMAT.id, "task.json"), JSON.stringify(FORMAT, null, 2));
    const { lines, errs, o } = out();
    expect(await withEnv(d.env, () => runCheck(["--root", d.root], o)), lines.join("\n") + errs.join("\n")).toBe(0);
    const dated = join(d.root, "archive", "evals", berlinDate());
    const runs = readdirSync(dated).filter((n) => n.startsWith("check-"));
    expect(runs.length).toBe(1);
    expect(Buffer.byteLength(join(dated, runs[0]!, "server", "run", "fin.sock"))).toBeGreaterThan(108);
    expect(isLink(join(dated, runs[0]!, "server"))).toBe(false);
    const cache = join(d.env.XDG_CACHE_HOME, "fin-eval");
    expect(existsSync(cache) ? readdirSync(cache).filter((n) => n.startsWith("fin-eval-")) : []).toEqual([]);
  }, 240_000);

  linked("clean_removes_data_and_link: pnpm eval clean stops the server left running, removes its data and the link", async () => {
    const d = deepRoot(2);
    const serverData = crashedRun(d);
    const pid = liveServerPid(join(d.runDir, "server"));
    expect(pid, "the killed runner's server still runs").toBeDefined();
    expect(isLink(join(d.runDir, "server"))).toBe(true);
    expect(existsSync(join(serverData, "control.db")) || existsSync(join(serverData, "run"))).toBe(true);
    // No host path in the run folder's own files.
    for (const f of [join(d.runDir, "run.json"), join(d.runDir, "server", "server.json")]) expect(readFileSync(f, "utf8"), f).not.toContain(homedir());
    const { lines, errs, o } = out();
    // Through the CLI (`pnpm eval clean`).
    expect(await withEnv(d.env, () => main(["clean", d.runId, "--root", d.root], o)), errs.join("\n")).toBe(0);
    expect(lines.join("\n")).toContain(`removed run ${d.runId}'s server data ${serverData}`);
    expect(existsSync(serverData)).toBe(false);
    expect(isLink(join(d.runDir, "server"))).toBe(false);
    expect(alive(pid!)).toBe(false);
    // Again: nothing left to remove. A resume then says the data is gone.
    const again = out();
    expect(await withEnv(d.env, () => evalClean([d.runId, "--root", d.root], again.o, d.root))).toBe(0);
    expect(again.lines.join("\n")).toContain("keeps no server data outside archive/");
    const r = out();
    expect(await withEnv(d.env, () => main(["resume", d.runId, "--root", d.root], r.o))).toBe(1);
    expect(r.errs.join("\n")).toContain("is gone: start a new run");
  }, 240_000);

  it("clean_stops_server_in_archive (#475): a killed run whose server data is under archive/ (Windows' case) has its server stopped, its data kept", async () => {
    // Windows: every socket path fits (`socketFits`), so a deep run folder keeps its data there too.
    const deep = join(deepRoot(5).runDir, "server");
    expect(socketFits(deep, "win32")).toBe(true);
    expect(socketFits(deep, "linux")).toBe(false);
    const d = shallowRoot(1);
    const serverData = crashedRun(d);
    expect(serverData).toBe(join(d.runDir, "server"));
    expect(isLink(serverData)).toBe(false);
    const pid = liveServerPid(serverData);
    expect(pid, "the killed runner's server still runs").toBeDefined();
    const { lines, errs, o } = out();
    expect(await withEnv(d.env, () => main(["clean", d.runId, "--root", d.root], o)), errs.join("\n")).toBe(0);
    expect(lines.join("\n")).toContain(`eval: stopped run ${d.runId}'s server (pid ${pid})`);
    expect(lines.join("\n")).toContain("keeps no server data outside archive/");
    expect(alive(pid!)).toBe(false);
    expect(existsSync(join(serverData, "control.db"))).toBe(true); // under archive/, git-ignored: kept
    // Again: no server to stop.
    const again = out();
    expect(await withEnv(d.env, () => main(["clean", d.runId, "--root", d.root], again.o))).toBe(0);
    expect(again.lines.join("\n")).not.toContain("stopped");
  }, 240_000);

  linked("resume_dangling_link_says_gone: a resume whose server link dangles names the gone data", async () => {
    const d = deepRoot(3);
    const serverData = crashedRun(d);
    const pid = liveServerPid(join(d.runDir, "server"));
    if (pid !== undefined) process.kill(pid, "SIGKILL");
    while (pid !== undefined && alive(pid)) await new Promise((r) => setTimeout(r, 20));
    rmSync(serverData, { recursive: true, force: true }); // the cache was cleared; the link stays
    expect(isLink(join(d.runDir, "server"))).toBe(true);
    const { errs, o } = out();
    expect(await withEnv(d.env, () => main(["resume", d.runId, "--root", d.root], o))).toBe(1);
    expect(errs.join("\n")).toContain(`the run's server data ${serverData} is gone: start a new run`);
    expect(errs.join("\n")).not.toContain("EEXIST");
  }, 240_000);

  linked("resume_relinks_then_removes: a run folder that lost its link is relinked from run.json, then cleaned once scored", async () => {
    const d = deepRoot(4);
    const serverData = crashedRun(d);
    rmSync(join(d.runDir, "server")); // the link only (a copied or moved run folder)
    expect(existsSync(serverData)).toBe(true);
    const { lines, errs, o } = out();
    expect(await withEnv(d.env, () => main(["resume", d.runId, "--root", d.root], o)), errs.join("\n")).toBe(0);
    expect(readResults(join(d.runDir, "runs.jsonl")).map((r) => [r.key, r.score.success])).toEqual([["fake:tiny-format:1", true]]);
    expect(lines.join("\n")).toContain(`removed the run's server data ${serverData}`);
    expect(existsSync(serverData)).toBe(false);
    expect(isLink(join(d.runDir, "server"))).toBe(false);
  }, 240_000);
});
