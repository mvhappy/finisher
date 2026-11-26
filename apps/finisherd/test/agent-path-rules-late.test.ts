// A deny a check gives on its own is never late (#676 review): a path rule whose folder never
// answers (`path-folders.ts`, off the event loop) marks the decision late only when that rule is
// what denied it. (The request-path probes this file once tested are gone, #530: a request's own
// paths are resolved in the path worker, `agent-path-worker-spell.test.ts`.)
import type { Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import type { CliHomeRule } from "../src/agent/cli-home.ts";
import type { PathEnv } from "../src/agent/cli-paths.ts";
import { providerPermissions } from "../src/agent/permissions.ts";
import { virtualFs } from "./support/virtual-fs.ts";

/** Lets every pending promise reaction run (a macrotask turn). */
const flush = (): Promise<void> => new Promise((r) => setImmediate(r));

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
