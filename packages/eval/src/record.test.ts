// The run record (plan 7H Decision 15): a real `finisherd` with a real `control.db`, driven by the
// fake harness, read back read-only. The record carries kinds, codes, call ids, counts and keyed
// hashes, never text: a secret planted in every kind of payload never reaches it.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import { fileURLToPath, pathToFileURL } from "node:url";
import { afterAll, beforeAll, describe, expect, it } from "vitest";
import type { RunRecord } from "./generated/eval-types.ts";
import { missingColumns, READ_COLUMNS, READ_NODE_KINDS, readRecord, type SessionView } from "./record.ts";

const ROOT = fileURLToPath(new URL("../../../", import.meta.url));
const SECRET = "planted-secret-7h-4f1d9c";

/** What this test uses of `scripts/e2e/lib.mjs` (a plain module: imported by URL, typed here). */
interface Server {
  readonly serverData: string;
  readonly stderr: () => string;
}
interface E2eLib {
  startServer(serverData: string, env: Record<string, string>): Promise<Server>;
  stopServer(server: Server): Promise<void>;
  socketCall(server: Server, tag: string, payload: unknown, credential?: string, options?: { confirm?: boolean }): Promise<unknown>;
  consoleRpc(server: Server, tag: string, payload: unknown, options?: { confirm?: boolean }): Promise<unknown>;
}

const text = (t: string) => ({ type: "message", role: "assistant", blocks: [{ type: "text", text: t }] });
const usage = (input: number) => ({ type: "usage", input, output: 5, cacheRead: 0, cacheWrite: 0, reasoning: 0 });
const started = (id: string, tool: string, input: unknown) => ({ type: "toolStarted", providerId: id, tool, input });
const done = (id: string, ok: boolean, output: unknown) => ({ type: "toolCompleted", providerId: id, ok, output });

/** One script per session, in start order (the fake takes the next script at each open). */
const SCRIPTS = [
  // A: `fin` calls (a failure, its retry, a CLI's shell `fin` call), text everywhere.
  {
    name: "calls",
    turns: [
      [
        {
          emit: [
            text(`thinking about ${SECRET}`),
            usage(10),
            started("p1", "fin", { argv: ["caption", "set-text", "g1", "--text", SECRET] }),
            done("p1", false, { exit: 1, stdout: { error: { code: "CAPTION_OVERFLOW", message: SECRET, details: { text: SECRET } } }, stderrTail: SECRET }),
            started("p2", "fin", { argv: ["caption", "set-text", "g1", "--text", SECRET] }),
            // Over 4 KiB: the store keeps it as a blob beside the session.
            done("p2", true, { exit: 0, stdout: { note: `${SECRET} ${"x".repeat(6000)}` } }),
            started("p3", "Bash", { command: `fin item trim c1 --note ${SECRET}` }),
            done("p3", false, `{"error":{"code":"ITEM_NOT_FOUND","message":"${SECRET}"}}`),
            started("p4", "Read", { path: `/tmp/${SECRET}` }),
            done("p4", true, SECRET),
            { type: "notice", name: "retry", details: { why: SECRET } },
            usage(12),
            text(`done ${SECRET}`),
          ],
        },
      ],
    ],
  },
  // B: a budget stop (the token budget is below the first call's usage).
  { name: "budget", turns: [[{ emit: [usage(5000), text(SECRET)] }, { emit: [text(SECRET)] }]] },
  // C: the provider fails the turn (an infra code), its message carrying the secret.
  { name: "overloaded", turns: [[{ emit: [{ type: "turnFailed", error: { code: "PROVIDER_OVERLOADED", message: SECRET, details: { why: SECRET } } }] }]] },
  // D (#322): v2 tool calls, one inline and one split (over 4 KiB: its input alone in the blob), the same argv.
  {
    name: "split",
    turns: [
      [
        {
          emit: [
            started("q1", "fin", { argv: ["caption", "set-text", "g1", "--text", SECRET] }),
            done("q1", true, { exit: 0 }),
            started("q2", "fin", { argv: ["caption", "set-text", "g1", "--text", SECRET], stdin: `${SECRET} ${"y".repeat(6000)}` }),
            done("q2", true, { exit: 0 }),
            usage(3),
          ],
        },
      ],
    ],
  },
];

