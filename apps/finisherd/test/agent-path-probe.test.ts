// The request-path probes off the event loop (#289 F2, `path-probe.ts` module docs): at most
// `PROBE_STUCK_MAX` run at once per file system, a call's own included, the rest waiting for a
// slot; each keeps its deadline, a shared probe's late answer counts for no request, and once
// that many are stuck no new probe is asked.
import type { Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import type { CliHomeRule } from "../src/agent/cli-home.ts";
import type { PathEnv } from "../src/agent/cli-paths.ts";
import { providerPermissions } from "../src/agent/permissions.ts";
import { answered, PROBE_STUCK_MAX, PROBE_WAIT_MS, useProbeClock } from "../src/agent/path-probe.ts";
import { flush, manualProbeClock } from "./support/probe-clock.ts";
import { virtualFs } from "./support/virtual-fs.ts";

/**
 * A file system whose asynchronous `realpath` under `/hung` waits until `release(path)` (or
 * `release()` for all), and answers at once elsewhere, counting the calls.
 */
function hungMount() {
  const base = virtualFs("linux", { "/ok/a": "file", "/hung/x": "file", "/m/p": "file", "/m/q": "file" });
  const calls = { realpath: [] as string[], inFlight: 0, maxInFlight: 0 };
  const waiting = new Map<string, () => void>();
  const released = new Set<string>();
  const env: PathEnv = {
    ...base,
    realpathAsync: (p) => {
      calls.realpath.push(p);
      if (!(p.startsWith("/hung/") || p.startsWith("/m/")) || released.has(p)) return Promise.resolve().then(() => base.realpath(p));
      calls.inFlight++;
      calls.maxInFlight = Math.max(calls.maxInFlight, calls.inFlight);
      return new Promise<string>((done) =>
        waiting.set(p, () => {
          calls.inFlight--;
          done(p);
        }),
      );
    },
    lstatAsync: (p) => Promise.resolve().then(() => base.lstat(p)),
  };
  const release = (p?: string) => {
    for (const [k, go] of [...waiting]) {
      if (p !== undefined && k !== p) continue;
      waiting.delete(k);
      go();
    }
    if (p !== undefined) released.add(p);
  };
  return { env, calls, release };
}

/** The value `p` has settled to so far (undefined while it is pending). */
function watch<T>(p: Promise<T>): () => T | undefined {
  let v: T | undefined;
  void p.then((x) => (v = x));
  return () => v;
}

describe("probes in flight are capped (#289 F2, controlled clock)", () => {
  let advance: (ms: number) => Promise<void>;
  let restore: () => void;
  beforeEach(() => {
    const m = manualProbeClock();
    advance = m.advance;
    restore = useProbeClock(m.clock);
  });
  afterEach(() => restore());

  test("PROBE_STUCK_MAX is 2, below libuv's pool of 4", () => {
    expect(PROBE_STUCK_MAX).toBe(2);
  });

  test("one request on a hung mount starts at most PROBE_STUCK_MAX probes", async () => {
    const { env, calls, release } = hungMount();
    const paths = Array.from({ length: 33 }, (_, i) => `/hung/f${i}`);
    const result = watch(answered(paths, env));
    await advance(PROBE_WAIT_MS - 1);
    expect(result()).toBeUndefined();
    await advance(1);
    expect(result()).toBe(false);
    expect(calls.realpath.length).toBe(PROBE_STUCK_MAX);
    expect(calls.maxInFlight).toBe(PROBE_STUCK_MAX);
    // The mount comes back: the slots free, and the probes that waited past their deadline never start.
    release();
    await flush();
    expect(calls.realpath.length).toBe(PROBE_STUCK_MAX);
    expect(calls.inFlight).toBe(0);
    // A later request probes afresh.
    expect(await answered(["/ok/a"], env)).toBe(true);
  });

  test("a request probe past its wait: the card names the request's text, never lifted, and the decision says it was late (macOS run, harness-ask)", async () => {
    const { env, release } = hungMount();
    const S = { id: "S1", projectId: "P1", mode: "draft", role: "editor", harness: "codex" } as unknown as Session;
    const text = "/hung/l/../x";
    const remembered: Rule = { id: "rem", effect: "allow", command: `tool:Read(${text})`, layer: "local", source: "approval:A", createdAt: 0 };
    const bare: Rule = { id: "bare", effect: "ask", command: "tool:Read", layer: "local", source: "test", createdAt: 0 };
    const rules = { layers: () => ({ rules: [bare, remembered], projects: new Map(), lifts: { remembered: new Map([[remembered, { projectId: "P1" }]]), projectIds: ["P1"] } }) };
    const decided = watch(Effect.runPromise(providerPermissions({ rules, dirOf: () => "/ok", home: "/ok/home", platform: env }).explain(S, { tool: "Read", input: { file_path: text } })));
    // Its probes asked, then their wait passes with the mount still hung.
    for (let i = 0; i < 5; i++) await flush();
    await advance(PROBE_WAIT_MS);
    for (let i = 0; i < 5 && decided() === undefined; i++) await flush();
    // The established fail-closed fallback (`path-rules.ts` "Fail closed"): the text, no remember,
    // no lift by a remembered allow of that text; `late` says why (a decision taken again refuses it).
    expect(decided()).toMatchObject({ decision: "ask", rule: "bare", command: `tool:Read(${text})`, remember: false, late: { what: "path" } });
    release();
    await flush();
  });

  test("once PROBE_STUCK_MAX probes are stuck, a new probe fails at once and is never started", async () => {
    const { env, calls, release } = hungMount();
    const first = answered(["/hung/a", "/hung/b"], env);
    await advance(PROBE_WAIT_MS);
    expect(await first).toBe(false);
    // No time passes: it fails without waiting.
    expect(await answered(["/ok/a"], env)).toBe(false);
    expect(calls.realpath).toEqual(["/hung/a", "/hung/b"]);
    release();
    await flush();
    expect(await answered(["/ok/a"], env)).toBe(true);
  });

  test("probes waiting for a slot run as slots free: many paths on a live mount all answer", async () => {
    const { env, calls } = hungMount();
    const paths = Array.from({ length: 50 }, (_, i) => `/ok/f${i}`);
    expect(await answered(paths, env)).toBe(true);
    expect(new Set(calls.realpath.filter((p) => /^\/ok\/f\d+$/.test(p))).size).toBe(50);
    expect(calls.maxInFlight).toBe(0);
  });

  test("a request that joins a probe near its deadline fails at that deadline, not at its fresh probe's", async () => {
    const { env } = hungMount();
    const first = watch(answered(["/hung/a"], env));
    await advance(PROBE_WAIT_MS - 1);
    const second = watch(answered(["/hung/a", "/ok/a"], env));
    await advance(1);
    expect(first()).toBe(false);
    expect(second()).toBe(false);
  });

  test("a hung probe holds its slot: a later live path waits and fails closed at its deadline", async () => {
    const { env, calls, release } = hungMount();
    // Neither probe is stuck yet, but together they fill the pool.
    const first = watch(answered(["/hung/a", "/hung/b"], env));
    const second = watch(answered(["/ok/a"], env));
    await advance(PROBE_WAIT_MS - 1);
    expect(second()).toBeUndefined();
    await advance(1);
    expect(second()).toBe(false);
    expect(first()).toBe(false);
    expect(calls.realpath).not.toContain("/ok/a");
    release();
    await flush();
    expect(calls.realpath).not.toContain("/ok/a");
  });
});

describe("a shared probe counts only within its own deadline (#289 review, controlled clock)", () => {
  /** Runs `body` under a controlled probe clock (and `Date.now` stepped back by `rollback` ms once `step()` is called). */
  async function controlled<T>(body: (c: { advance: (ms: number) => Promise<void>; step: () => void }) => Promise<T>, rollback = 3_600_000): Promise<T> {
    const { clock, advance } = manualProbeClock();
    const restore = useProbeClock(clock);
    const real = Date.now.bind(Date);
    const spy = vi.spyOn(Date, "now");
    try {
      return await body({ advance, step: () => spy.mockImplementation(() => real() - rollback) });
    } finally {
      spy.mockRestore();
      restore();
    }
  }

  /** A asks for `/m/p` at 0 ms; B joins at 80 ms with `/m/p` and a fresh `/m/q` (answered at once); `/m/p` answers at `at` ms. */
  const run = (at: number, step = false) =>
    controlled(async (c) => {
      const { env, release } = hungMount();
      const a = answered(["/m/p"], env);
      await c.advance(80);
      if (step) c.step();
      const b = answered(["/m/p", "/m/q"], env);
      release("/m/q");
      let aIs: boolean | undefined;
      let bIs: boolean | undefined;
      void a.then((v) => (aIs = v));
      void b.then((v) => (bIs = v));
      await c.advance(at - 80);
      release("/m/p");
      // Settled before B's own timer (180 ms) could decide.
      await c.advance(1);
      return { a: aIs, b: bIs };
    });

  test("answered at 120 ms, after A timed out at 100 ms: false for B too", async () => {
    expect(await run(120)).toEqual({ a: false, b: false });
  });

  test("answered at 90 ms: true for both", async () => {
    expect(await run(90)).toEqual({ a: true, b: true });
  });

  test("a rollback of Date.now changes no outcome", async () => {
    expect(await run(120, true)).toEqual({ a: false, b: false });
    expect(await run(90, true)).toEqual({ a: true, b: true });
    // A timed out; the wall clock steps back an hour; B asks for the same probe: still expired.
    expect(
      await controlled(async (c) => {
        const { env, release } = hungMount();
        const a = answered(["/m/p"], env);
        await c.advance(PROBE_WAIT_MS);
        const aIs = await a;
        c.step();
        await c.advance(10);
        const b = answered(["/m/p"], env);
        release("/m/p");
        await c.advance(1);
        const bIs = await b;
        // Once it answered, a fresh ask probes afresh.
        const fresh = answered(["/m/p"], env);
        await c.advance(1);
        return { a: aIs, b: bIs, fresh: await fresh };
      }),
    ).toEqual({ a: false, b: false, fresh: true });
  });
});

describe("a timer that wakes early never fails a probe before its deadline (#289 re-check)", () => {
  test("a probe answering at 99.5 ms after a 99.1 ms wake still counts", async () => {
    const { clock, advance } = manualProbeClock(0, 0.9);
    const restore = useProbeClock(clock);
    try {
      const { env, release } = hungMount();
      const result = watch(answered(["/m/p"], env));
      // The timer wakes at 99.1 ms: the deadline is still ahead, so it waits on.
      await advance(99.1);
      expect(result()).toBeUndefined();
      await advance(0.4);
      release("/m/p");
      await advance(0);
      expect(result()).toBe(true);
    } finally {
      restore();
    }
  });

  test("woken early and still unanswered, it fails at its deadline", async () => {
    const { clock, advance } = manualProbeClock(0, 0.9);
    const restore = useProbeClock(clock);
    try {
      const { env } = hungMount();
      const late = watch(answered(["/m/p"], env));
      await advance(PROBE_WAIT_MS - 1);
      expect(late()).toBeUndefined();
      await advance(1);
      expect(late()).toBe(false);
    } finally {
      restore();
    }
  });
});

describe("what spell refuses unread is never probed (#289 nit)", () => {
  const session = { id: "S1", projectId: "P1", mode: "draft", role: "editor", provider: "openrouter" } as unknown as Session;
  const deny: Rule = { id: "d", effect: "deny", command: "tool:Read(/elsewhere/*)", layer: "local", source: "test", createdAt: 0 };
  /** `env` with its asynchronous calls recorded. */
  const spied = (base: PathEnv) => {
    const asked: string[] = [];
    const env: PathEnv = {
      ...base,
      realpathAsync: async (p) => (asked.push(p), base.realpath(p)),
      lstatAsync: async (p) => (asked.push(p), base.lstat(p)),
    };
    return { env, asked };
  };
  const decide = (env: PathEnv, dir: string, home: string, file_path: string) =>
    Effect.runPromise(providerPermissions({ rules: { layers: () => ({ rules: [deny], projects: new Map() }) }, dirOf: () => dir, home, platform: env }).decideProviderRequest(session, { tool: "Read", input: { file_path } }));

  test("`~user/` is not probed, and still fails closed", async () => {
    const { env, asked } = spied(virtualFs("linux", { "/p/workspace/S1/a": "file", "/h/x": "file" }));
    expect(await decide(env, "/p", "/h", "~root/.ssh/id")).toBe("deny");
    expect(asked.filter((p) => p.includes("~root"))).toEqual([]);
  });

  test("Windows' drive-relative `C:foo` is not probed, and still fails closed", async () => {
    const { env, asked } = spied(virtualFs("win32", { "C:\\p\\workspace\\S1\\a": "file", "C:\\h\\x": "file" }));
    expect(await decide(env, "C:\\p", "C:\\h", "C:foo")).toBe("deny");
    expect(asked.filter((p) => /foo/i.test(p))).toEqual([]);
  });
});

describe("a deny a check gives on its own is never late (#676 review)", () => {
  test.each([
    ["the CLI-home guard's unknown workspace", "Read", "draft", { decision: "deny", reason: "cliHome", rule: "cliHome.unresolvable" }],
    ["plan mode's write check with no workspace", "Write", "plan", { decision: "deny", reason: "mode" }],
  ] as const)("an ask rule on a hung mount, then a deny %s gives on its own: never reported late", async (_what, tool, mode, deny) => {
    const { env, release } = hungMount();
    const S = { id: "S1", projectId: "P1", mode, role: "editor", harness: "codex" } as unknown as Session;
    // An ask rule whose folder never answers (`markLate`), on a call outside it.
    const text = "/ok/a";
    const hung: Rule = { id: "hung", effect: "ask", command: `tool:${tool}(/hung/*)`, layer: "local", source: "test", createdAt: 0 };
    const rules = { layers: () => ({ rules: [hung], projects: new Map(), lifts: { remembered: new Map(), projectIds: ["P1"] } }) };
    // The project folder resolves before the path rules' wait and is gone after it (#374).
    let n = 0;
    const dirOf = () => (n++ === 0 ? "/ok" : undefined);
    const input = tool === "Write" ? { file_path: text, content: "x" } : { file_path: text };
    const cliHome = tool === "Read" ? { cliHome: {} as CliHomeRule } : {};
    // The rule's folder waits `RESOLVE_WAIT_MS` (real time) and never answers.
    const x = await Effect.runPromise(providerPermissions({ rules, dirOf, home: "/ok/home", platform: env }).explain(S, { tool, input, ...cliHome }));
    expect(x).toMatchObject(deny);
    expect(x).not.toHaveProperty("late");
    release();
    await flush();
  });
});
