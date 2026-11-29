// The driver when the server refuses `agent.session.start` (plan 7H Decision 10, Tasks 9 and 10):
// a provider's refusal is the key's `infra` result with that code, retried once, and the guard's
// stop rules see it as a session (it was counted before the start); any other refusal ends the
// run. The eval server and the project setup are stubbed here: only the driver's and the guard's
// own logic runs (`drive.test.ts` and `harness/claude-code.test.ts` drive a real server).
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { drive, type Harness, type RunGuard } from "./drive.ts";
import type { EvalTask } from "./generated/eval-types.ts";
import { capsOf, SubscriptionGuard } from "./guard.ts";
import { readLedger } from "./ledger.ts";
import { readResults } from "./results.ts";
import { evalAccountKey } from "./account-key.ts";
import { runDirOf, startServer } from "./server.ts";

/** What `agent.session.start` answers: the refusal's code, or a session; and how `agent.providers` reports the CLI's sign-in (`null`: the call fails). */
const server = vi.hoisted(() => ({ refuse: undefined as string | undefined, starts: 0, authMethod: "claude.ai" as string | null, dieOnStart: false, providers: [] as unknown[] }));

vi.mock("./server.ts", async (actual) => {
  const real = await actual<typeof import("./server.ts")>();
  const fake = (dataDir: string) => {
    const s = { serverData: dataDir, info: { pid: 1, socket: "", wsPort: 0 }, dataDir, pid: 1, exited: new Promise(() => {}), died: false, dead: () => s.died, attached: false };
    return s;
  };
  return {
    ...real,
    armNoChildren: vi.fn(),
    startServer: vi.fn(async (o: { dataDir: string }) => fake(o.dataDir)),
    attachServer: vi.fn(async () => undefined),
    stopServer: vi.fn(async () => {}),
    consoleCall: vi.fn(async (s: { died: boolean }, tag: string, payload: unknown) => {
      if (tag === "agent.session.list") return { sessions: [] };
      if (tag === "agent.providers") {
        server.providers.push(payload);
        if (server.authMethod === null) throw new Error(`agent.providers failed: ${JSON.stringify({ _tag: "Failure", cause: { _tag: "Fail", failure: { code: "INTERNAL", message: "x" } } })}`);
        return { providers: [{ harness: "claudeCode", detected: true, signedIn: true, authMethod: server.authMethod }] };
      }
      if (tag === "agent.session.start") {
        server.starts++;
        if (server.dieOnStart) {
          s.died = true;
          throw new Error("agent.session.start failed: the server exited");
        }
        // As `consoleRpc` throws a refused call: the call's exit, as JSON, in the message.
        if (server.refuse !== undefined) throw new Error(`agent.session.start failed: ${JSON.stringify({ _tag: "Failure", cause: { _tag: "Fail", failure: { code: server.refuse, message: "refused" } } })}`);
      }
      throw new Error(`unexpected call ${tag}`);
    }),
  };
});

vi.mock("./setup.ts", async (actual) => {
  const real = await actual<typeof import("./setup.ts")>();
  return {
    ...real,
    taskFixtures: vi.fn(() => []),
    makeProject: vi.fn(async () => ({ projectId: "p1", tag: undefined })),
    runSetup: vi.fn(async () => ({ snapshot: {} })),
    buildReplays: vi.fn(async () => undefined),
  };
});

const task = (id: string): EvalTask => ({
  v: 1,
  id,
  kind: "structure",
  title: id,
  catches: "a start the server refuses",
  brief: "Add a timeline.",
  fixtures: [],
  mode: "draft",
  role: "editor",
  budget: {},
  setup: [],
  checks: [{ id: "c", required: true, pred: { type: "itemCount", kind: "clip", track: "t1", op: "eq", n: 0 } }],
  oracle: [],
});
const A = task("start-a");
const B = task("start-b");

/** A CLI harness as `claudeCodeHarness` makes one, minus its server settings. */
const CLAUDE: Harness = { cli: "claude", variant: "claudeCode:default", harness: "claudeCode", startFields: () => ({ harness: "claudeCode", model: "default" }) };

let root: string;
beforeEach(() => {
  root = mkdtempSync(join(tmpdir(), "fe-start-"));
  mkdirSync(join(root, "archive"));
  server.refuse = undefined;
  server.starts = 0;
  server.authMethod = "claude.ai";
  server.dieOnStart = false;
  server.providers = [];
});
afterEach(() => rmSync(root, { recursive: true, force: true }));

async function runOf(tasks: readonly EvalTask[], guard?: (runDir: string) => RunGuard) {
  const runDir = runDirOf(root, "2026-11-22", "r");
  mkdirSync(runDir, { recursive: true });
  const g = guard?.(runDir);
  const r = await drive({ root, runId: "r", runDir, tasks: tasks.map((t) => ({ task: t, dir: join(root, t.id) })), harnesses: [CLAUDE], fin: "fin", finEval: "fin-eval", ...(g ? { guard: g } : {}) });
  return { ...r, runDir };
}

const subscriptionGuard = (runDir: string) => new SubscriptionGuard({ ledgerDir: join(root, "archive", "evals"), runId: "r", runDir, caps: capsOf({}) }).open();

