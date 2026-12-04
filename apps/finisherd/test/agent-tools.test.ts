// The built-in agent's tools (plan 7A Task 8b; Decisions 11, 12, 14b, 14c): the native `fin`
// tool against a stand-in `fin` (a script that answers by its first word) and the real binary
// when it is built, and the workspace file tools.
import { existsSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, readSync, closeSync, realpathSync, rmSync, symlinkSync, writeFileSync, chmodSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { FinIndex, pathValues, runFinTool, type SessionEnv, STDOUT_MAX } from "../src/agent/builtin/fin-tool.ts";
import { builtinEnvironment } from "../src/agent/builtin/environment.ts";
import { builtinTools, isWrite, systemHash } from "../src/agent/builtin/tools.ts";
import { pathFree } from "../src/agent/builtin/path-free.ts";
import { confine, segments, workspaceTool } from "../src/agent/builtin/workspace-tools.ts";
import { childEnv } from "../src/env.ts";
import { debugBin, needBin, skipWithoutBin } from "./support/debug-bin.ts";

let tmp: string;
let ws: string;
let project: string;
let serverData: string;

beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-tools-")));
  project = join(tmp, "film");
  ws = join(project, "workspace", "S1");
  serverData = join(tmp, "server-data");
  mkdirSync(ws, { recursive: true });
  mkdirSync(join(serverData, "auth"), { recursive: true });
  writeFileSync(join(serverData, "auth", "local.key"), "secret-key");
});

afterEach(() => rmSync(tmp, { recursive: true, force: true }));

const posix = process.platform !== "win32";

const G = [
  { long: "--project", values: 1 },
  { long: "--idem-key", values: 1 },
  { long: "--dry-run", values: 0 },
  { long: "--branch", values: 1 },
  { long: "--timeline", values: 1 },
];
/** The index the stand-in answers `fin schema commands` with: its commands, plus two with paths. */
const INDEX = {
  globals: G,
  commands: [
    ...["echo", "json", "text", "fail", "spawn", "mark", "orphan", "big"].map((name) => ({ name, write: false, paths: [], flags: G })),
    { name: "caption.import", write: true, paths: [{ arg: "words", flag: "--words" }], flags: [...G, { long: "--words", values: 1 }, { long: "--track", values: 1 }, { long: "--style", values: 1 }] },
    { name: "asset.add", write: true, paths: [{ arg: "path", position: 0 }], flags: [...G, { long: "--name", values: 1 }, { long: "--copy", values: 0 }] },
  ],
};

/** A stand-in `fin`: `echo` prints its argv and env, `json`/`text` print, `fail` exits 3, `spawn` hangs with a child, `mark` writes a file. */
function fakeFin(): string {
  const path = join(tmp, "fin");
  writeFileSync(
    path,
    `#!${process.execPath}
const INDEX = ${JSON.stringify(INDEX)};
const [cmd, ...rest] = process.argv.slice(2);
const { spawn } = require("node:child_process");
const fs = require("node:fs");
if (cmd === undefined) { process.stdout.write('{"commands":["read: status view"]}\\n'); }
else if (cmd === "schema" && rest[0] === "commands") { if (fs.existsSync(__filename + ".noindex")) process.exit(1); process.stdout.write(JSON.stringify(INDEX)); }
else if (cmd === "mark") { fs.writeFileSync(rest[0], "ran"); }
else if (cmd === "orphan") { const c = spawn("sleep", ["30"], { stdio: ["ignore", "inherit", "ignore"] }); c.unref(); fs.writeFileSync(rest[0], String(c.pid)); process.exit(0); }
else if (cmd === "big") { process.stdout.write("x".repeat(3 * 1024 * 1024)); }
else if (cmd === "echo") { process.stdout.write(JSON.stringify({ argv: process.argv.slice(2), env: process.env, cwd: process.cwd(), stdin: fs.readFileSync(0, "utf8") })); }
else if (cmd === "json") { process.stdout.write('{"ok":1}\\n'); }
else if (cmd === "text") { process.stdout.write("plain words\\n"); }
else if (cmd === "fail") { process.stderr.write("e".repeat(5000) + "THE-END"); process.stdout.write('{"error":{"code":"USAGE"}}'); process.exit(3); }
else if (cmd === "spawn") { spawn("/bin/sh", ["-c", 'echo $$ > "$1.part" && mv "$1.part" "$1" && exec sleep 30', "sh", rest[0]], { stdio: "ignore" }); setInterval(() => {}, 1000); }
`,
  );
  chmodSync(path, 0o755);
  return path;
}

