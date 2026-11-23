// The request-path probes off the event loop (#289 F2, `path-probe.ts` module docs): at most
// `PROBE_STUCK_MAX` run at once per file system, a call's own included, the rest waiting for a
// slot; each keeps its deadline, and once that many are stuck no new probe is asked.
import type { Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import type { PathEnv } from "../src/agent/cli-paths.ts";
import { providerPermissions } from "../src/agent/permissions.ts";
import { answered, PROBE_STUCK_MAX, PROBE_WAIT_MS } from "../src/agent/path-probe.ts";
import { virtualFs } from "./support/virtual-fs.ts";

/** A file system whose asynchronous `realpath` never answers under `hung` (and answers at once elsewhere), counting the calls. */
function hungMount(hung = "/hung") {
  const base = virtualFs("linux", { "/ok/a": "file", [`${hung}/x`]: "file" });
  const calls = { realpath: [] as string[], inFlight: 0, maxInFlight: 0 };
  const env: PathEnv = {
    ...base,
    realpathAsync: (p) => {
      calls.realpath.push(p);
      if (p === hung || p.startsWith(`${hung}/`)) {
        calls.inFlight++;
        calls.maxInFlight = Math.max(calls.maxInFlight, calls.inFlight);
        return new Promise<string>(() => {});
      }
      return Promise.resolve(base.realpath(p));
    },
    lstatAsync: (p) => Promise.resolve(base.lstat(p)),
  };
  return { env, calls };
}

describe("probes in flight are capped (#289 F2)", () => {
  test("PROBE_STUCK_MAX is 2, below libuv's pool of 4", () => {
    expect(PROBE_STUCK_MAX).toBe(2);
  });

  test("one request on a hung mount starts at most PROBE_STUCK_MAX probes", async () => {
    const { env, calls } = hungMount();
    const paths = Array.from({ length: 33 }, (_, i) => `/hung/f${i}`);
    const t0 = performance.now();
    expect(await answered(paths, env)).toBe(false);
    expect(performance.now() - t0).toBeLessThan(PROBE_WAIT_MS * 10);
    expect(calls.realpath.length).toBe(PROBE_STUCK_MAX);
    expect(calls.maxInFlight).toBe(PROBE_STUCK_MAX);
    // The probes that waited past their deadline never start later.
    await new Promise((r) => setTimeout(r, 20));
    expect(calls.realpath.length).toBe(PROBE_STUCK_MAX);
  });

  test("once PROBE_STUCK_MAX probes are stuck, a new probe fails at once and is never started", async () => {
    const { env, calls } = hungMount();
    expect(await answered(["/hung/a", "/hung/b"], env)).toBe(false);
    const t0 = performance.now();
    expect(await answered(["/ok/a"], env)).toBe(false);
    expect(performance.now() - t0).toBeLessThan(PROBE_WAIT_MS / 2);
    expect(calls.realpath).toEqual(["/hung/a", "/hung/b"]);
  });

  test("probes waiting for a slot run as slots free: many paths on a live mount all answer", async () => {
    const { env, calls } = hungMount();
    const paths = Array.from({ length: 50 }, (_, i) => `/ok/f${i}`);
    expect(await answered(paths, env)).toBe(true);
    expect(new Set(calls.realpath.filter((p) => /^\/ok\/f\d+$/.test(p))).size).toBe(50);
    expect(calls.maxInFlight).toBe(0);
  });

  test("a hung probe holds its slot: a later live path waits and fails closed at its deadline", async () => {
    const { env, calls } = hungMount();
    // One stuck probe is below the stuck limit, but with the other slot it fills the pool.
    const first = answered(["/hung/a", "/hung/b"], env);
    const t0 = performance.now();
    const second = await answered(["/ok/a"], env);
    expect(second).toBe(false);
    expect(performance.now() - t0).toBeGreaterThanOrEqual(PROBE_WAIT_MS - 5);
    expect(await first).toBe(false);
    expect(calls.realpath).not.toContain("/ok/a");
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
