// The provider-neutral `toolCall` node (arch D51, #322): what `neutralOf` derives per harness, its
// caps, the read upcast of v1 rows (`readToolCall`), the D54 handoff, the one hydration path a
// resume reads through, and `agent.watch` giving v2 for stored and live nodes.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Node, Session, ToolCallPayload, WatchItem } from "@finisher/contracts";
import type { Registry } from "@finisher/contracts/registry";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test, vi } from "vitest";
import { FinIndex, finIndex } from "../src/agent/builtin/fin-tool.ts";
import { historyFromNodes } from "../src/agent/builtin/loop-history.ts";
import { LOOP_LIMITS } from "../src/agent/builtin/loop.ts";
import { TOOL_KINDS as BUILTIN_KINDS } from "../src/agent/builtin/tools.ts";
import { TOOL_KINDS as CLAUDE_KINDS } from "../src/agent/claude/map.ts";
import { TOOL_KINDS as CODEX_KINDS } from "../src/agent/codex/map.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { KNOWN_TOOLS } from "../src/agent/roles.ts";
import { AgentStore } from "../src/agent/store.ts";
import { clientItem, contextOf, INDEX_CHECK_MS, INDEX_LOAD_MS, INDEX_RETRY_MS, neutralOf, readToolCall, ToolCallSource } from "../src/agent/tool-call.ts";
import { allNodes } from "../src/agent/wiring.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { AGENT_MIGRATIONS } from "../src/control/migrations/agent/index.ts";
import { AgentServer } from "./support/agent-server.ts";
import { addAsset, commit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";

const INDEX = new FinIndex(
  [
    { name: "clip.insert", id: "clip.insert", write: true, paths: [], positionals: ["clip"], flags: [{ long: "--at", values: 1 }, { long: "--project", values: 1 }] },
    { name: "undo", id: "undo", write: true, paths: [], flags: [{ long: "--project", values: 1 }] },
    { name: "redo", id: "redo", write: true, paths: [], flags: [{ long: "--project", values: 1 }] },
    { name: "caption.set-text", id: "caption.set-text", write: true, paths: [], flags: [{ long: "--text", values: 1 }, { long: "--project", values: 1 }] },
  ],
  [{ long: "--project", values: 1 }],
);
const builtin = contextOf("builtin", { index: INDEX });
const claude = contextOf("claudeCode", { index: INDEX });
const codex = contextOf("codex", { index: INDEX });
const neutralBytes = (p: ToolCallPayload) => {
  const { raw: _raw, ...neutral } = p;
  return Buffer.byteLength(JSON.stringify(neutral), "utf8");
};
const nodeOf = (payload: unknown, more: Partial<Node> = {}): Node => ({ id: "n1", runId: "r1", sessionId: "s1", seq: 1, kind: "toolCall", providerId: "p1", callId: "c1", payload, createdAt: 1, ...more });

describe("neutralOf", () => {
  test("the built-in fin tool: one command, parsed", () => {
    const input = { argv: ["clip", "insert", "a1", "--at", "1s"] };
    expect(neutralOf("fin", input, builtin)).toEqual({
      v: 2,
      kind: "fin",
      commands: [{ id: "clip.insert", name: "clip.insert", argv: ["clip", "insert", "a1", "--at", "1s"], args: { args: ["a1"], flags: { at: ["1s"] } } }],
      raw: { tool: "fin", input },
    });
    // A global flag before the command words is read through the index.
    expect(neutralOf("fin", { argv: ["--project", "p", "undo"] }, builtin).commands).toEqual([{ id: "undo", name: "undo", argv: ["--project", "p", "undo"], args: { args: [], flags: { project: ["p"] } } }]);
    // Without the index, the registry still names it; there is no parse.
    expect(neutralOf("fin", input, contextOf("builtin")).commands).toEqual([{ id: "clip.insert", name: "clip.insert", argv: input.argv }]);
  });

  test("the workspace tools, a CLI's own tools, MCP and an unlisted tool name no command", () => {
    expect(neutralOf("workspace_read", { path: "a.txt" }, builtin)).toEqual({ v: 2, kind: "workspace", commands: [], raw: { tool: "workspace_read", input: { path: "a.txt" } } });
    expect(neutralOf("Read", { file_path: "/x" }, claude)).toMatchObject({ kind: "read", commands: [] });
    expect(neutralOf("mcp__srv__do", {}, claude)).toMatchObject({ kind: "mcp", commands: [] });
    expect(neutralOf("mcp:srv/do", {}, codex)).toMatchObject({ kind: "mcp", commands: [] });
    expect(neutralOf("apply_patch", { changes: [] }, codex)).toMatchObject({ kind: "edit", commands: [] });
    expect(neutralOf("Frobnicate", {}, claude)).toEqual({ v: 2, kind: "other", commands: [], raw: { tool: "Frobnicate", input: {} } });
    // A tool another harness names is not this one's.
    expect(neutralOf("Bash", { command: "fin undo" }, builtin)).toMatchObject({ kind: "other", commands: [] });
  });

  test("a CLI's shell: every fin it runs; a line outside the grammar is opaque", () => {
    const two = neutralOf("Bash", { command: "fin undo && fin redo" }, claude);
    expect(two).toMatchObject({ kind: "shell", commands: [{ id: "undo", name: "undo", argv: ["undo"] }, { id: "redo", name: "redo", argv: ["redo"] }] });
    expect(two).not.toHaveProperty("opaque");
    expect(neutralOf("Bash", { command: "fin $(cat x)" }, claude)).toEqual({ v: 2, kind: "shell", commands: [], opaque: true, raw: { tool: "Bash", input: { command: "fin $(cat x)" } } });
    expect(neutralOf("shell", { command: "fin undo", cwd: "/w" }, codex)).toMatchObject({ kind: "shell", commands: [{ id: "undo", argv: ["undo"] }] });
    // The configured fin path counts as fin.
    expect(neutralOf("Bash", { command: "/opt/fin/fin undo" }, contextOf("claudeCode", { finPath: "/opt/fin/fin" })).commands).toMatchObject([{ id: "undo" }]);
  });

  test("caps: argv words and bytes, the tool name, the neutral part's bytes", () => {
    const long = neutralOf("fin", { argv: ["undo", ...Array.from({ length: 40 }, (_, i) => `w${i}`)] }, contextOf("builtin"));
    expect(long.commands[0]!.argv).toHaveLength(32);
    expect(long.commands[0]!.argvMore).toBe(9);
    const wide = neutralOf("fin", { argv: ["undo", "a".repeat(300), "b".repeat(300)] }, contextOf("builtin"));
    expect(wide.commands[0]).toMatchObject({ argv: ["undo", "a".repeat(300)], argvMore: 1 });
    expect(neutralOf("x".repeat(200), {}, claude).raw.tool).toBe("x".repeat(128));
    // A 100-command line: what fits is kept in order, the rest counted.
    const line = Array.from({ length: 100 }, () => "fin undo").join(" && ");
    for (const ctx of [claude, contextOf("claudeCode")]) {
      const p = neutralOf("Bash", { command: line }, ctx);
      expect(neutralBytes(p)).toBeLessThanOrEqual(2048);
      expect(p.commands.length).toBeGreaterThan(0);
      expect(p.commands.length + (p.more ?? 0)).toBe(100);
      expect(p.raw.input).toEqual({ command: line });
    }
  });
});

describe("readToolCall: the read upcast", () => {
  test("a v1 payload reads as what neutralOf gives, inline or from its blob", () => {
    for (const [tool, input, ctx] of [
      ["fin", { argv: ["clip", "insert", "a1", "--at", "1s"] }, builtin],
      ["Bash", { command: "fin undo && fin redo" }, claude],
      ["workspace_list", {}, builtin],
    ] as const) {
      expect(readToolCall(nodeOf({ tool, input }), undefined, ctx)).toEqual(neutralOf(tool, input, ctx));
      expect(readToolCall(nodeOf(undefined, { blobRef: "ab".repeat(32) }), { tool, input }, ctx)).toEqual(neutralOf(tool, input, ctx));
    }
  });

  test("v2 inline is as stored; split v2 gets its input back from the blob", () => {
    const p = neutralOf("fin", { argv: ["undo"] }, builtin);
    expect(readToolCall(nodeOf(p), undefined, builtin)).toEqual(p);
    const { input, ...tool } = p.raw;
    expect(readToolCall(nodeOf({ ...p, raw: tool }, { blobRef: "ab".repeat(32) }), input, builtin)).toEqual(p);
  });

  test("v1 edge cases read as the old builder sent them (#322 review); v2 writes cut the name by code points", () => {
    // No tool name, or not a string: the old rebuild sent `fin`.
    for (const payload of [{ input: { argv: ["undo"] } }, { tool: 7, input: { argv: ["undo"] } }]) {
      expect(readToolCall(nodeOf(payload), undefined, claude)).toMatchObject({ kind: "fin", commands: [{ id: "undo" }], raw: { tool: "fin", input: { argv: ["undo"] } } });
    }
    // A stored name is kept whole on read; the cap is for writes.
    const long = "t".repeat(300);
    expect(readToolCall(nodeOf({ tool: long, input: {} }), undefined, claude).raw.tool).toBe(long);
    expect(neutralOf("😀".repeat(200), {}, claude).raw.tool).toBe("😀".repeat(128));
  });

  test("the D54 handoff: an old name reads with the resolver's id; a stored v2 id stands", () => {
    const registry: Registry = {
      version: 1,
      commands: [{ name: "clip.place", id: "clip.add", aliases: [{ name: "clip.insert", state: "live" }], group: "clip", rpcs: [], identity: [], write: true, mutates: true, composable: true, argKinds: {} }],
    };
    const later = contextOf("builtin", { registry });
    expect(readToolCall(nodeOf({ tool: "fin", input: { argv: ["clip", "insert", "a1"] } }), undefined, later).commands).toEqual([{ id: "clip.add", name: "clip.insert", argv: ["clip", "insert", "a1"] }]);
    // A name no command of this build has keeps its name as its id, marked.
    expect(readToolCall(nodeOf({ tool: "fin", input: { argv: ["clip", "frob"] } }), undefined, later).commands).toEqual([{ id: "clip.frob", name: "clip.frob", argv: ["clip", "frob"], unknown: true }]);
    // Written today (id clip.insert), read after the rename: the stored id is kept.
    const stored = neutralOf("fin", { argv: ["clip", "insert", "a1"] }, contextOf("builtin"));
    expect(stored.commands[0]!.id).toBe("clip.insert");
    expect(readToolCall(nodeOf(stored), undefined, later)).toEqual(stored);
  });
});

describe("ToolCallSource: fin's index never holds a call (#322 review)", () => {
  test("a fin whose index never loads: calls are named from the registry at once, without the parse", async () => {
    let loads = 0;
    const source = new ToolCallSource(() => (loads++, new Promise<never>(() => {})));
    source.warm();
    const p = source.neutral("builtin", "fin", { argv: ["clip", "insert", "a1"] });
    expect(p.commands).toEqual([{ id: "clip.insert", name: "clip.insert", argv: ["clip", "insert", "a1"] }]);
    expect(source.read({ payload: { tool: "fin", input: { argv: ["undo"] } } }, undefined, () => "builtin").commands).toMatchObject([{ id: "undo" }]);
    expect(loads).toBe(1); // one load in flight, never a second
  });

  test("the parse is used once the index has loaded", async () => {
    const source = new ToolCallSource(async () => INDEX);
    expect(source.neutral("builtin", "fin", { argv: ["undo"] }).commands[0]).not.toHaveProperty("args");
    await source.ready();
    expect(source.neutral("builtin", "fin", { argv: ["undo"] }).commands[0]).toMatchObject({ args: { args: [], flags: {} } });
  });

  test("a failed load is not retried for 60 s", async () => {
    let now = 1_000_000;
    let loads = 0;
    const source = new ToolCallSource(() => (loads++, Promise.reject(new Error("no fin"))), undefined, () => now);
    source.warm();
    await source.ready();
    for (let i = 0; i < 5; i++) source.neutral("builtin", "fin", { argv: ["undo"] });
    expect(loads).toBe(1);
    now += 59_999;
    source.warm();
    expect(loads).toBe(1);
    now += 2;
    source.warm();
    expect(loads).toBe(2);
    await source.ready();
    // A load that answers nothing counts as a failure too.
    const none = new ToolCallSource(async () => undefined, undefined, () => now);
    none.warm();
    await none.ready();
    none.warm();
    expect(none.context("builtin")).not.toHaveProperty("index");
  });
});

describe("ToolCallSource: a replaced fin is read again (#612)", () => {
  const OLD = new FinIndex([{ name: "undo", id: "undo", write: true, paths: [], flags: [] }], []);
  const redo = (source: ToolCallSource) => source.neutral("builtin", "fin", { argv: ["redo"] }).commands[0];

  test("once loaded, the index is re-checked every INDEX_CHECK_MS, in the background, and a new one is used", async () => {
    let now = 1_000_000;
    let loads = 0;
    let current: FinIndex = OLD;
    const source = new ToolCallSource(async () => (loads++, current), undefined, () => now);
    source.warm();
    await source.ready();
    expect(redo(source)).not.toHaveProperty("args"); // the old fin has no `redo`
    current = INDEX; // `fin` was replaced: `finIndex` answers the new binary's index
    now += INDEX_CHECK_MS - 1;
    redo(source);
    expect(loads).toBe(1);
    now += 2;
    expect(redo(source)).not.toHaveProperty("args"); // this call is not held for the re-check
    expect(loads).toBe(2);
    await source.ready();
    expect(redo(source)).toMatchObject({ args: { args: [], flags: {} } });
  });

  test("a re-check that hangs or fails keeps the index it had", async () => {
    let now = 1_000_000;
    let next: () => Promise<FinIndex | undefined> = async () => INDEX;
    const source = new ToolCallSource(() => next(), undefined, () => now);
    source.warm();
    await source.ready();
    next = () => Promise.reject(new Error("fin is being replaced"));
    now += INDEX_CHECK_MS;
    source.warm();
    await source.ready();
    expect(redo(source)).toMatchObject({ args: {} });
    next = async () => undefined;
    now += INDEX_CHECK_MS;
    source.warm();
    await source.ready();
    expect(redo(source)).toMatchObject({ args: {} });
    next = () => new Promise<never>(() => {});
    now += INDEX_CHECK_MS;
    expect(redo(source)).toMatchObject({ args: {} });
  });

  test("a failed re-check backs off INDEX_RETRY_MS, keeping the index", async () => {
    let now = 1_000_000;
    let loads = 0;
    let next: () => Promise<FinIndex | undefined> = async () => OLD;
    const source = new ToolCallSource(() => (loads++, next()), undefined, () => now);
    source.warm();
    await source.ready();
    next = () => Promise.reject(new Error("broken fin"));
    now += INDEX_CHECK_MS;
    source.warm();
    await source.ready();
    expect(loads).toBe(2);
    now += INDEX_RETRY_MS - 1;
    source.warm();
    expect(loads).toBe(2); // not re-spawned every INDEX_CHECK_MS while it stays broken
    next = async () => INDEX;
    now += 1;
    source.warm();
    await source.ready();
    expect(loads).toBe(3);
    expect(redo(source)).toMatchObject({ args: {} });
  });

  test("a load that hangs is given up after INDEX_LOAD_MS, so re-checks resume", async () => {
    vi.useFakeTimers({ toFake: ["setTimeout", "clearTimeout"] });
    try {
      let now = 1_000_000;
      let next: () => Promise<FinIndex | undefined> = async () => OLD;
      const source = new ToolCallSource(() => next(), undefined, () => now);
      source.warm();
      await source.ready();
      next = () => new Promise<never>(() => {});
      now += INDEX_CHECK_MS;
      source.warm();
      await vi.advanceTimersByTimeAsync(INDEX_LOAD_MS);
      await source.ready();
      next = async () => INDEX;
      now += INDEX_RETRY_MS;
      source.warm();
      await source.ready();
      expect(redo(source)).toMatchObject({ args: {} });
    } finally {
      vi.useRealTimers();
    }
  });

  test.skipIf(process.platform === "win32")("with the real finIndex: replacing the fin binary changes the next parse", async () => {
    const dir = mkdtempSync(join(tmpdir(), "fin-index-"));
    try {
      const fin = join(dir, "fin");
      const write = (commands: unknown[]) => {
        writeFileSync(fin, `#!/bin/sh\necho '${JSON.stringify({ commands, globals: [] })}'\n`, { mode: 0o755 });
      };
      write([{ name: "undo", id: "undo", write: true, paths: [], flags: [] }]);
      let now = 1_000_000;
      const source = new ToolCallSource(() => finIndex(fin), fin, () => now);
      source.warm();
      await source.ready();
      expect(redo(source)).not.toHaveProperty("args");
      write([
        { name: "undo", id: "undo", write: true, paths: [], flags: [] },
        { name: "redo", id: "redo", write: true, paths: [], flags: [{ long: "--project", values: 1 }] },
      ]);
      now += INDEX_CHECK_MS;
      source.warm();
      await source.ready();
      expect(redo(source)).toMatchObject({ args: { args: [], flags: {} } });
    } finally {
      rmSync(dir, { recursive: true, force: true });
    }
  });
});

describe("TOOL_KINDS", () => {
  test("every tool a role may enable has its kind in its harness's table", () => {
    const builtinOnly = new Set(["fin", "workspace_read", "workspace_write", "workspace_list"]);
    for (const t of KNOWN_TOOLS) {
      const table = builtinOnly.has(t) ? BUILTIN_KINDS : CLAUDE_KINDS;
      expect(table[t], t).toBeDefined();
    }
    expect(CODEX_KINDS).toMatchObject({ shell: "shell", apply_patch: "edit", WebSearch: "webSearch" });
    expect(CLAUDE_KINDS).toMatchObject({ Bash: "shell", Read: "read", Write: "write", Edit: "edit", Grep: "search", Glob: "search", WebFetch: "webFetch", WebSearch: "webSearch" });
    expect(BUILTIN_KINDS).toEqual({ fin: "fin", workspace_read: "workspace", workspace_write: "workspace", workspace_list: "workspace" });
  });
});

describe("one hydration path", () => {
  let dir: string;
  let control: ControlStore;
  let store: AgentStore;
  beforeEach(() => {
    dir = mkdtempSync(join(tmpdir(), "agent-tool-call-"));
    control = openControlStore(dir, { serverId: "sid", checkpoint: false });
    const clock = manualClock(Date.now());
    store = new AgentStore(control, dir, clock, systemIds(clock));
  });
  afterEach(async () => {
    await control.close();
    rmSync(dir, { recursive: true, force: true });
  });

  async function running() {
    const s = await store.createSession({
      id: systemIds(manualClock(Date.now())).ulid(), projectId: "P1", harness: "builtin", provider: "openrouter", model: "m", weights: "closed", role: "editor", mode: "draft",
      rootBranch: "agent/editor-1", base: { branch: "main", seq: 3 }, budget: {}, createdBy: { principal: { kind: "local", id: "local" } },
    });
    store.apply(s.id, { kind: "ready" });
    return { s, run: store.startRun(s.id, { trigger: "prompt", headAtStart: 3 }).run };
  }

  test("store.toolCall reads all four stored forms; store.payload refuses a toolCall", async () => {
    const { s, run } = await running();
    const big = { argv: ["caption", "set-text", "g1", "--text", "x".repeat(5000)] };
    const small = { argv: ["undo"] };
    const ctx = contextOf("builtin");
    let c = 0;
    const put = (payload: unknown) => store.appendNode({ sessionId: s.id, runId: run.id, kind: "toolCall", providerId: `p${++c}`, callId: `c${c}`, payload });
    const v1Inline = (await put({ tool: "fin", input: small })).node;
    const v1Blob = (await put({ tool: "fin", input: big })).node;
    const v2Inline = (await put(neutralOf("fin", small, ctx))).node;
    const v2Split = (await put(neutralOf("fin", big, ctx))).node;
    expect(v1Blob).not.toHaveProperty("payload");
    expect(v2Split.payload).toMatchObject({ v: 2, raw: { tool: "fin" } });
    expect(v2Split.blobRef).toBeDefined();
    expect(await store.toolCall(v1Inline)).toEqual(neutralOf("fin", small, ctx));
    expect(await store.toolCall(v1Blob)).toEqual(neutralOf("fin", big, ctx));
    expect(await store.toolCall(v2Inline)).toEqual(neutralOf("fin", small, ctx));
    expect(await store.toolCall(v2Split)).toEqual(neutralOf("fin", big, ctx));
    await expect(store.payload(v2Split)).rejects.toMatchObject({ code: "INVALID_REQUEST" });
    // A fin whose index never loads does not hold the read (#322 review).
    store.toolCalls = new ToolCallSource(() => new Promise<never>(() => {}));
    expect(await store.toolCall(v1Inline)).toEqual(neutralOf("fin", small, ctx));
    expect((await store.stored(s.id, v2Split.id))?.payload).toEqual(neutralOf("fin", big, ctx));
  });

  test("a resume over a split v2 node and an old blob-only node sends the request the pre-change code sent", async () => {
    const { s, run } = await running();
    const text = "x".repeat(5000);
    await store.appendNode({ sessionId: s.id, runId: run.id, kind: "userMessage", payload: { text: "go", trigger: "prompt" } });
    await store.appendNode({ sessionId: s.id, runId: run.id, kind: "toolCall", providerId: "old", callId: "c1", payload: { tool: "fin", input: { argv: ["caption", "set-text", "g1", "--text", text] } } });
    await store.appendNode({ sessionId: s.id, runId: run.id, kind: "toolResult", providerId: "old", callId: "c1", payload: { ok: true, output: { exit: 0 } } });
    await store.appendNode({ sessionId: s.id, runId: run.id, kind: "toolCall", providerId: "new", callId: "c2", payload: neutralOf("fin", { argv: ["caption", "set-text", "g2", "--text", text] }, contextOf("builtin")) });
    await store.appendNode({ sessionId: s.id, runId: run.id, kind: "toolResult", providerId: "new", callId: "c2", payload: { ok: true, output: { exit: 0 } } });
    const nodes = await allNodes(store, s.id);
    expect(nodes.filter((n) => n.kind === "toolCall").every((n) => (n.payload as { v?: unknown }).v === 2)).toBe(true);
    // Pinned before the change: the stored input serialised again, under the stored tool name.
    expect(historyFromNodes(nodes, LOOP_LIMITS)).toEqual([
      { role: "user", content: [{ type: "text", text: "go" }] },
      {
        role: "assistant",
        toolCalls: [
          { id: "old", name: "fin", arguments: `{"argv":["caption","set-text","g1","--text","${text}"]}` },
          { id: "new", name: "fin", arguments: `{"argv":["caption","set-text","g2","--text","${text}"]}` },
        ],
      },
      { role: "tool", toolCallId: "old", content: '{"exit":0}' },
      { role: "tool", toolCallId: "new", content: '{"exit":0}' },
    ]);
  });
});

describe("the RPC edge", () => {
  test("clientItem: a toolCall node leaves as v2, its blob input left in the blob; other items pass", async () => {
    const ctx = contextOf("builtin");
    const read = async (n: Node) => readToolCall(n, n.blobRef === undefined ? undefined : { tool: "fin", input: { argv: ["undo"] } }, ctx);
    const v1 = { type: "nodeAdded", node: nodeOf({ tool: "fin", input: { argv: ["undo"] } }) } as WatchItem;
    expect(await clientItem(v1, read)).toEqual({ type: "nodeAdded", node: nodeOf(neutralOf("fin", { argv: ["undo"] }, ctx)) });
    const blobOnly = { type: "nodeAdded", node: nodeOf(undefined, { blobRef: "ab".repeat(32) }) } as WatchItem;
    expect(await clientItem(blobOnly, read)).toEqual({ type: "nodeAdded", node: nodeOf({ v: 2, kind: "fin", commands: [{ id: "undo", name: "undo", argv: ["undo"] }], raw: { tool: "fin" } }, { blobRef: "ab".repeat(32) }) });
    // An unreadable blob leaves the node as stored, never ends the watch.
    expect(await clientItem(blobOnly, () => Promise.reject(new Error("gone")))).toEqual(blobOnly);
    const other = { type: "statusChanged", status: "idle" } as WatchItem;
    expect(await clientItem(other, read)).toBe(other);
  });
});

describe("agent.watch over a real server", () => {
  let tmp: string;
  let server: AgentServer;
  const hooks = process.env.FIN_TEST_HOOKS;
  beforeAll(() => {
    process.env.FIN_TEST_HOOKS = "1";
  });
  afterAll(() => {
    if (hooks === undefined) delete process.env.FIN_TEST_HOOKS;
    else process.env.FIN_TEST_HOOKS = hooks;
  });
  beforeEach(() => {
    tmp = mkdtempSync(join(tmpdir(), "finisherd-tool-call-"));
    mkdirSync(join(tmp, "server-data"), { recursive: true, mode: 0o700 });
    const live = { type: "toolStarted", providerId: "live", tool: "fin", input: { argv: ["redo"] } };
    server = new AgentServer(join(tmp, "server-data"), { timers: false, fakeScripts: [{ name: "main", turns: [[{ emit: [live] }, { awaitAnswer: "never" }]] }] });
  });
  afterEach(async () => {
    await server.stop();
    rmSync(tmp, { recursive: true, force: true });
  });

  // The parse is there only when the server's `fin` could be read: left out of the comparison.
  const unparsed = (p: unknown) => {
    const v = p as ToolCallPayload;
    return { ...v, commands: v.commands.map(({ args: _args, ...c }) => c) };
  };
  // On the wire a `nodeAdded` item's node is `nodeInfo` (#571).
  type WireItem = { type: string; nodeInfo?: Node };
  const calls = (items: WireItem[]) => items.flatMap((i) => (i.type === "nodeAdded" && i.nodeInfo!.kind === "toolCall" ? [i.nodeInfo!] : []));
  function watch(c: NdjsonClient, sessionId: string, want: number): Promise<WireItem[]> {
    const items: WireItem[] = [];
    const s = c.stream("agent.watch", { sessionId }, (v) => {
      items.push(v as WireItem);
      if (calls(items).length >= want) c.interrupt(s.id);
    });
    return s.done.then(() => items);
  }

  test("stored (v1 and v2) and live nodes leave as v2", async () => {
    await server.start();
    const local = await server.local();
    const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: join(tmp, "P"), name: "P", rate: "30" })).projectId;
    ok(await commit(local, projectId, tx("01aaaaaaaaaaaaaaaaaaaaaaa0", 0, [addAsset()])));
    const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await local.call("agent.session.start", { projectId, harness: "fake" }));
    const live = watch(local, session.id, 1);
    ok(await local.call("agent.session.prompt", { sessionId: session.id, text: "go" }));
    const [seen] = calls(await live);
    expect(unparsed(seen!.payload)).toEqual({ v: 2, kind: "fin", commands: [{ id: "redo", name: "redo", argv: ["redo"] }], raw: { tool: "fin", input: { argv: ["redo"] } } });
    // An old row, written as before this change, beside the live one.
    const runId = server.core.store.runs(session.id).at(-1)!.id;
    await server.core.store.appendNode({ sessionId: session.id, runId, kind: "toolCall", providerId: "old", callId: "01OLD00000000000000000000A", payload: { tool: "fin", input: { argv: ["undo"] } } });
    const stored = calls(await watch(local, session.id, 2));
    expect(stored.map((n) => unparsed(n.payload))).toEqual([
      { v: 2, kind: "fin", commands: [{ id: "redo", name: "redo", argv: ["redo"] }], raw: { tool: "fin", input: { argv: ["redo"] } } },
      { v: 2, kind: "fin", commands: [{ id: "undo", name: "undo", argv: ["undo"] }], raw: { tool: "fin", input: { argv: ["undo"] } } },
    ]);
  });
});

