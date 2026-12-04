// The sandbox marker kept for crash recovery (issue #526, `agent/scope-marker.ts`): a sandbox that
// may start a process without the launcher records its marker in the session directory (beside
// `provider.pid`) before its first process and drops it at a clean close; the next start's boot
// sweeps what a crash left, before anything resumes. Only a marker of the exact shape is swept:
// a garbled, oversized or linked file sweeps nothing unrelated.
import { spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Session } from "@finisher/contracts";
import { processEnvironment, sandboxStatus } from "@finisher/fin-node";
import { Effect, Exit, Scope } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, onTestFinished, test } from "vitest";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { FakeAdapter } from "../src/agent/fake.ts";
import { openSessionSandbox, type SessionSandbox, type SessionSandboxDeps } from "../src/agent/sandbox.ts";
import { ensureHostDirs, sweepHostSandboxes } from "../src/agent/session-dirs.ts";
import { forgetMarker, MAX_BYTES, MAX_MARKERS, readMarkers, recordMarker, SCOPE_FILE, type ScopeSweepDeps, sweepScopeMarkers } from "../src/agent/scope-marker.ts";
import { AgentStore } from "../src/agent/store.ts";
import { openControlStore } from "../src/control/db.ts";
import { procIsOurs, SCOPE_ENV, scanMarked } from "../src/sandbox/marked-sweep.ts";
import { processStart } from "../src/sandbox/process-start.ts";
import type { SandboxStatus } from "../src/sandbox/status.ts";
import { makeRuntime } from "./support/runtime-doubles.ts";
import { collectOutput } from "./support/child-output.ts";

const SWEEPS = process.platform === "darwin" || (process.platform === "linux" && procIsOurs());
const RECORDS = process.platform === "darwin" || process.platform === "linux";
const SESSION_ID = "01S0000000000000000000000A";
const marker = () => randomBytes(16).toString("hex");
const wait = (ms: number) => new Promise((r) => setTimeout(r, ms));
const saved = { hooks: process.env.FIN_TEST_HOOKS, ready: process.env.FIN_TEST_SANDBOX_READY };
beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
  process.env.FIN_TEST_SANDBOX_READY = "agent";
});
afterAll(() => {
  for (const [k, v] of [["FIN_TEST_HOOKS", saved.hooks], ["FIN_TEST_SANDBOX_READY", saved.ready]] as const) {
    if (v === undefined) delete process.env[k];
    else process.env[k] = v;
  }
});

let tmp: string;
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-scope-")));
});
afterEach(() => rmSync(tmp, { recursive: true, force: true }));

/** A session directory under `<tmp>/data/agents`. */
const sessionDir = (id = SESSION_ID) => {
  const d = join(tmp, "data", "agents", id);
  mkdirSync(d, { recursive: true, mode: 0o700 });
  return d;
};
const fileIn = (dir: string) => join(dir, SCOPE_FILE);
/** A sweep that records what it was asked to sweep and ends as `outcome`. */
const spy = (outcome: (m: string) => "swept" | "none" | "incomplete:deadline" | "skipped:notOurNamespace" | "throw") => {
  const asked: string[] = [];
  const sweep: ScopeSweepDeps["sweep"] = async (m) => {
    asked.push(m);
    const o = outcome(m);
    if (o === "throw") throw new Error("boom");
    return { outcome: o, killed: [] };
  };
  return { asked, sweep };
};