describe("the sign-in right before the start", () => {
  it.each([
    ["console", /^notSubscription \(claudeCode is signed in with console, not a plan/],
    [null, /^notSubscription \(agent\.providers failed \(INTERNAL\)\)$/],
  ])("a CLI whose sign-in reads %s on the run's server starts nothing and counts nothing; the read is fresh (#474)", async (authMethod, reason) => {
    server.authMethod = authMethod;
    let guard: SubscriptionGuard | undefined;
    const r = await runOf([A, B], (d) => (guard = subscriptionGuard(d)));
    guard!.close();
    expect(server.starts).toBe(0);
    expect(r.results).toEqual([]);
    expect(guard!.stopped.get("claude")).toMatch(reason);
    // Not detection's 30 s cache: a switch to a key just before the start is seen.
    expect(server.providers).toEqual([{ fresh: true }]);
    expect(readLedger(join(root, "archive", "evals")).sessions).toEqual([]);
  });
});

describe("the run's server", () => {
  it("run_server_account_key: the run's server is seeded with the ledger's account key, the preflight's too (#831)", async () => {
    server.authMethod = "console"; // the guard stops the CLI before a start: only the server matters here
    let guard: SubscriptionGuard | undefined;
    await runOf([A], (d) => (guard = subscriptionGuard(d)));
    guard!.close();
    const o = vi.mocked(startServer).mock.calls.at(-1)![0];
    expect(o.accountKey).toBe(evalAccountKey(join(root, "archive", "evals")));
  });
});

describe("a start the server refuses", () => {
  it("start_refused_is_infra: PROVIDER_AUTH at start is infra with that code, and the CLI stops as a signed-out session does", async () => {
    server.refuse = "PROVIDER_AUTH";
    let guard: SubscriptionGuard | undefined;
    const r = await runOf([A, B], (d) => (guard = subscriptionGuard(d)));
    guard!.close();
    expect(r.results.map((e) => [e.key, e.score.status, e.score.process.stopReason])).toEqual([["claude:start-a:1", "infra", "PROVIDER_AUTH"]]);
    expect(r.results[0]!.record?.session).toMatchObject({ harness: "claudeCode", statusReason: "PROVIDER_AUTH" });
    expect(guard!.stopped).toEqual(new Map([["claude", "firstSessionInfra"]]));
    expect(r.stopped).toBeUndefined(); // the CLI stopped, not the run
    expect(server.starts).toBe(1); // no retry, no second task
    expect(readLedger(join(root, "archive", "evals")).sessions.map((s) => s.key)).toEqual(["claude:start-a:1"]);
    // A resume's guard counts the refused start among the CLI's sessions too.
    const again = new SubscriptionGuard({ ledgerDir: join(root, "archive", "evals"), runId: "r2", runDir: r.runDir, caps: capsOf({}), history: readResults(join(r.runDir, "runs.jsonl")) }).open();
    try {
      expect(again.stopped).toEqual(new Map([["claude", "firstSessionInfra"]]));
    } finally {
      again.close();
    }
  });

  it.each(["MODEL_UNKNOWN", "PROVIDER_ACCOUNT_CHANGED", "PROVIDER_UNAVAILABLE"])("start_refused_is_infra: %s at start is infra, retried once, and the run goes on", async (code) => {
    server.refuse = code;
    const r = await runOf([A, B]);
    expect(r.results.map((e) => [e.key, e.score.status, e.score.process.stopReason])).toEqual([
      ["claude:start-a:1", "infra", code],
      ["claude:start-a:2", "infra", code],
      ["claude:start-b:1", "infra", code],
      ["claude:start-b:2", "infra", code],
    ]);
    expect(server.starts).toBe(4);
  });

  it("start_refused_is_infra: a plan limit at start (PROVIDER_RATE_LIMITED) is infra and stops the CLI with planLimit", async () => {
    server.refuse = "PROVIDER_RATE_LIMITED";
    let guard: SubscriptionGuard | undefined;
    const r = await runOf([A, B], (d) => (guard = subscriptionGuard(d)));
    guard!.close();
    expect(r.results.map((e) => [e.key, e.score.status, e.score.process.planLimit])).toEqual([["claude:start-a:1", "infra", true]]);
    expect(guard!.stopped).toEqual(new Map([["claude", "planLimit"]]));
  });

  it("start_refused_is_infra: a refusal that is the task's (INVALID_REQUEST) is not infra: it ends the run", async () => {
    server.refuse = "INVALID_REQUEST";
    await expect(runOf([A, B])).rejects.toThrow(/INVALID_REQUEST/);
    expect(readResults(join(runDirOf(root, "2026-11-22", "r"), "runs.jsonl"))).toEqual([]);
  });
});

describe("a server that dies during the start", () => {
  it("start_crash_reaches_after_session: SERVER_CRASHED during agent.session.start passes the guard's afterSession (it counted the start), so the first session's infra stops the CLI", async () => {
    server.dieOnStart = true;
    let guard: SubscriptionGuard | undefined;
    const r = await runOf([A, B], (d) => (guard = subscriptionGuard(d)));
    guard!.close();
    expect(r.results.map((e) => [e.key, e.score.status, e.score.process.stopReason])).toEqual([["claude:start-a:1", "infra", "SERVER_CRASHED"]]);
    expect(guard!.stopped).toEqual(new Map([["claude", "firstSessionInfra"]]));
    expect(server.starts).toBe(1);
    expect(readLedger(join(root, "archive", "evals")).sessions.map((s) => s.key)).toEqual(["claude:start-a:1"]);
  });
});