const env = (finPath: string, over: Partial<SessionEnv> = {}): SessionEnv => ({
  finPath,
  cwd: ws,
  env: { ...childEnv({ FIN_SERVER: "/run/finisherd.sock", FIN_SESSION: "S1" }), FIN_CREDENTIAL: join(serverData, "agents", "S1", "credential.json") },
  ...over,
});

const CALL = "01JC0000000000000000000006";
const code = async (p: Promise<unknown>) => ((await p.then(() => undefined, (e: FinError) => e)) as FinError | undefined)?.code;
const alive = (pid: number) => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};

describe.skipIf(!posix)("fin tool", () => {
  test("argv_without_shell", async () => {
    const fin = fakeFin();
    const argv = ["echo", "; rm -rf x", "$(touch pwned)", "`id`", "a b", "*"];
    const r = await runFinTool({ callId: CALL, argv, stdin: "line\n" }, env(fin));
    const out = (r.output as { stdout: { argv: string[]; cwd: string; stdin: string } }).stdout;
    expect(out.argv).toEqual(argv);
    expect(out.cwd).toBe(ws);
    expect(out.stdin).toBe("line\n");
    expect(existsSync(join(ws, "pwned"))).toBe(false);
    // argv[0] is a command word, never a path or an option.
    for (const bad of ["/bin/sh", "./fin", "--project", "", "VIEW"]) {
      expect(await code(runFinTool({ callId: CALL, argv: [bad] }, env(fin)))).toBe("USAGE");
    }
  });

  test.skipIf(skipWithoutBin(debugBin("fin")))("argv_reaches_the_real_fin_verbatim", async () => {
    const real = needBin(debugBin("fin"));
    const r = await runFinTool({ callId: CALL, argv: ["view", "; rm -rf x"] }, env(real));
    expect(r.ok).toBe(false);
    expect(r.output).toMatchObject({ exit: 2, stdout: { error: { code: "USAGE" } } });
  });

  test("env_is_allow_list_plus_session_vars", async () => {
    const fin = fakeFin();
    const parent = { ...process.env, FIN_TRAINING: "on", FIN_SERVER_DATA: serverData, FIN_AUTHOR: "someone", OPENROUTER_API_KEY: "sk-leak", FIN_CALL_IDEM: "0" };
    const base = childEnv({ FIN_SERVER: "/s.sock", FIN_SESSION: "S1" }, parent);
    // Even when the caller passes them, these never reach `fin`.
    const passed = { ...base, FIN_CREDENTIAL: "/c.json", FIN_SERVER_DATA: serverData, FIN_AUTHOR: "x", FIN_TRAINING: "on" };
    const r = await runFinTool({ callId: CALL, argv: ["echo"] }, env(fin, { env: passed }));
    const seen = (r.output as { stdout: { env: Record<string, string> } }).stdout.env;
    const allowed = new Set(["PATH", "HOME", "LANG", "TMPDIR", "FIN_SERVER", "FIN_SESSION", "FIN_CREDENTIAL", "FIN_CALL", "FIN_CALL_IDEM"]);
    // macOS adds `__CF_USER_TEXT_ENCODING` to every process it starts: the OS's, not passed by us.
    for (const k of Object.keys(seen)) expect(allowed.has(k) || k.startsWith("LC_") || k === "__CF_USER_TEXT_ENCODING", k).toBe(true);
    expect(seen).toMatchObject({ FIN_CALL: CALL, FIN_CALL_IDEM: "1", FIN_CREDENTIAL: "/c.json", FIN_SERVER: "/s.sock", FIN_SESSION: "S1" });
    for (const k of ["FIN_TRAINING", "FIN_SERVER_DATA", "FIN_AUTHOR", "OPENROUTER_API_KEY"]) expect(seen[k], k).toBeUndefined();
    expect(base.FIN_SERVER_DATA).toBeUndefined();
  });

  test("timeout_kills_tree", async () => {
    const fin = fakeFin();
    // `spawn`'s child records its own pid, whole (by rename), so a child the call left alive
    // records itself even when the timeout came first. Under load the timeout can come before
    // `fin` has started the child at all (#1108): that run kills no tree and tests nothing, so
    // the call runs again with twice the time.
    for (let timeoutMs = 400; ; timeoutMs *= 2) {
      const pidFile = join(tmp, `child-${timeoutMs}.pid`);
      const r = await runFinTool({ callId: CALL, argv: ["spawn", pidFile] }, env(fin, { timeoutMs }));
      expect(r).toMatchObject({ ok: false, output: { error: { code: "TOOL_TIMEOUT" } } });
      const t0 = Date.now();
      // wall-clock: a child the call left alive gets this long to record itself.
      while (!existsSync(pidFile) && Date.now() - t0 < 500) await new Promise((res) => setTimeout(res, 20));
      if (!existsSync(pidFile)) {
        expect(timeoutMs, "fin never started its child before the timeout").toBeLessThan(3_200);
        continue;
      }
      const child = Number(readFileSync(pidFile, "utf8"));
      await expect.poll(() => alive(child), { timeout: 3_000 }).toBe(false);
      return;
    }
  }, 20_000);

  test("an_abort_stops_the_call_and_its_tree", async () => {
    // A budget stop past its grace aborts the running calls (6b review): the executor answers at
    // once and `fin`'s process tree is gone.
    const fin = fakeFin();
    const pidFile = join(tmp, "child.pid");
    const exec = builtinTools({ finPath: fin, projectDirOf: () => project });
    const ac = new AbortController();
    const base = { sessionId: "S1", projectId: "P1", runId: "R1", callId: CALL, providerId: "p", cwd: ws, env: { PATH: process.env.PATH ?? "" } };
    const running = exec.run({ ...base, tool: "fin", input: { argv: ["spawn", pidFile] } }, ac.signal);
    while (!existsSync(pidFile) || readFileSync(pidFile, "utf8") === "") await new Promise((res) => setTimeout(res, 10));
    const t0 = Date.now();
    ac.abort(new Error("budget"));
    expect(await code(running)).toBe("SESSION_INTERRUPTED");
    expect(Date.now() - t0).toBeLessThan(1000);
    const child = Number(readFileSync(pidFile, "utf8"));
    while (alive(child) && Date.now() - t0 < 3000) await new Promise((res) => setTimeout(res, 20));
    expect(alive(child)).toBe(false);
    // An aborted signal stops a call before it starts, the workspace tools' too.
    expect(await code(exec.run({ ...base, tool: "workspace_write", input: { path: "late.md", content: "x" } }, ac.signal))).toBe("SESSION_INTERRUPTED");
    expect(existsSync(join(ws, "late.md"))).toBe(false);
    expect(await code(runFinTool({ callId: CALL, argv: ["json"] }, env(fin, { signal: ac.signal })))).toBe("SESSION_INTERRUPTED");
  });

  test("json_stdout_parsed", async () => {
    const fin = fakeFin();
    expect(await runFinTool({ callId: CALL, argv: ["json"] }, env(fin))).toEqual({ ok: true, output: { exit: 0, stdout: { ok: 1 } } });
    expect(await runFinTool({ callId: CALL, argv: ["text"] }, env(fin))).toEqual({ ok: true, output: { exit: 0, stdout: "plain words" } });
  });

  test("exit_and_stderr_tail", async () => {
    const fin = fakeFin();
    const r = await runFinTool({ callId: CALL, argv: ["fail"] }, env(fin));
    const out = r.output as { exit: number; stdout: unknown; stderrTail: string };
    expect(r.ok).toBe(false);
    expect(out.exit).toBe(3);
    expect(out.stdout).toEqual({ error: { code: "USAGE" } });
    expect(out.stderrTail.length).toBe(1024);
    expect(out.stderrTail.endsWith("THE-END")).toBe(true);
  });

  test("recognised_path_arguments_are_confined", async () => {
    const fin = fakeFin();
    const index = new FinIndex(
      [...INDEX.commands.filter((c) => c.name !== "echo"), { name: "echo", write: false, paths: [{ arg: "file", flag: "--file" }], flags: [...G, { long: "--file", values: 1 }] }],
      G,
    );
    expect(pathValues(["caption", "import", "--track", "t2", "--words=w.json"], index)).toEqual(["w.json"]);
    expect(pathValues(["asset", "add", "take.mp4"], index)).toEqual(["take.mp4"]);
    const roots = [ws, project];
    const key = join(serverData, "auth", "local.key");
    writeFileSync(join(ws, "w.json"), "[]");
    symlinkSync(key, join(ws, "key.json"));
    const run = (argv: string[]) => runFinTool({ callId: CALL, argv }, env(fin, { index, roots }));
    expect((await run(["echo", "--file", "w.json"])).ok).toBe(true);
    expect((await run(["echo", "--file", "../../other.mp4"])).ok).toBe(true); // the project folder
    for (const bad of [key, "../../../server-data/auth/local.key", "key.json", "/etc/hosts", "~/x"]) {
      expect(await code(run(["echo", "--file", bad])), bad).toBe("PATH_NOT_ALLOWED");
    }
  });

  test("the_executor_runs_fin_and_workspace_tools", async () => {
    const fin = fakeFin();
    const exec = builtinTools({ finPath: fin, projectDirOf: () => project });
    const ac = new AbortController();
    const base = { sessionId: "S1", projectId: "P1", runId: "R1", callId: CALL, providerId: "p", cwd: ws, env: { PATH: process.env.PATH ?? "" } };
    const r = await exec.run({ ...base, tool: "fin", input: { argv: ["json"] } }, ac.signal);
    expect(r).toEqual({ ok: true, output: { exit: 0, stdout: { ok: 1 } } });
    expect(await exec.run({ ...base, tool: "workspace_write", input: { path: "n.md", content: "hi" } }, ac.signal)).toMatchObject({ ok: true });
    expect(readFileSync(join(ws, "n.md"), "utf8")).toBe("hi");
    expect(await code(exec.run({ ...base, tool: "shell", input: {} }, ac.signal))).toBe("USAGE");
    expect(await code(exec.run({ ...base, tool: "fin", input: { argv: "view" } }, ac.signal))).toBe("USAGE");
    expect(isWrite("workspace_read", {}, undefined)).toBe(false);
    // Without the index nothing is known to be a read: serial (review M5).
    expect(isWrite("fin", { argv: ["item", "trim", "--dry-run"] }, undefined)).toBe(true);
    expect(isWrite("fin", { argv: ["view"] }, undefined)).toBe(true);
  });

  // Review findings (plan 7A Task 8b) ------------------------------------------------------

  const INDEXED = () => new FinIndex(INDEX.commands, G);
  const roots = () => [ws, project];

  test("b1_global_flags_between_command_words_are_read", async () => {
    const fin = fakeFin();
    const index = INDEXED();
    const run = (argv: string[]) => runFinTool({ callId: CALL, argv }, env(fin, { index, roots: roots() }));
    // The review's shape: `--project /` between the command words, a file outside.
    const shape = ["caption", "--project", "/", "import", "--words", "/etc/passwd", "--track", "t1"];
    expect(index.parse(shape)).toMatchObject({ command: { name: "caption.import" }, paths: ["/etc/passwd"], project: ["/"] });
    expect(await code(run(shape))).toBe("PROJECT_NOT_FOUND");
    // Variants: the flag elsewhere, inline, another global between the words, the own project.
    for (const argv of [
      ["caption", "import", "--project=/", "--words", "/etc/passwd", "--track", "t1"],
      ["caption", "import", "--words", "w.json", "--track", "t1", "--project", tmp],
      ["caption", "--project", join(project, "workspace"), "import", "--words", "w.json"],
    ]) {
      expect(await code(run(argv)), argv.join(" ")).toBe("PROJECT_NOT_FOUND");
    }
    for (const argv of [
      ["caption", "--branch", "b1", "import", "--words", "/etc/passwd", "--track", "t1"],
      ["caption", "--dry-run", "import", "--words=/etc/passwd"],
      ["caption", "--project", project, "import", "--words", "/etc/passwd"],
      ["caption", "--project", join(project, "workspace", ".."), "--timeline", "tl", "import", "--words", "../../../server-data/auth/local.key"],
    ]) {
      expect(await code(run(argv)), argv.join(" ")).toBe("PATH_NOT_ALLOWED");
    }
    // A flag that is no global one before the command words are complete: refused, not guessed.
    for (const argv of [
      ["caption", "--words", "/etc/passwd", "import"],
      ["caption", "-x", "import", "--words", "w.json"],
      ["caption", "--", "import", "--words", "/etc/passwd"],
    ]) {
      expect(await code(run(argv)), argv.join(" ")).toBe("USAGE");
    }
    writeFileSync(join(ws, "w.json"), "[]");
    expect((await run(["caption", "--project", project, "import", "--words", "w.json"])).ok).toBe(true);
  });

  test("h3_positionals_follow_flag_arity_and_double_dash", async () => {
    const fin = fakeFin();
    const index = INDEXED();
    expect(pathValues(["asset", "add", "--branch", "b1", "/etc/passwd"], index)).toEqual(["/etc/passwd"]);
    expect(pathValues(["asset", "add", "--name", "n", "--copy", "take.mp4"], index)).toEqual(["take.mp4"]);
    expect(pathValues(["asset", "add", "--", "--name"], index)).toEqual(["--name"]);
    expect(pathValues(["asset", "--idem-key", "k", "add", "take.mp4"], index)).toEqual(["take.mp4"]);
    // What the tool cannot follow on a command with paths is refused (fin's own check is the authority).
    for (const argv of [["asset", "add", "-x", "/etc/passwd"], ["asset", "add", "--unknown", "/etc/passwd"], ["asset", "add", "--copy=1", "a"], ["caption", "import", "--words"]]) {
      expect(() => index.parse(argv), argv.join(" ")).toThrow(/cannot read/);
    }
    const run = (argv: string[]) => runFinTool({ callId: CALL, argv }, env(fin, { index, roots: roots() }));
    expect(await code(run(["asset", "add", "--branch", "b1", "/etc/passwd"]))).toBe("PATH_NOT_ALLOWED");
    expect(await code(run(["asset", "add", "--", "/etc/passwd"]))).toBe("PATH_NOT_ALLOWED");
    expect(await code(run(["asset", "add", "-x", "/etc/passwd"]))).toBe("USAGE");
  });

  test("h2_no_index_fails_closed_and_is_retried", async () => {
    const fin = fakeFin();
    const exec = builtinTools({ finPath: fin, projectDirOf: () => project });
    const base = { sessionId: "S1", projectId: "P1", runId: "R1", callId: CALL, providerId: "p", cwd: ws, env: { PATH: process.env.PATH ?? "" } };
    const mark = join(tmp, "ran");
    writeFileSync(`${fin}.noindex`, "");
    expect(await code(exec.run({ ...base, tool: "fin", input: { argv: ["mark", mark] } }, new AbortController().signal))).toBe("PROVIDER_UNAVAILABLE");
    expect(existsSync(mark)).toBe(false);
    // runFinTool itself never runs a confined call without one.
    expect(await code(runFinTool({ callId: CALL, argv: ["mark", mark] }, env(fin, { roots: roots() })))).toBe("PROVIDER_UNAVAILABLE");
    expect(existsSync(mark)).toBe(false);
    rmSync(`${fin}.noindex`);
    expect(await exec.run({ ...base, tool: "fin", input: { argv: ["mark", mark] } }, new AbortController().signal)).toMatchObject({ ok: true });
    expect(existsSync(mark)).toBe(true);
    // And the runtime's project folder reaches fin, whatever the session env said.
    const seen = await exec.run({ ...base, env: { ...base.env, FIN_PROJECT_DIR: "/" }, tool: "fin", input: { argv: ["echo"] } }, new AbortController().signal);
    expect((seen.output as { stdout: { env: Record<string, string> } }).stdout.env.FIN_PROJECT_DIR).toBe(project);
  });

  test("m4_an_abort_during_the_path_check_starts_nothing", async () => {
    const fin = fakeFin();
    const mark = join(tmp, "ran");
    const ac = new AbortController();
    const running = runFinTool({ callId: CALL, argv: ["mark", mark] }, env(fin, { index: INDEXED(), roots: roots(), signal: ac.signal }));
    ac.abort(new Error("stop"));
    expect(await code(running)).toBe("SESSION_INTERRUPTED");
    // Through the executor too: it answers at once and the call it was checking never starts.
    const exec = builtinTools({ finPath: fin, projectDirOf: () => project });
    const ac2 = new AbortController();
    const base = { sessionId: "S1", projectId: "P1", runId: "R1", callId: CALL, providerId: "p", cwd: ws, env: { PATH: process.env.PATH ?? "" } };
    const r2 = exec.run({ ...base, tool: "fin", input: { argv: ["mark", mark] } }, ac2.signal);
    ac2.abort(new Error("stop"));
    expect(await code(r2)).toBe("SESSION_INTERRUPTED");
    await new Promise((res) => setTimeout(res, 300));
    expect(existsSync(mark)).toBe(false);
  });

  test("m6_stdout_is_bounded_to_what_the_loop_uses", async () => {
    const fin = fakeFin();
    const r = await runFinTool({ callId: CALL, argv: ["big"] }, env(fin));
    const out = r.output as { stdout: string; stdoutTruncated?: boolean };
    expect(out.stdoutTruncated).toBe(true);
    expect(Buffer.byteLength(out.stdout)).toBeLessThanOrEqual(STDOUT_MAX);
    expect(STDOUT_MAX).toBe(1024 * 1024);
  });

  test("l10_a_child_holding_the_pipe_is_killed_at_the_timeout", async () => {
    const fin = fakeFin();
    const pidFile = join(tmp, "orphan.pid");
    const t0 = Date.now();
    const r = await runFinTool({ callId: CALL, argv: ["orphan", pidFile] }, env(fin, { timeoutMs: 400 }));
    expect(Date.now() - t0).toBeLessThan(3000);
    expect(r).toMatchObject({ ok: false, output: { error: { code: "TOOL_TIMEOUT" } } });
    const child = Number(readFileSync(pidFile, "utf8"));
    while (alive(child) && Date.now() - t0 < 3000) await new Promise((res) => setTimeout(res, 20));
    expect(alive(child)).toBe(false);
  });

  test("m5_dry_run_is_a_read_only_as_a_flag", () => {
    const index = INDEXED();
    expect(isWrite("fin", { argv: ["asset", "add", "--dry-run", "a.mp4"] }, index)).toBe(false);
    expect(isWrite("fin", { argv: ["caption", "--dry-run", "import", "--words", "w"] }, index)).toBe(false);
    expect(isWrite("fin", { argv: ["asset", "add", "--", "--dry-run"] }, index)).toBe(true);
    expect(isWrite("fin", { argv: ["asset", "add", "--name", "--dry-run", "a.mp4"] }, index)).toBe(true);
    expect(isWrite("fin", { argv: ["caption", "import", "--words", "--dry-run"] }, index)).toBe(true);
    expect(isWrite("fin", { argv: ["asset", "add", "-x", "--dry-run"] }, index)).toBe(true);
    expect(isWrite("fin", { argv: ["echo", "x"] }, index)).toBe(false);
    expect(isWrite("fin", { argv: ["nothing"] }, index)).toBe(true);
  });
});