let lib: E2eLib;
let tmp: string;
let server: Server | undefined;
const records: Record<string, RunRecord> = {};
const ids: Record<string, string> = {};

async function waitSettled(sessionId: string): Promise<void> {
  const deadline = Date.now() + 30_000;
  for (;;) {
    const got = (await lib.consoleRpc(server!, "agent.session.get", { sessionId }, { confirm: false })) as SessionView;
    if (["idle", "interrupted", "ended"].includes(got.sessionInfo.status)) return;
    if (Date.now() > deadline) throw new Error(`session ${sessionId} is still ${got.sessionInfo.status}: ${server!.stderr().slice(-1500)}`);
    await new Promise((r) => setTimeout(r, 50));
  }
}

const get = (sessionId: string) => lib.consoleRpc(server!, "agent.session.get", { sessionId }, { confirm: false }) as Promise<SessionView>;

beforeAll(async () => {
  lib = (await import(pathToFileURL(join(ROOT, "scripts/e2e/lib.mjs")).href)) as E2eLib;
  tmp = mkdtempSync(join(tmpdir(), "fin-eval-record-"));
  const serverData = join(tmp, "server");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  const scripts = join(tmp, "fake-scripts.json");
  writeFileSync(scripts, JSON.stringify(SCRIPTS));
  server = await lib.startServer(serverData, { FIN_TEST_HOOKS: "1", FIN_TEST_FAKE_SCRIPTS: scripts });
  const { projectId } = (await lib.socketCall(server, "project.create", { dir: join(tmp, "film"), name: "Film", rate: "30" }, "local")) as { projectId: string };
  for (const [name, budget] of [["calls", undefined], ["budget", { tokens: 100 }], ["overloaded", undefined], ["split", undefined]] as const) {
    const start = (await lib.consoleRpc(server, "agent.session.start", { projectId, harness: "fake", prompt: `run ${name} ${SECRET}`, ...(budget ? { budget } : {}) })) as SessionView;
    ids[name] = start.sessionInfo.id;
    await waitSettled(start.sessionInfo.id);
    records[name] = await readRecord(get, serverData, start.sessionInfo.id);
  }
}, 120_000);

afterAll(async () => {
  if (server !== undefined) await lib.stopServer(server);
  if (tmp !== undefined) rmSync(tmp, { recursive: true, force: true });
});

/** Every string anywhere in `v`. */
function strings(v: unknown): string[] {
  if (typeof v === "string") return [v];
  if (Array.isArray(v)) return v.flatMap(strings);
  if (v !== null && typeof v === "object") return Object.entries(v).flatMap(([k, x]) => [k, ...strings(x)]);
  return [];
}

const db = <T>(f: (d: DatabaseSync) => T): T => {
  const d = new DatabaseSync(join(server!.serverData, "control.db"), { readOnly: true });
  try {
    return f(d);
  } finally {
    d.close();
  }
};