describe("the scope marker file", () => {
  test("recorded whole and private, several at once, dropped one by one", () => {
    const dir = sessionDir();
    const [a, b] = [marker(), marker()];
    recordMarker(dir, a);
    recordMarker(dir, b);
    recordMarker(dir, a);
    expect(JSON.parse(readFileSync(fileIn(dir), "utf8"))).toEqual({ v: 1, markers: [b, a] });
    if (process.platform !== "win32") expect(statSync(fileIn(dir)).mode & 0o777).toBe(0o600);
    forgetMarker(dir, a);
    expect(readMarkers(dir)).toEqual([b]);
    forgetMarker(dir, b);
    expect(existsSync(fileIn(dir))).toBe(false);
    expect(readMarkers(dir)).toBeUndefined();
    // Never anything but a marker.
    expect(() => recordMarker(dir, "FIN_SANDBOX_SCOPE=x")).toThrow(/not a sandbox marker/);
    expect(() => recordMarker(dir, a.toUpperCase())).toThrow(/not a sandbox marker/);
  });

  test("a garbled, oversized or linked file sweeps nothing but its well-formed markers, and goes", async () => {
    const good = marker();
    const cases: Record<string, (f: string) => void> = {
      notJson: (f) => writeFileSync(f, "{not json"),
      wrongVersion: (f) => writeFileSync(f, JSON.stringify({ v: 2, markers: [good] })),
      notAList: (f) => writeFileSync(f, JSON.stringify({ v: 1, markers: good })),
      oversized: (f) => writeFileSync(f, JSON.stringify({ v: 1, markers: [good], pad: "x".repeat(MAX_BYTES) })),
      aDirectory: (f) => mkdirSync(f),
      ...(process.platform === "win32" ? {} : { aLink: (f: string) => (writeFileSync(`${f}.real`, JSON.stringify({ v: 1, markers: [good] })), symlinkSync(`${f}.real`, f)) }),
    };
    for (const [name, make] of Object.entries(cases)) {
      const dir = sessionDir(name);
      make(fileIn(dir));
      expect(readMarkers(dir), name).toEqual([]);
    }
    // Mixed: only the exact shape (32 lowercase hex) passes; duplicates once.
    const mixed = sessionDir("mixed");
    writeFileSync(fileIn(mixed), JSON.stringify({ v: 1, markers: [good, "", "x", `${good}0`, good.toUpperCase(), `${SCOPE_ENV}=${good}`, 7, null, good] }));
    expect(readMarkers(mixed)).toEqual([good]);
    const s = spy(() => "swept");
    await sweepScopeMarkers(join(tmp, "data", "agents"), { sweep: s.sweep });
    expect(s.asked).toEqual([good]);
    // Each unreadable file is dropped (a directory in its place is left: never removed recursively).
    for (const name of [...Object.keys(cases).filter((n) => n !== "aDirectory"), "mixed"]) expect(existsSync(fileIn(join(tmp, "data", "agents", name))), name).toBe(false);
    if (process.platform !== "win32") expect(existsSync(`${fileIn(join(tmp, "data", "agents", "aLink"))}.real`)).toBe(true);
  });

  test("a sweep that did not finish keeps its marker for the next start; a finished one drops it", async () => {
    const [done, short, failed, skipped] = [marker(), marker(), marker(), marker()];
    const dir = sessionDir();
    for (const m of [done, short, failed, skipped]) recordMarker(dir, m);
    sessionDir("01S0000000000000000000000B"); // no file: nothing asked
    const s = spy((m) => (m === short ? "incomplete:deadline" : m === failed ? "throw" : m === skipped ? "skipped:notOurNamespace" : "none"));
    const out = await sweepScopeMarkers(join(tmp, "data", "agents"), { sweep: s.sweep });
    expect(s.asked).toEqual([done, short, failed, skipped]);
    expect(out.map((o) => o.outcome)).toEqual(["none", "incomplete:deadline", "failed", "skipped:notOurNamespace"]);
    expect(readMarkers(dir)).toEqual([short, failed]);
    // No agents directory at all: nothing.
    expect(await sweepScopeMarkers(join(tmp, "none"), { sweep: s.sweep })).toEqual([]);
  });

  // Not as root (it opens anything) nor on Windows (no modes): a file this user cannot open stands
  // in for a transient failure (EMFILE, EIO).
  test.runIf(process.platform !== "win32" && process.getuid?.() !== 0)("a file that cannot be opened is kept whole: never rewritten without its other markers", async () => {
    const [a, b, c] = [marker(), marker(), marker()];
    const dir = sessionDir();
    recordMarker(dir, a);
    recordMarker(dir, b);
    // (The tmp tree is removed after the test whatever this file's mode: its directory is ours.)
    chmodSync(fileIn(dir), 0o000);
    expect(() => readMarkers(dir)).toThrow(/^the sandbox marker file cannot be read \(EACCES\)$/);
    // The record fails (the sandbox's open then fails); the drop and the sweep leave the file.
    expect(() => recordMarker(dir, c)).toThrow(/cannot be read/);
    forgetMarker(dir, a);
    const s = spy(() => "none");
    expect(await sweepScopeMarkers(join(tmp, "data", "agents"), { sweep: s.sweep })).toEqual([{ dir: SESSION_ID, outcome: "failed", killed: [] }]);
    expect(s.asked).toEqual([]);
    chmodSync(fileIn(dir), 0o600);
    expect(readMarkers(dir)).toEqual([a, b]);
  });

  test("a full file evicts its oldest marker for a new one", () => {
    const dir = sessionDir();
    const all = Array.from({ length: MAX_MARKERS }, marker);
    for (const m of all) expect(recordMarker(dir, m)).toBe(0);
    const fresh = marker();
    expect(recordMarker(dir, fresh)).toBe(1);
    expect(readMarkers(dir)).toEqual([...all.slice(1), fresh]);
    // One already there is moved last, nothing evicted.
    expect(recordMarker(dir, all[5]!)).toBe(0);
    expect(readMarkers(dir)).toHaveLength(MAX_MARKERS);
  });
});