describe.skipIf(!posix)("session environment", () => {
  test("system_prompt_is_role_and_map_only_and_the_env_is_the_allow_list", async () => {
    const fin = fakeFin();
    const e = builtinEnvironment({ finPath: fin, server: "/run/f.sock", projectDirOf: () => project, rolePrompt: (s) => `You are the ${s.role}.` });
    const session = (id: string) => ({ id, projectId: "P1", role: "editor" }) as Parameters<typeof e.prepare>[0];
    const [a, b] = [await e.prepare(session("S1")), await e.prepare(session("S2"))];
    expect(a.system).toBe(b.system);
    expect(systemHash(a.system)).toBe(systemHash(b.system));
    expect(a.system).toContain("You are the editor.");
    expect(a.system).toContain("read: status view");
    expect(a.cwd).toBe(join(project, "workspace", "S1"));
    expect(existsSync(b.cwd)).toBe(true);
    expect(a.env).toMatchObject({ FIN_SERVER: "/run/f.sock", FIN_SESSION: "S1" });
    expect(a.env.FIN_SERVER_DATA).toBeUndefined();
  });
});

describe("workspace tools", () => {
  test("rejects_absolute_and_dotdot", async () => {
    for (const bad of ["/etc/passwd", "C:\\Windows\\x", "c:x", "\\\\server\\share\\x", "\\x", "../x", "a/../../x", "a/../b", "a\\..\\b", "x\0y"]) {
      expect(await code(workspaceTool("workspace_read", { path: bad }, ws)), bad).toBe("PATH_NOT_ALLOWED");
      expect(await code(workspaceTool("workspace_write", { path: bad, content: "x" }, ws)), bad).toBe("PATH_NOT_ALLOWED");
    }
    expect(await code(workspaceTool("workspace_list", { path: ".." }, ws))).toBe("PATH_NOT_ALLOWED");
    expect(await code(workspaceTool("workspace_read", { path: 7 }, ws))).toBe("USAGE");
  });

  test.skipIf(!posix)("rejects_symlink_escape", async () => {
    const key = join(serverData, "auth", "local.key");
    symlinkSync(key, join(ws, "key"));
    symlinkSync(join(serverData, "auth"), join(ws, "auth"));
    expect(await code(workspaceTool("workspace_read", { path: "key" }, ws))).toBe("PATH_NOT_ALLOWED");
    expect(await code(workspaceTool("workspace_read", { path: "auth/local.key" }, ws))).toBe("PATH_NOT_ALLOWED");
    expect(await code(workspaceTool("workspace_write", { path: "key", content: "pwned", mode: "overwrite" }, ws))).toBe("PATH_NOT_ALLOWED");
    expect(await code(workspaceTool("workspace_write", { path: "auth/new", content: "x" }, ws))).toBe("PATH_NOT_ALLOWED");
    expect(await code(workspaceTool("workspace_list", { path: "auth" }, ws))).toBe("PATH_NOT_ALLOWED");
    expect(readFileSync(key, "utf8")).toBe("secret-key");
    expect(readdirSync(join(serverData, "auth"))).toEqual(["local.key"]);
    // A link that stays inside is followed.
    writeFileSync(join(ws, "real.md"), "inside");
    symlinkSync(join(ws, "real.md"), join(ws, "alias.md"));
    expect(await workspaceTool("workspace_read", { path: "alias.md" }, ws)).toMatchObject({ ok: true, output: { content: "inside" } });
  });

  test.skipIf(!posix)("case_folding_on_windows", async () => {
    // On a case-insensitive volume `WS` and `ws` are one folder; on Linux they are two. A link to
    // the other spelling is inside when paths fold (Windows, macOS) and outside when they do not.
    const lower = join(tmp, "ws");
    const upper = join(tmp, "WS");
    mkdirSync(lower);
    // A case-insensitive volume (macOS by default) has one folder for both: nothing to compare.
    if (existsSync(upper)) return;
    mkdirSync(upper);
    writeFileSync(join(upper, "f.md"), "x");
    symlinkSync(join(upper, "f.md"), join(lower, "f.md"));
    expect(await confine("f.md", lower, { fold: true })).toMatchObject({ rel: "f.md" });
    expect(await code(confine("f.md", lower, { fold: false }))).toBe("PATH_NOT_ALLOWED");
  });

  test("size_caps", async () => {
    writeFileSync(join(ws, "big.txt"), "a".repeat(1000));
    const r = await workspaceTool("workspace_read", { path: "big.txt" }, ws, { readMax: 400 });
    expect(r.output).toMatchObject({ size: 1000, offset: 0, truncated: true, next: 400 });
    expect((r.output as { content: string }).content).toHaveLength(400);
    const tail = await workspaceTool("workspace_read", { path: "big.txt", offset: 900, limit: 500 }, ws, { readMax: 400 });
    expect(tail.output).toMatchObject({ offset: 900, content: "a".repeat(100) });
    expect(await code(workspaceTool("workspace_write", { path: "x", content: "b".repeat(101) }, ws, { fileMax: 100 }))).toBe("FILE_TOO_LARGE");
    expect(await code(workspaceTool("workspace_write", { path: "y", content: "b".repeat(50) }, ws, { workspaceMax: 1020 }))).toBe("WORKSPACE_FULL");
    expect(existsSync(join(ws, "x")) || existsSync(join(ws, "y"))).toBe(false);
  });

  test.skipIf(process.platform === "win32" || process.getuid?.() === 0)("fs_error_names_no_host_path: an unmapped error is INTERNAL with its code only", async () => {
    writeFileSync(join(ws, "locked.txt"), "x");
    chmodSync(join(ws, "locked.txt"), 0o000);
    try {
      const e = await workspaceTool("workspace_read", { path: "locked.txt" }, ws).then(
        () => undefined,
        (x: unknown) => x as FinError,
      );
      expect({ code: e?.code, details: e?.details }).toEqual({ code: "INTERNAL", details: { cause: "EACCES", syscall: "open" } });
      expect(JSON.stringify([e!.message, e!.details])).not.toContain(basename(tmp));
    } finally {
      chmodSync(join(ws, "locked.txt"), 0o600);
    }
  });

  test("write_is_temp_then_rename", async () => {
    expect(await workspaceTool("workspace_write", { path: "notes/a.md", content: "one" }, ws)).toEqual({ ok: true, output: { path: "notes/a.md", size: 3, mode: "create" } });
    expect(await code(workspaceTool("workspace_write", { path: "notes/a.md", content: "two" }, ws))).toBe("ALREADY_EXISTS");
    if (process.platform === "win32") {
      // Windows cannot rename over a file another handle holds open (MoveFileEx): the write is
      // refused as a conflict to retry, naming only the workspace path, and leaves no temp file.
      const fd = openSync(join(ws, "notes", "a.md"), "r");
      try {
        const e = await workspaceTool("workspace_write", { path: "notes/a.md", content: "replaced", mode: "overwrite" }, ws).then(
          () => undefined,
          (x: unknown) => x as FinError,
        );
        expect(e).toBeDefined();
        expect({ code: e!.code, details: e!.details }).toEqual({ code: "CONFLICT", details: { reason: "fileInUse", path: "notes/a.md" } });
        expect(e!.fix).toBeDefined();
        // No host path: the test's own (unique) temp folder name appears nowhere.
        expect(JSON.stringify([e!.message, e!.details, e!.fix]).toLowerCase()).not.toContain(basename(tmp).toLowerCase());
        expect(readdirSync(join(ws, "notes"))).toEqual(["a.md"]);
      } finally {
        closeSync(fd);
      }
      // A read-only file is replaced, as a POSIX rename replaces it.
      chmodSync(join(ws, "notes", "a.md"), 0o444);
      await workspaceTool("workspace_write", { path: "notes/a.md", content: "read-only", mode: "overwrite" }, ws);
      expect(readFileSync(join(ws, "notes", "a.md"), "utf8")).toBe("read-only");
      expect(readdirSync(join(ws, "notes"))).toEqual(["a.md"]);
      await workspaceTool("workspace_write", { path: "notes/a.md", content: "replaced", mode: "overwrite" }, ws);
    } else {
      // A reader holding the old file still reads the old bytes: the new file replaced it whole.
      const fd = openSync(join(ws, "notes", "a.md"), "r");
      await workspaceTool("workspace_write", { path: "notes/a.md", content: "replaced", mode: "overwrite" }, ws);
      const buf = Buffer.alloc(16);
      const n = readSync(fd, buf, 0, 16, 0);
      closeSync(fd);
      expect(buf.subarray(0, n).toString()).toBe("one");
    }
    expect(readFileSync(join(ws, "notes", "a.md"), "utf8")).toBe("replaced");
    await workspaceTool("workspace_write", { path: "notes/a.md", content: "+more", mode: "append" }, ws);
    expect(readFileSync(join(ws, "notes", "a.md"), "utf8")).toBe("replaced+more");
    // No temp file is left behind.
    expect(readdirSync(join(ws, "notes"))).toEqual(["a.md"]);
    const listed = await workspaceTool("workspace_list", {}, ws);
    expect(listed.output).toEqual({ path: ".", entries: [{ name: "notes", kind: "dir" }] });
    expect((await workspaceTool("workspace_list", { path: "notes" }, ws)).output).toEqual({ path: "notes", entries: [{ name: "a.md", kind: "file", size: 13 }] });
    expect(await code(workspaceTool("workspace_read", { path: "nope.md" }, ws))).toBe("NOT_FOUND");
  });
});