describe("the run record", () => {
  it("record_has_no_text_fields", () => {
    // The secret is in the store (inline payloads), so its absence below means something.
    const stored = db((d) => d.prepare("SELECT COUNT(*) AS n FROM nodes WHERE payload LIKE ?").get(`%${SECRET}%`) as { n: number });
    expect(stored.n).toBeGreaterThan(3);
    for (const [name, r] of Object.entries(records)) {
      expect(JSON.stringify(r), name).not.toContain(SECRET);
      expect(JSON.stringify(r), name).not.toContain("planted");
      // Every string is an identifier, a code or a hash: nothing longer, no spaces.
      for (const s of strings(r)) expect(s, `${name}: ${s}`).toMatch(/^[A-Za-z0-9_.:-]{1,64}$/);
    }
  });

  it("reads calls, results, retries and codes", () => {
    const r = records.calls!;
    expect(r.v).toBe(1);
    expect(r.session).toMatchObject({ id: ids.calls, harness: "fake", status: "idle" });
    expect(r.runs.map((x) => [x.seq, x.status, x.stopReason])).toEqual([[1, "completed", "endTurn"]]);
    const calls = r.nodes.filter((n) => n.kind === "toolCall");
    expect(calls.map((c) => [c.tool, c.fin?.command])).toEqual([
      ["fin", "caption.set-text"],
      ["fin", "caption.set-text"],
      ["Bash", "item.trim"],
      ["Read", undefined],
    ]);
    const [a, b, c] = calls.map((x) => x.fin?.argvHash);
    expect(a).toMatch(/^[0-9a-f]{32}$/);
    expect(b, "the same argv, the same hash").toBe(a);
    expect(c).not.toBe(a);
    const results = r.nodes.filter((n) => n.kind === "toolResult");
    expect(results.map((x) => [x.callId === calls[results.indexOf(x)]!.callId, x.ok, x.code])).toEqual([
      [true, false, "CAPTION_OVERFLOW"],
      [true, true, undefined],
      [true, false, "ITEM_NOT_FOUND"],
      [true, true, undefined],
    ]);
    expect(r.nodes.filter((n) => n.kind === "usage")).toHaveLength(2);
    expect(r.approvals).toEqual([]);
    // The large result is a blob: still read, still reduced to its outcome.
    const blobs = db((d) => d.prepare("SELECT COUNT(*) AS n FROM nodes WHERE sessionId = ? AND blobRef IS NOT NULL").get(ids.calls!) as { n: number });
    expect(blobs.n).toBe(1);
  });

  it("reads inline and split v2 tool calls (#322)", () => {
    const calls = records.split!.nodes.filter((n) => n.kind === "toolCall");
    expect(calls.map((c) => [c.tool, c.fin?.command])).toEqual([
      ["fin", "caption.set-text"],
      ["fin", "caption.set-text"],
    ]);
    expect(calls[0]!.fin?.argvHash).toMatch(/^[0-9a-f]{32}$/);
    expect(calls[1]!.fin?.argvHash, "the split call's argv is read back from its blob").toBe(calls[0]!.fin?.argvHash);
    const rows = db((d) => d.prepare("SELECT payload, blobRef FROM nodes WHERE sessionId = ? AND kind = 'toolCall' ORDER BY seq").all(ids.split!) as Array<{ payload: string; blobRef: string | null }>);
    expect(rows.map((r) => [(JSON.parse(r.payload) as { v?: number }).v, r.blobRef !== null])).toEqual([
      [2, false],
      [2, true],
    ]);
  });

  it("reads a budget stop and its card", () => {
    const r = records.budget!;
    expect(r.session).toMatchObject({ status: "interrupted", statusReason: "BUDGET_EXCEEDED" });
    expect(r.runs.at(-1)?.stopReason).toBe("BUDGET_EXCEEDED");
    expect(r.nodes.filter((n) => n.kind === "error").map((n) => n.code)).toEqual(["BUDGET_EXCEEDED"]);
    expect(r.approvals).toEqual([{ kind: "budget", status: "open" }]);
  });

  it("reads a provider failure's code, not its message", () => {
    const r = records.overloaded!;
    expect(r.session).toMatchObject({ status: "interrupted", statusReason: "PROVIDER_OVERLOADED" });
    expect(r.nodes.filter((n) => n.kind === "error").map((n) => n.code)).toEqual(["PROVIDER_OVERLOADED"]);
  });

  it("pinned_columns", () => {
    // What 7H reads exists; the store may add columns and kinds, never take these away.
    expect(missingColumns(server!.serverData)).toEqual([]);
    const kinds = db((d) => (d.prepare("SELECT DISTINCT kind FROM nodes").all() as Array<{ kind: string }>).map((k) => k.kind));
    for (const k of READ_NODE_KINDS) expect(kinds, k).toContain(k);
    expect(Object.keys(READ_COLUMNS).sort()).toEqual(["approvals", "nodes", "session_tx_outcomes", "session_txs"]);
    // A store that lost one is named, column by column.
    const old = join(tmp, "old");
    mkdirSync(old);
    const d = new DatabaseSync(join(old, "control.db"));
    d.exec(
      "CREATE TABLE nodes (sessionId TEXT, seq INTEGER, kind TEXT, payload TEXT, blobRef TEXT); " +
        "CREATE TABLE session_txs (sessionId TEXT, callId TEXT, attribution TEXT, at INTEGER, txId TEXT, extra TEXT); " +
        "CREATE TABLE session_tx_outcomes (sessionId TEXT, seq INTEGER, via TEXT, verdict TEXT, by TEXT);",
    );
    d.close();
    const missing = missingColumns(old);
    expect(missing).toContain("nodes.callId");
    expect(missing).toContain("approvals.by");
    expect(missing).not.toContain("session_txs.callId");
  });
});
