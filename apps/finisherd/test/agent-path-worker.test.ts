// The path worker (#288, `path-worker.ts`; spec agent §8.6.4): the CLI-home guard, its
// `inventoryWritable` folder and the plan/Q3a write check run in a worker thread with a deadline,
// failing closed, so a path that never answers cannot block finisherd's event loop. A mount that
// does not answer is a FIFO here: opening it for reading blocks in the kernel until a writer comes
// (`support/path-worker-fifo.ts`, the real job behind that one blocking step).
import { execFileSync, spawn } from "node:child_process";
import { closeSync, constants, mkdirSync, mkdtempSync, openSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { linkOrSkip } from "./support/link-or-skip.ts";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { type CliHomeRule, cliHomeRule } from "../src/agent/cli-home-rule.ts";
import { hostEnv } from "../src/agent/cli-paths.ts";
import { GUARD_DEADLINE_MS, PathWorker, STUCK_MAX } from "../src/agent/path-worker.ts";
import { type ProviderRequest, providerPermissions } from "../src/agent/permissions.ts";
import type { RuleSource } from "../src/agent/rules.ts";

const HOST = process.platform;
const FIFO_ENTRY = new URL("./support/path-worker-fifo.ts", import.meta.url);
const allowAll: Rule = { id: "r1", effect: "allow", command: "tool:*", layer: "local", source: "test", createdAt: 0 };
const source: RuleSource = { layers: () => ({ rules: [allowAll], projects: new Map() }) };
const session = { id: "S1", projectId: "P1", mode: "auto", role: "editor", provider: "claudeCode" } as unknown as Session;

let tmp: string;
let home: string;
let ws: string;
let fifos: string[];
let clients: PathWorker[];
beforeEach(() => {
  tmp = realpathSync(mkdtempSync(join(tmpdir(), "agent-path-worker-")));
  home = join(tmp, "home");
  ws = join(tmp, "P", "workspace", "S1");
  mkdirSync(join(home, ".claude", "skills"), { recursive: true });
  mkdirSync(ws, { recursive: true });
  writeFileSync(join(ws, "a.txt"), "a");
  fifos = [];
  clients = [];
});
afterEach(async () => {
  // Every stuck worker is let go (its FIFO gets a writer) and waited for, so none outlives the test.
  const deadline = Date.now() + 10_000;
  while (clients.some((c) => c.stuck > 0) && Date.now() < deadline) {
    for (const f of fifos) release(f);
    await new Promise((r) => setTimeout(r, 20));
  }
  expect(clients.map((c) => c.stuck)).toEqual(clients.map(() => 0));
  rmSync(tmp, { recursive: true, force: true });
});

/** A FIFO that blocks whoever opens it for reading. */
function fifo(name = `fifo-${fifos.length}`): string {
  const p = join(tmp, name);
  execFileSync("mkfifo", [p]);
  fifos.push(p);
  return p;
}
/** Lets the readers blocked on `f` go (a writer opens it); false while none waits yet. */
function release(f: string): boolean {
  try {
    closeSync(openSync(f, constants.O_WRONLY | constants.O_NONBLOCK));
    return true;
  } catch {
    return false;
  }
}
const client = (o: ConstructorParameters<typeof PathWorker>[0] = {}) => {
  const c = new PathWorker({ entry: FIFO_ENTRY, ...o });
  clients.push(c);
  return c;
};
async function rule(): Promise<CliHomeRule> {
  return cliHomeRule((await resolveCliHome("claudeCode", HOST, { HOME: home, USERPROFILE: home }))!, ws, HOST);
}
const read = (r: CliHomeRule, input: Record<string, unknown>): ProviderRequest => ({ tool: "Read", input, cliHome: r, workspace: { real: ws, given: ws } });
const blocked = (r: CliHomeRule, f: string) => read(r, { file_path: join(ws, "a.txt"), block: f });
const ordinary = (r: CliHomeRule) => read(r, { file_path: join(ws, "a.txt") });
const until = async (ok: () => boolean) => {
  const end = Date.now() + 10_000;
  while (!ok() && Date.now() < end) await new Promise((r) => setTimeout(r, 10));
  expect(ok()).toBe(true);
};

describe.skipIf(HOST === "win32")("the path worker (#288)", () => {
  test("a guard job past its deadline denies cliHome.unresolvable and the loop keeps turning", async () => {
    const r = await rule();
    const paths = client();
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    let ticks = 0;
    const tick = setInterval(() => ticks++, 10);
    const t0 = Date.now();
    try {
      const e = await Effect.runPromise(perms.explain(session, blocked(r, fifo())));
      expect(e).toMatchObject({ decision: "deny", reason: "cliHome", rule: "cliHome.unresolvable", layer: "managed" });
      expect(Date.now() - t0).toBeGreaterThanOrEqual(GUARD_DEADLINE_MS - 20);
    } finally {
      clearInterval(tick);
    }
    // The main thread's timers kept firing while the worker sat in `open`.
    expect(ticks).toBeGreaterThan(GUARD_DEADLINE_MS / 10 / 4);
    expect(paths.stuck).toBe(1);
  });

  test("a stuck worker is replaced; the next decision is answered", async () => {
    const r = await rule();
    const paths = client({ deadlineMs: 150 });
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    expect(await Effect.runPromise(perms.explain(session, blocked(r, fifo())))).toMatchObject({ decision: "deny", rule: "cliHome.unresolvable" });
    expect(paths.stuck).toBe(1);
    // A fresh worker answers the next request, which the guard allows.
    expect(await Effect.runPromise(perms.explain(session, ordinary(r)))).toMatchObject({ decision: "allow", reason: "sandbox" });
    // And a request into the home is still judged by it, not by the deadline.
    expect(await Effect.runPromise(perms.explain(session, read(r, { file_path: join(home, ".claude", "settings.json") })))).toMatchObject({ decision: "deny", rule: "cliHome" });
    expect(paths.stuck).toBe(1);
  });

  test("at the stuck cap every guarded request denies at once", async () => {
    const r = await rule();
    const deadlineMs = 150;
    const paths = client({ deadlineMs });
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    const each = Array.from({ length: STUCK_MAX }, () => fifo());
    for (const f of each) expect(await Effect.runPromise(perms.explain(session, blocked(r, f)))).toMatchObject({ rule: "cliHome.unresolvable" });
    expect(paths.stuck).toBe(STUCK_MAX);
    // No worker is asked: denied before any deadline could pass, a write check's request too.
    const t0 = Date.now();
    expect(await Effect.runPromise(perms.explain(session, ordinary(r)))).toMatchObject({ decision: "deny", rule: "cliHome.unresolvable" });
    const plan = { ...session, mode: "plan" } as Session;
    expect(await Effect.runPromise(perms.explain(plan, { tool: "Write", input: { file_path: join(ws, "b.txt") }, workspace: { real: ws, given: ws } }))).toMatchObject({ decision: "deny", reason: "mode" });
    expect(Date.now() - t0).toBeLessThan(deadlineMs);
    // Once one of them exits, requests are answered again.
    await until(() => release(each[0]!));
    await until(() => paths.stuck === STUCK_MAX - 1);
    expect(await Effect.runPromise(perms.explain(session, ordinary(r)))).toMatchObject({ decision: "allow" });
  });

  test("inventoryWritable names its folder through the worker", async () => {
    const backing = join(ws, "store");
    mkdirSync(backing);
    linkOrSkip(backing, join(home, ".claude", "unknown-folder"), true);
    writeFileSync(join(home, ".claude", "skills", "ordinary"), "x");
    // The roots as given (`writableNow` resolves nothing on the main thread): the worker spells them.
    const r = { ...(await rule()), writableNow: () => [ws] };
    const paths = new PathWorker();
    clients.push(paths);
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: HOST, paths });
    const e = await Effect.runPromise(perms.explain(session, read(r, { file_path: join(home, ".claude", "skills", "ordinary") })));
    expect(e).toMatchObject({ decision: "deny", reason: "cliHome", rule: "cliHome.inventoryWritable" });
    expect(e.folder).toContain("unknown-folder");
    // A list that cannot be enumerated in full refuses, naming no folder (before: the same).
    const failing = { ...r, writableNow: () => { throw new Error("workspaceUnlisted"); } };
    const f = await Effect.runPromise(perms.explain(session, read(failing, { file_path: join(home, ".claude", "skills", "ordinary") })));
    expect(f).toMatchObject({ decision: "deny", rule: "cliHome.incomplete" });
    expect(f.folder).toBeUndefined();
  });

  test("an injected PathEnv runs in-process", async () => {
    const r = await rule();
    // An entry that cannot load: any job sent to a thread would be denied.
    const paths = client({ entry: new URL("./support/no-such-path-worker.ts", import.meta.url) });
    const perms = providerPermissions({ rules: source, dirOf: () => undefined, platform: hostEnv(), paths });
    expect(await Effect.runPromise(perms.explain(session, ordinary(r)))).toMatchObject({ decision: "allow", reason: "sandbox" });
    expect(await Effect.runPromise(perms.explain(session, read(r, { file_path: join(home, ".claude", "settings.json") })))).toMatchObject({ decision: "deny", rule: "cliHome" });
  });

  test("a process holding a stuck worker exits", async () => {
    const f = fifo();
    // A child that asks one job (blocked on the FIFO, or not) and then has nothing left to do.
    const child = async (block: boolean) => {
      const file = join(tmp, `child-${block}.mjs`);
      const input = { file_path: "a.txt", ...(block ? { block: f } : {}) };
      writeFileSync(
        file,
        [
          `import { PathWorker } from ${JSON.stringify(new URL("../src/agent/path-worker.ts", import.meta.url).href)};`,
          `const w = new PathWorker({ entry: new URL(${JSON.stringify(FIFO_ENTRY.href)}), deadlineMs: 100 });`,
          `const rule = { home: ${JSON.stringify(home)}, roots: [], prefixes: [], read: [], write: [], credentials: [], credentialDirs: [] };`,
          `const a = await w.run({ workspace: ${JSON.stringify(ws)}, platform: process.platform, guard: { rule, tool: "Read", input: ${JSON.stringify(input)} } });`,
          `process.stdout.write(JSON.stringify({ answer: a, stuck: w.stuck }));`,
          `process.exitCode = 3;`,
        ].join("\n"),
      );
      const p = spawn(process.execPath, [file], { stdio: ["ignore", "pipe", "pipe"] });
      let out = "";
      let err = "";
      p.stdout.on("data", (d: Buffer) => (out += d.toString()));
      p.stderr.on("data", (d: Buffer) => (err += d.toString()));
      const ended = await new Promise<{ code: number | null; signal: NodeJS.Signals | null } | "hung">((resolve) => {
        const t = setTimeout(() => resolve("hung"), 15_000);
        p.once("exit", (code, signal) => {
          clearTimeout(t);
          resolve({ code, signal });
        });
      });
      if (ended === "hung") p.kill("SIGKILL");
      expect(ended, err).not.toBe("hung");
      return { ended, answer: JSON.parse(out) as unknown, err };
    };
    // An idle worker never holds the process: it exits with its own code.
    expect(await child(false)).toMatchObject({ ended: { code: 3, signal: null }, answer: { answer: { verdict: false }, stuck: 0 } });
    // Node joins every worker thread at exit, so a stuck one would hold the process forever: it
    // ends by SIGKILL instead, and says why.
    const stuck = await child(true);
    expect(stuck.answer).toEqual({ answer: { verdict: "unresolvable", inside: false }, stuck: 1 });
    expect(stuck.ended).toEqual({ code: null, signal: "SIGKILL" });
    expect(stuck.err).toContain("stuck");
  }, 45_000);
});