describe("errors the model sees name no host path (Windows follow-up 2026-11-14)", () => {
  const base = () => ({ sessionId: "S1", projectId: "P1", runId: "R1", callId: CALL, providerId: "p", cwd: ws, env: { PATH: process.env.PATH ?? "" } });

  test("a fin the tool cannot run is PROVIDER_UNAVAILABLE by its code, without its path", async () => {
    const missing = join(tmp, "no-such", process.platform === "win32" ? "fin.exe" : "fin");
    const e = (await builtinTools({ finPath: missing, projectDirOf: () => project }).run({ ...base(), tool: "fin", input: { argv: ["status"] } }, new AbortController().signal).then(
      () => undefined,
      (x: FinError) => x,
    )) as FinError;
    expect(e).toMatchObject({ code: "PROVIDER_UNAVAILABLE", message: "the fin tool cannot read fin's command index", details: { cause: "ENOENT" }, fix: "check agents.finPath" });
    expect(JSON.stringify({ message: e.message, details: e.details, fix: e.fix })).not.toContain(tmp);
  });

  test("pathFree keeps a FinError and reduces anything else to its code", () => {
    const err = Object.assign(new Error(`EPERM: operation not permitted, rename '${join(tmp, "a")}' -> '${join(tmp, "b")}'`), { code: "EPERM", syscall: "rename" });
    expect(pathFree("workspace_write", err)).toMatchObject({ code: "INTERNAL", message: "workspace_write failed: EPERM (rename)", details: { cause: "EPERM", syscall: "rename" } });
    expect(pathFree("the turn", new TypeError(`bad ${tmp}`))).toMatchObject({ code: "INTERNAL", message: "the turn failed: unknown", details: { cause: "unknown", name: "TypeError" } });
    expect(JSON.stringify(pathFree("x", err).details)).not.toContain(tmp);
  });
});

test("on Windows the workspace tools refuse a stream name (`:` in a segment); elsewhere it is a plain name (#592)", () => {
  for (const path of ["x.key::$DATA", "sub::$INDEX_ALLOCATION/x.txt", "d/e:f.txt"]) {
    expect(() => segments(path, "win32")).toThrow(expect.objectContaining({ code: "PATH_NOT_ALLOWED", details: expect.objectContaining({ reason: "stream" }) }));
  }
  expect(segments("12:30.txt", "linux")).toEqual(["12:30.txt"]);
});