describe("agent migration 0015", () => {
  test("keeps every node; only a toolCall may hold both halves", () => {
    const db = new DatabaseSync(":memory:");
    for (const m of AGENT_MIGRATIONS.filter((m) => m.n < 15)) m.up(db);
    db.exec(`INSERT INTO sessions (id, projectId, harness, provider, model, weights, role, mode, baseBranch, baseSeq, status, credentialId, budget, usage, createdBy, createdAt)
             VALUES ('s', 'p', 'builtin', 'openrouter', 'm', 'closed', 'editor', 'draft', 'main', 0, 'idle', 's', '{}', '{}', '{}', 0);
             INSERT INTO runs (id, sessionId, seq, trigger, status, startedAt, usage) VALUES ('r', 's', 1, 'prompt', 'running', 0, '{}');`);
    const node = db.prepare("INSERT INTO nodes (id, runId, sessionId, seq, kind, callId, payload, blobRef, createdAt, rolledBack) VALUES (?, 'r', 's', ?, ?, ?, ?, ?, 0, ?)");
    node.run("n1", 1, "toolCall", "c1", '{"tool":"fin"}', null, 1);
    node.run("n2", 2, "toolResult", "c1", null, "ab", 0);
    const indexes = () => db.prepare("SELECT name, sql FROM sqlite_master WHERE type = 'index' AND tbl_name = 'nodes' AND name NOT LIKE 'sqlite_%' ORDER BY name").all();
    const before = indexes();
    expect(before.map((i) => (i as { name: string }).name)).toEqual(["nodes_blob", "nodes_call", "nodes_run", "nodes_session"]);
    AGENT_MIGRATIONS.find((m) => m.n === 15)!.up(db);
    // The same indexes, defined the same way.
    expect(indexes()).toEqual(before);
    expect(db.prepare("SELECT id, kind, payload, blobRef, rolledBack FROM nodes ORDER BY seq").all()).toEqual([
      { id: "n1", kind: "toolCall", payload: '{"tool":"fin"}', blobRef: null, rolledBack: 1 },
      { id: "n2", kind: "toolResult", payload: null, blobRef: "ab", rolledBack: 0 },
    ]);
    node.run("n3", 3, "toolCall", "c2", '{"v":2}', "cd", 0);
    expect(() => node.run("n4", 4, "notice", null, "{}", "ef", 0)).toThrow(/CHECK/);
    expect(() => node.run("n5", 5, "toolCall", "c3", null, null, 0)).toThrow(/CHECK/);
    expect(() => node.run("n6", 6, "toolCall", "c1", "{}", null, 0)).toThrow(/UNIQUE/);
    db.close();
  });
});