const withAgent = (agent: SandboxStatus["agent"]): (() => SandboxStatus) => () => ({ ...sandboxStatus(), agent });
const NOT_READY = withAgent({ kind: "disabled", reason: "profileNotReady" });

function deps(): SessionSandboxDeps {
  const data = join(tmp, "data");
  const project = join(tmp, "P");
  for (const d of [data, project, join(tmp, "home")]) mkdirSync(d, { recursive: true, mode: 0o700 });
  const parent = { PATH: process.env.PATH ?? "/usr/bin:/bin", HOME: join(tmp, "home"), LANG: "C.UTF-8" };
  return { serverData: data, projectDirOf: () => project, finPath: "/bin/sh", localEndpoint: join(data, "run", "fin.sock"), status: NOT_READY, killGraceMs: 2000, parent, hostRoot: tmp };
}
const session = { id: SESSION_ID, projectId: "01P0000000000000000000000A", harness: "fake", mode: "draft" } as unknown as Session;

/** A direct-mode session sandbox, open in a scope of its own (`extra` over the test's deps). */
async function openBox(extra: Partial<SessionSandboxDeps> = {}): Promise<{ box: SessionSandbox; close: () => Promise<void> }> {
  const scope = await Effect.runPromise(Scope.make());
  const box = await Effect.runPromise(Scope.provide(scope)(openSessionSandbox(session, "fake", { ...deps(), ...extra })) as Effect.Effect<SessionSandbox>);
  return { box, close: () => Effect.runPromise(Scope.close(scope, Exit.void)) };
}

/** Not a zombie and still the process that started at `start`. */
function alive(pid: number, start: string): boolean {
  try {
    process.kill(pid, 0);
  } catch {
    return false;
  }
  return processStart(pid) === start;
}

/** The environment of `pid` (Linux: `/proc`; macOS: fin-node), `[]` when unreadable. */
function envOf(pid: number): string[] {
  try {
    return process.platform === "linux" ? readFileSync(`/proc/${pid}/environ`, "latin1").split("\0") : (processEnvironment(pid) ?? []);
  } catch {
    return [];
  }
}

/**
 * Starts a `setsid` node that outlives its group (node: macOS shows its environment), through
 * `box` (its marker) or directly with marker `m`. The forking parent leads the box's group, which
 * dies with it (`startProcess`), so it exits only once the child has left that group and `exec`ed
 * node: it reads a close-on-exec pipe to its end, which comes at the child's `exec` (or exit).
 */
