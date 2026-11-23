// The request-path probes off the event loop (#289 F2, `path-probe.ts` module docs): at most
// `PROBE_STUCK_MAX` run at once per file system, a call's own included, the rest waiting for a
// slot; each keeps its deadline, a shared probe's late answer counts for no request, and once
// that many are stuck no new probe is asked.
import type { Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { describe, expect, test, vi } from "vitest";
import type { PathEnv } from "../src/agent/cli-paths.ts";
import { providerPermissions } from "../src/agent/permissions.ts";
import { answered, PROBE_STUCK_MAX, PROBE_WAIT_MS } from "../src/agent/path-probe.ts";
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

const tick = () => new Promise((r) => setTimeout(r, 5));

describe("probes in flight are capped (#289 F2)", () => {
  test("PROBE_STUCK_MAX is 2, below libuv's pool of 4", () => {
    expect(PROBE_STUCK_MAX).toBe(2);
  });

  test("one request on a hung mount starts at most PROBE_STUCK_MAX probes", async () => {
    const { env, calls, release } = hungMount();
    const paths = Array.from({ length: 33 }, (_, i) => `/hung/f${i}`);
    const t0 = performance.now();
    expect(await answered(paths, env)).toBe(false);
    expect(performance.now() - t0).toBeLessThan(PROBE_WAIT_MS * 10);
    expect(calls.realpath.length).toBe(PROBE_STUCK_MAX);
    expect(calls.maxInFlight).toBe(PROBE_STUCK_MAX);
    // The mount comes back: the slots free, and the probes that waited past their deadline never start.
    release();
    await tick();
    expect(calls.realpath.length).toBe(PROBE_STUCK_MAX);
    expect(calls.inFlight).toBe(0);
    // A later request probes afresh.
    expect(await answered(["/ok/a"], env)).toBe(true);
  });

  test("once PROBE_STUCK_MAX probes are stuck, a new probe fails at once and is never started", async () => {
    const { env, calls, release } = hungMount();
    expect(await answered(["/hung/a", "/hung/b"], env)).toBe(false);
    const t0 = performance.now();
    expect(await answered(["/ok/a"], env)).toBe(false);
    expect(performance.now() - t0).toBeLessThan(PROBE_WAIT_MS / 2);
    expect(calls.realpath).toEqual(["/hung/a", "/hung/b"]);
    release();
    await tick();
    expect(await answered(["/ok/a"], env)).toBe(true);
  });

  test("probes waiting for a slot run as slots free: many paths on a live mount all answer", async () => {
    const { env, calls } = hungMount();
    const paths = Array.from({ length: 50 }, (_, i) => `/ok/f${i}`);
    expect(await answered(paths, env)).toBe(true);
    expect(new Set(calls.realpath.filter((p) => /^\/ok\/f\d+$/.test(p))).size).toBe(50);
    expect(calls.maxInFlight).toBe(0);
  });

  test("a hung probe holds its slot: a later live path waits and fails closed at its deadline", async () => {
    const { env, calls, release } = hungMount();
    // Neither probe is stuck yet, but together they fill the pool.
    const first = answered(["/hung/a", "/hung/b"], env);
    const t0 = performance.now();
    const second = await answered(["/ok/a"], env);
    expect(second).toBe(false);
    expect(performance.now() - t0).toBeGreaterThanOrEqual(PROBE_WAIT_MS - 5);
    expect(await first).toBe(false);
    expect(calls.realpath).not.toContain("/ok/a");
    release();
    await tick();
    expect(calls.realpath).not.toContain("/ok/a");
  });
});

describe("a shared probe counts only within its own deadline (#289 review, controlled clock)", () => {
  /** A asks for `/m/p` at 0 ms; B joins at 80 ms with `/m/p` and a fresh `/m/q` (answered at once); `/m/p` answers at `at` ms. */
  async function run(at: number) {
    vi.useFakeTimers({ now: 0, toFake: ["Date", "setTimeout", "clearTimeout"] });
    try {
      const { env, release } = hungMount();
      const a = answered(["/m/p"], env);
      await vi.advanceTimersByTimeAsync(80);
      const b = answered(["/m/p", "/m/q"], env);
      release("/m/q");
      let aIs: boolean | undefined;
      let bIs: boolean | undefined;
      void a.then((v) => (aIs = v));
      void b.then((v) => (bIs = v));
      await vi.advanceTimersByTimeAsync(at - 80);
      release("/m/p");
      // Settled before B's own timer (180 ms) could decide.
      await vi.advanceTimersByTimeAsync(1);
      return { a: aIs, b: bIs };
    } finally {
      vi.useRealTimers();
    }
  }

  test("answered at 120 ms, after A timed out at 100 ms: false for B too", async () => {
    expect(await run(120)).toEqual({ a: false, b: false });
  });

  test("answered at 90 ms: true for both", async () => {
    expect(await run(90)).toEqual({ a: true, b: true });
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
