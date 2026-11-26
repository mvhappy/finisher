// What a file tool's resolved targets cost (N-3 of the 317f7eb1 re-check, `path-rules.ts` module
// docs "Cost"): the request's paths are resolved once per decision, only when an ask is reached,
// never for an oversized input, and at most `MAX_TARGETS` of them (past it nothing is lifted).
import { mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Rule, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { hostEnv, type PathEnv } from "../src/agent/cli-paths.ts";
import { providerPermissions, type ProviderRequest, TOOL_TEXT_MAX } from "../src/agent/permissions.ts";
import type { RuleSource } from "../src/agent/rules.ts";
import { cardPath } from "./support/card-path.ts";

let root: string;
let proj: string;
let ws: string;

beforeAll(() => {
  root = realpathSync.native(mkdtempSync(join(tmpdir(), "agent-lift-cost-")));
  proj = join(root, "proj");
  ws = join(proj, "workspace", "S1");
  mkdirSync(join(ws, "out"), { recursive: true });
  writeFileSync(join(ws, "notes.md"), "x");
});
afterAll(() => rmSync(root, { recursive: true, force: true }));

const session = { id: "S1", projectId: "P1", mode: "draft", role: "editor", harness: "codex" } as unknown as Session;
const rule = (id: string, effect: Rule["effect"], command: string): Rule => ({ id, effect, command, layer: "user", source: "test", createdAt: 0 });
/** Rules, the allows among `remembered` proven remembered in P1. */
const source = (rules: Rule[], remembered: readonly string[] = []): RuleSource => {
  const allows = remembered.map((command, i): Rule => ({ id: `rem${i}`, effect: "allow", command, layer: "local", source: "approval:A", createdAt: 0 }));
  return { layers: () => ({ rules: [...rules, ...allows], projects: new Map(), lifts: { remembered: new Map(allows.map((a) => [a, { projectId: "P1" }])), projectIds: ["P1"] } }) };
};

/** This host's file system (in-process), counting the synchronous and asynchronous resolutions. */
function spied() {
  const host = hostEnv();
  const calls = { sync: 0, async: 0 };
  const sync = <T>(f: (p: string) => T) => (p: string) => {
    calls.sync++;
    return f(p);
  };
  const env: PathEnv = {
    ...host,
    realpath: sync((p) => host.realpath(p)),
    lstat: sync((p) => host.lstat(p)),
    realpathAsync: (p) => {
      calls.async++;
      return host.realpathAsync!(p);
    },
    lstatAsync: (p) => {
      calls.async++;
      return host.lstatAsync!(p);
    },
  };
  return { env, calls };
}

const explain = (rules: RuleSource, req: ProviderRequest, env: PathEnv) => Effect.runPromise(providerPermissions({ rules, dirOf: () => proj, platform: env, home: root }).explain(session, req));

describe("a file tool's targets are resolved only when an ask is reached (N-3)", () => {
  test("no rules and no harness.ask: nothing is resolved", async () => {
    const { env, calls } = spied();
    for (const req of [
      { tool: "Read", input: { file_path: join(ws, "notes.md") } },
      { tool: "Write", input: { file_path: "out/a.txt", content: "x" } },
      { tool: "apply_patch", input: { changes: [{ path: join(ws, "out", "a.txt"), kind: { type: "add" }, diff: "" }] } },
      { tool: "Glob", input: { pattern: "**/*.md" } },
    ]) {
      expect(await explain(source([]), req, env), req.tool).toMatchObject({ decision: "allow", reason: "sandbox" });
    }
    // An allow rule alone reaches no ask either.
    expect(await explain(source([rule("a", "allow", "tool:Read(*)")]), { tool: "Read", input: { file_path: join(ws, "notes.md") } }, env)).toMatchObject({ decision: "allow" });
    expect(calls).toEqual({ sync: 0, async: 0 });
  });

  test("an oversized input is never resolved: it asks under its size, or its ask rule, unlifted", async () => {
    const { env, calls } = spied();
    const big = { tool: "Read", input: { file_path: join(ws, "x".repeat(TOOL_TEXT_MAX + 1)) }, finalAsk: true };
    expect(await explain(source([]), big, env)).toMatchObject({ decision: "ask", reason: "size", rule: "tool.oversized" });
    expect(await explain(source([rule("bare", "ask", "tool:Read")]), big, env)).toMatchObject({ decision: "ask", reason: "rule", rule: "bare", command: "tool:Read" });
    const patch = { tool: "apply_patch", input: { changes: [{ path: join(ws, "out", "a.txt"), kind: { type: "add" }, diff: "x".repeat(TOOL_TEXT_MAX) }] }, finalAsk: true };
    expect(await explain(source([], [`tool:apply_patch(${cardPath(join(ws, "out", "a.txt"))})`]), patch, env)).toMatchObject({ decision: "ask", reason: "size" });
    expect(calls).toEqual({ sync: 0, async: 0 });
  });

  test("the paths are resolved once per decision, however many asks consult them", async () => {
    const req = { tool: "Read", input: { file_path: join(ws, "notes.md") } };
    const bare = rule("bare", "ask", "tool:Read");
    const path = rule("path", "ask", `tool:Read(${cardPath(ws)}/*)`);
    const one = spied();
    expect(await explain(source([bare]), req, one.env)).toMatchObject({ decision: "ask", rule: "bare" });
    const both = spied();
    expect(await explain(source([bare, path]), { ...req, finalAsk: true }, both.env)).toMatchObject({ decision: "ask", rule: "bare" });
    expect(one.calls.sync).toBeGreaterThan(0);
    expect(both.calls.sync).toBe(one.calls.sync);
  });
});

describe("at most MAX_TARGETS targets are lifted (N-3)", () => {
  const patch = (n: number) => ({
    tool: "apply_patch",
    input: { changes: Array.from({ length: n }, (_, i) => ({ path: join(ws, "out", `p${i}.txt`), kind: { type: "add" }, diff: "" })) },
    finalAsk: true,
  });
  const all = (n: number) => Array.from({ length: n }, (_, i) => `tool:apply_patch(${cardPath(join(ws, "out", `p${i}.txt`))})`);

  test("16 remembered targets lift harness.ask; 17 never do, and the card offers no remember", async () => {
    const { env } = spied();
    expect(await explain(source([], all(16)), patch(16), env)).toMatchObject({ decision: "allow", reason: "remembered" });
    expect(await explain(source([], all(17)), patch(17), env)).toMatchObject({ decision: "ask", reason: "harness", rule: "harness.ask", remember: false });
  });

  test("past the cap a bare ask stands too", async () => {
    const { env } = spied();
    const bare = rule("bare", "ask", "tool:apply_patch");
    expect(await explain(source([bare], all(16)), { ...patch(16), finalAsk: false }, env)).toMatchObject({ decision: "allow" });
    expect(await explain(source([bare], all(17)), { ...patch(17), finalAsk: false }, env)).toMatchObject({ decision: "ask", rule: "bare", remember: false });
  });
});

// A dead mount never blocks the event loop (N-3): a request's paths resolve in the path worker
// since #530, and a target there is never lifted (`agent-path-worker-spell.test.ts`).