async function escapee(box: SessionSandbox | string): Promise<{ pid: number; start: string }> {
  const fork =
    "use POSIX; pipe(my $r, my $w) or die; my $p = fork() // die; if (!$p) { close $r; POSIX::setsid() // exit 126; open STDIN, '<', '/dev/null'; open STDOUT, '>', '/dev/null'; open STDERR, '>', '/dev/null'; exec @ARGV; exit 127 } close $w; 1 while sysread($r, my $b, 1); print \"$p\\n\";";
  const argv = ["/usr/bin/perl", "-e", fork, process.execPath, "-e", "setTimeout(() => {}, 300000)"];
  let out = "";
  if (typeof box === "string") {
    const c = spawn(argv[0]!, argv.slice(1), { env: { PATH: "/usr/bin:/bin", [SCOPE_ENV]: box }, stdio: ["ignore", "pipe", "ignore"] });
    c.stdout.on("data", (b: Buffer) => (out += b.toString()));
    await new Promise((r) => c.once("close", r));
  } else {
    const child = await Effect.runPromise(box.spawn(argv, { cwd: box.workspace, stdio: "pipe" }));
    out = (await collectOutput(child, child.exited)).stdout;
  }
  const pid = Number(out.trim());
  expect(Number.isInteger(pid) && pid > 1, out).toBe(true);
  const entry = `${SCOPE_ENV}=${typeof box === "string" ? box : box.env[SCOPE_ENV]}`;
  const start = processStart(pid);
  onTestFinished(() => {
    if (start !== null && alive(pid, start)) process.kill(pid, "SIGKILL");
  });
  expect(start).not.toBeNull();
  expect(envOf(pid)).toContain(entry);
  return { pid, start: start! };
}

describe.runIf(RECORDS)("the sandbox records its marker", () => {
  test("before its first process, beside provider.pid; dropped at a clean close", async () => {
    const { box, close } = await openBox();
    const dir = join(tmp, "data", "agents", SESSION_ID);
    try {
      expect(box.mode).toBe("direct");
      expect(readMarkers(dir)).toEqual([box.env[SCOPE_ENV]]);
    } finally {
      await close();
    }
    expect(existsSync(fileIn(dir))).toBe(false);
  });

  test("a close whose sweep did not finish keeps the marker for the next start", async () => {
    const dir = join(tmp, "data", "agents", SESSION_ID);
    for (const outcome of ["incomplete:deadline", "throw"] as const) {
      const s = spy(() => outcome);
      const { box, close } = await openBox({ markedSweep: s.sweep });
      const m = box.env[SCOPE_ENV]!;
      await close();
      expect(s.asked, outcome).toEqual([m]);
      expect(readMarkers(dir), outcome).toEqual([m]);
      forgetMarker(dir, m);
    }
  });

  test("an open that fails after the record drops the marker", async () => {
    const dir = join(tmp, "data", "agents", SESSION_ID);
    const seen: Array<string[] | undefined> = [];
    // A CLI home (the fake's, test hooks) makes the open build its guard after the record: it fails there.
    const parent = { PATH: process.env.PATH ?? "/usr/bin:/bin", HOME: join(tmp, "home"), LANG: "C.UTF-8", FIN_FAKE_HOME: join(tmp, "home", ".fake") };
    const agentDenyEntries = (() => {
      seen.push(readMarkers(dir));
      throw new Error("no deny list");
    }) as unknown as NonNullable<SessionSandboxDeps["agentDenyEntries"]>;
    await expect(openBox({ parent, agentDenyEntries })).rejects.toThrow();
    expect(seen).toHaveLength(1);
    expect(seen[0]).toHaveLength(1);
    expect(existsSync(fileIn(dir))).toBe(false);
  });

  test("a full file's oldest marker is evicted and logged, the open goes on", async () => {
    const dir = sessionDir();
    const all = Array.from({ length: MAX_MARKERS }, marker);
    for (const m of all) recordMarker(dir, m);
    const log: string[] = [];
    const { box, close } = await openBox({ log: (l) => void log.push(l) });
    try {
      expect(readMarkers(dir)).toEqual([...all.slice(1), box.env[SCOPE_ENV]]);
      expect(log).toEqual([`sandbox: ${SESSION_ID} held ${MAX_MARKERS} sandbox markers; the oldest was dropped unswept`]);
    } finally {
      await close();
    }
    expect(readMarkers(dir)).toEqual(all.slice(1));
  });
});

describe("a crashed host box", () => {
  test("whose sweep did not finish keeps its directory and markers for the next start", async () => {
    const agents = join(tmp, "data", "agents");
    const { id, dirs } = await ensureHostDirs(agents, {});
    const m = marker();
    recordMarker(dirs.dir, m);
    const s = spy(() => "incomplete:deadline");
    await sweepHostSandboxes(join(tmp, "data"), { hostRoot: tmp, sweep: s.sweep });
    expect(s.asked).toEqual([m]);
    expect(readMarkers(join(agents, id))).toEqual([m]);
    const done = spy(() => "none");
    await sweepHostSandboxes(join(tmp, "data"), { hostRoot: tmp, sweep: done.sweep });
    expect(done.asked).toEqual([m]);
    expect(existsSync(join(agents, id))).toBe(false);
  });

  test.runIf(process.platform !== "win32")("a link at a host directory's name is removed, never followed", async () => {
    const agents = join(tmp, "data", "agents");
    mkdirSync(agents, { recursive: true, mode: 0o700 });
    const elsewhere = join(tmp, "elsewhere");
    mkdirSync(elsewhere, { mode: 0o700 });
    const m = marker();
    recordMarker(elsewhere, m);
    const id = "host-01H0000000000000000000000A";
    symlinkSync(elsewhere, join(agents, id));
    const s = spy(() => "none");
    await sweepHostSandboxes(join(tmp, "data"), { hostRoot: tmp, sweep: s.sweep });
    expect(s.asked).toEqual([]);
    expect(existsSync(join(agents, id))).toBe(false);
    expect(readMarkers(elsewhere)).toEqual([m]);
  });
});

describe.runIf(SWEEPS)("crash recovery sweeps what a crashed sandbox left", () => {
  test("a marked escapee survives the crash and is swept by the next boot, before anything resumes", async () => {
    const { box, close } = await openBox();
    // Closed only after the test (its own close sweep then finds nothing).
    onTestFinished(close);
    const m = box.env[SCOPE_ENV]!;
    const hit = await escapee(box);
    // A process with a marker no directory records is left alone.
    const other = await escapee(marker());
    // The crash: the scope never closes, so no sweep ran; the escapee lives on.
    await wait(100);
    expect(alive(hit.pid, hit.start)).toBe(true);
    const control = openControlStore(join(tmp, "data"), { serverId: "sid", checkpoint: false });
    onTestFinished(() => control.close());
    const clock = manualClock(Date.now());
    const store = new AgentStore(control, join(tmp, "data"), clock, systemIds(clock));
    const h = makeRuntime({ store, control }, FakeAdapter([{ name: "idle", turns: [] }]), { clock });
    onTestFinished(() => h.runtime.close());
    await h.runtime.boot();
    // By the time the boot is done (before the transports listen), the marker is swept and gone.
    expect((await scanMarked(m)).hits).toEqual([]);
    expect(readMarkers(join(tmp, "data", "agents", SESSION_ID))).toBeUndefined();
    for (let n = 0; n < 250 && alive(hit.pid, hit.start); n++) await wait(20);
    expect(alive(hit.pid, hit.start)).toBe(false);
    expect(alive(other.pid, other.start)).toBe(true);
  });

  test("a crashed host box's escapee is swept before its directory goes", async () => {
    const agents = join(tmp, "data", "agents");
    const { id, dirs } = await ensureHostDirs(agents, {});
    const m = marker();
    recordMarker(dirs.dir, m);
    const hit = await escapee(m);
    await sweepHostSandboxes(join(tmp, "data"), { hostRoot: tmp });
    expect(existsSync(join(agents, id))).toBe(false);
    for (let n = 0; n < 250 && alive(hit.pid, hit.start); n++) await wait(20);
    expect(alive(hit.pid, hit.start)).toBe(false);
  });
});
