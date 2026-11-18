// The run record (plan 7H Decisions 9, 15): one session's process data, from `agent.session.get`
// (the session and its runs) and a read-only read of the eval server's `control.db` (`nodes`,
// `session_txs`, `session_tx_outcomes`, `approvals`), as `scripts/e2e/agent-lib.mjs` reads it.
//
// The record holds kinds, codes, call ids, counts and keyed hashes, never text: no prompt, model
// output, tool input or output, message, title or path. Payloads are read only to take out a
// tool's name, a `fin` call's command words and argv hash, a result's outcome and an error's
// code, and every string that enters the record must be a plain name, a code or a hash (`NAME`):
// anything else becomes `other`. "The same `fin` command" is the same argv hash; the hash is an
// HMAC under a key drawn per record and never stored, so equal argvs compare equal within one
// record and no hash can be turned back into its text. `fin-eval` (`process.rs`) turns the
// record into the process metrics; its type is generated from that crate.
import { createHmac, randomBytes } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { basename, join } from "node:path";
import { DatabaseSync } from "node:sqlite";
import type { RecordApproval, RecordNode, RecordOutcome, RecordRun, RecordSession, RecordTx, RunRecord } from "./generated/eval-types.ts";

export const RECORD_VERSION = 1;

/**
 * The `control.db` columns this module reads, per table. The store only grows (agreed with the
 * agent runtime, 2026-11-18), so the schema test asserts these exist, never an exact set.
 */
export const READ_COLUMNS = {
  nodes: ["sessionId", "seq", "kind", "callId", "payload", "blobRef"],
  session_txs: ["sessionId", "callId", "attribution", "at", "txId"],
  session_tx_outcomes: ["sessionId", "seq", "via", "verdict", "by"],
  approvals: ["id", "sessionId", "kind", "status", "decision", "by", "requestedAt"],
} as const satisfies Record<string, readonly string[]>;

/** The node kinds the metrics count: model calls, tool calls and results, errors. */
export const READ_NODE_KINDS = ["usage", "toolCall", "toolResult", "error"] as const;

/** The parts of `agent.session.get`'s answer the record reads. */
export interface SessionView {
  readonly session: {
    readonly id: string;
    readonly harness: string;
    readonly provider: string;
    readonly status: string;
    readonly statusReason?: string;
    readonly createdAt: number;
    readonly endedAt?: number;
    readonly usage: {
      readonly input: number;
      readonly output: number;
      readonly cacheRead: number;
      readonly cacheWrite: number;
      readonly reasoning: number;
      readonly moneyMicros: number;
      readonly costBasis?: string;
    };
  };
  readonly runs: ReadonlyArray<{
    readonly seq: number;
    readonly trigger: string;
    readonly status: string;
    readonly startedAt: number;
    readonly endedAt?: number;
    readonly stopReason?: string;
  }>;
}

export interface RecordOptions {
  /** The argv hash's key; a fresh random one per record when absent (tests may fix it). */
  readonly hashKey?: Uint8Array;
}

/** A plain name, a code or a hash: the only strings a record holds. */
const NAME = /^[A-Za-z0-9][A-Za-z0-9_.:-]{0,63}$/;
const CODE = /^[A-Z][A-Z0-9_]{1,63}$/;
const SESSION_ID = /^[0-9A-Za-z_-]{1,64}$/;
const BLOB_REF = /^[0-9a-f]{64}$/;
/** `fin`'s error answer inside a tool's text output (a CLI's shell tool). */
const FIN_ERROR_IN_TEXT = /"error"\s*:\s*\{[^{}]*?"code"\s*:\s*"([A-Z][A-Z0-9_]{1,63})"/;
/** The answering principals' kinds (contracts `PrincipalKind`); `by` is stored as `<kind>:<id>`. */
const PRINCIPAL_KINDS = new Set(["anonymous", "local", "console", "device", "agent", "mcp", "plugin"]);

const name = (s: unknown): string | undefined => (typeof s !== "string" ? undefined : NAME.test(s) ? s : "other");
const opt = <K extends string, V>(k: K, v: V | undefined): { [P in K]?: V } => (v === undefined ? {} : ({ [k]: v } as { [P in K]: V }));
const obj = (v: unknown): Record<string, unknown> | undefined => (v !== null && typeof v === "object" && !Array.isArray(v) ? (v as Record<string, unknown>) : undefined);
const count = (n: unknown): number => (typeof n === "number" && Number.isFinite(n) && n >= 0 ? Math.floor(n) : 0);

/** The `"<table>.<column>"` names of `READ_COLUMNS` the server's `control.db` lacks. */
export function missingColumns(serverData: string): string[] {
  return withDb(serverData, (db) => {
    const missing: string[] = [];
    for (const [table, columns] of Object.entries(READ_COLUMNS)) {
      const have = new Set((db.prepare(`PRAGMA table_info(${table})`).all() as Array<{ name: string }>).map((c) => c.name));
      for (const c of columns) if (!have.has(c)) missing.push(`${table}.${c}`);
    }
    return missing;
  });
}

/** The record of `sessionId`: `get` answers `agent.session.get` for it (the console's read). */
export async function readRecord(get: (sessionId: string) => Promise<SessionView>, serverData: string, sessionId: string, options: RecordOptions = {}): Promise<RunRecord> {
  return recordOf(await get(sessionId), serverData, options);
}

/** The record of the session `view` shows, its rows read from `<serverData>/control.db`. */
export function recordOf(view: SessionView, serverData: string, options: RecordOptions = {}): RunRecord {
  const missing = missingColumns(serverData);
  if (missing.length > 0) throw new Error(`control.db lacks what the run record reads: ${missing.join(", ")}`);
  const id = view.session.id;
  if (!SESSION_ID.test(id)) throw new Error("a session id is a plain name");
  const key = options.hashKey ?? randomBytes(32);
  return withDb(serverData, (db) => ({
    v: RECORD_VERSION,
    session: sessionOf(view.session),
    runs: [...view.runs].sort((a, b) => a.seq - b.seq).map(runOf),
    nodes: (db.prepare("SELECT seq, kind, callId, payload, blobRef FROM nodes WHERE sessionId = ? ORDER BY seq").all(id) as unknown as NodeRow[]).map((n) =>
      nodeOf(n, () => payloadOf(serverData, id, n), key),
    ),
    txs: (db.prepare("SELECT callId, attribution FROM session_txs WHERE sessionId = ? ORDER BY at, txId").all(id) as Array<{ callId: string | null; attribution: string }>).map(
      (t): RecordTx => ({ ...opt("callId", t.callId === null ? undefined : name(t.callId)), attribution: name(t.attribution) ?? "other" }),
    ),
    outcomes: (db.prepare("SELECT via, verdict, by FROM session_tx_outcomes WHERE sessionId = ? ORDER BY seq").all(id) as Array<Record<string, string>>).map(
      (o): RecordOutcome => ({ via: name(o.via) ?? "other", verdict: name(o.verdict) ?? "other", by: name(o.by) ?? "other" }),
    ),
    approvals: (db.prepare("SELECT kind, status, decision, by FROM approvals WHERE sessionId = ? ORDER BY requestedAt, id").all(id) as Array<Record<string, string | null>>).map(
      (a): RecordApproval => ({
        kind: name(a.kind) ?? "other",
        status: name(a.status) ?? "other",
        ...opt("decision", a.decision === null ? undefined : name(a.decision)),
        ...opt("by", a.by === null ? undefined : byOf(a.by!)),
      }),
    ),
  }));
}

function withDb<T>(serverData: string, f: (db: DatabaseSync) => T): T {
  const file = join(serverData, "control.db");
  if (!existsSync(file)) throw new Error(`no control.db in ${serverData}`);
  const db = new DatabaseSync(file, { readOnly: true });
  try {
    return f(db);
  } finally {
    db.close();
  }
}

function sessionOf(s: SessionView["session"]): RecordSession {
  const u = s.usage;
  return {
    id: s.id,
    harness: name(s.harness) ?? "other",
    provider: name(s.provider) ?? "other",
    status: name(s.status) ?? "other",
    ...opt("statusReason", name(s.statusReason)),
    createdAt: count(s.createdAt),
    ...opt("endedAt", s.endedAt === undefined ? undefined : count(s.endedAt)),
    usage: {
      input: count(u.input),
      output: count(u.output),
      cacheRead: count(u.cacheRead),
      cacheWrite: count(u.cacheWrite),
      reasoning: count(u.reasoning),
      moneyMicros: count(u.moneyMicros),
      ...opt("costBasis", name(u.costBasis)),
    },
  };
}

function runOf(r: SessionView["runs"][number]): RecordRun {
  return {
    seq: count(r.seq),
    trigger: name(r.trigger) ?? "other",
    status: name(r.status) ?? "other",
    startedAt: count(r.startedAt),
    ...opt("endedAt", r.endedAt === undefined ? undefined : count(r.endedAt)),
    ...opt("stopReason", name(r.stopReason)),
  };
}

/** `console:<id>` → `console`; a value no principal wrote (`harness`) stays as it is. */
function byOf(by: string): string {
  const i = by.indexOf(":");
  if (i > 0 && PRINCIPAL_KINDS.has(by.slice(0, i))) return by.slice(0, i);
  return name(by) ?? "other";
}

interface NodeRow {
  seq: number;
  kind: string;
  callId: string | null;
  payload: string | null;
  blobRef: string | null;
}

/** A node's payload, inline or from its blob beside the session; undefined when unreadable. */
function payloadOf(serverData: string, sessionId: string, n: NodeRow): unknown {
  try {
    if (n.payload !== null) return JSON.parse(n.payload);
    if (n.blobRef === null || !BLOB_REF.test(n.blobRef)) return undefined;
    return JSON.parse(readFileSync(join(serverData, "agents", sessionId, "blobs", n.blobRef), "utf8"));
  } catch {
    return undefined;
  }
}

function nodeOf(n: NodeRow, payload: () => unknown, key: Uint8Array): RecordNode {
  const base: RecordNode = { seq: count(n.seq), kind: name(n.kind) ?? "other", ...opt("callId", n.callId === null ? undefined : name(n.callId)) };
  if (n.kind === "toolCall") {
    const p = obj(payload());
    const tool = typeof p?.tool === "string" ? p.tool : undefined;
    const argv = tool === undefined ? undefined : finArgv(tool, p?.input);
    return {
      ...base,
      ...opt("tool", name(tool)),
      ...opt("fin", argv === undefined ? undefined : { ...opt("command", commandOf(argv)), argvHash: createHmac("sha256", key).update(JSON.stringify(argv)).digest("hex").slice(0, 32) }),
    };
  }
  if (n.kind === "toolResult") {
    const p = obj(payload());
    const ok = typeof p?.ok === "boolean" ? p.ok : undefined;
    // A result is `{ok, output}`; a synthetic one (recovery) is the error shape itself.
    const code = ok === false ? resultCode(p !== undefined && "output" in p ? p.output : p) : undefined;
    return { ...base, ...opt("ok", ok), ...opt("code", code) };
  }
  if (n.kind === "error") {
    const code = obj(payload())?.code;
    return { ...base, ...opt("code", typeof code === "string" ? (CODE.test(code) ? code : "OTHER") : undefined) };
  }
  return base;
}

/**
 * The argv after `fin` of a call that runs it: the built-in (and fake) `fin` tool's `{argv}`, or
 * a CLI's shell tool whose command (`{command}` text, or an argv such as `["bash", "-lc", "…"]`)
 * starts with `fin`. Text is split on whitespace: equal text, equal argv.
 */
function finArgv(tool: string, input: unknown): string[] | undefined {
  const i = obj(input);
  if (tool === "fin") {
    const argv = i?.argv;
    return Array.isArray(argv) && argv.every((a) => typeof a === "string") ? (argv as string[]) : undefined;
  }
  const cmd = i?.command ?? i?.cmd;
  let words: string[] | undefined;
  if (typeof cmd === "string") words = cmd.trim().split(/\s+/);
  else if (Array.isArray(cmd) && cmd.every((a) => typeof a === "string")) {
    const shell = cmd.length === 3 && /^-l?c$/.test(cmd[1] as string);
    words = shell ? (cmd[2] as string).trim().split(/\s+/) : (cmd as string[]);
  }
  if (words === undefined || words.length === 0) return undefined;
  const first = words[0]!;
  return first === "fin" || basename(first) === "fin" || basename(first) === "fin.exe" ? words.slice(1) : undefined;
}

/** The command words of an argv (`["item", "trim", "c1"]` → `item.trim`), as the journal names them. */
function commandOf(argv: readonly string[]): string | undefined {
  const words: string[] = [];
  for (const a of argv) {
    if (a.startsWith("-") || !/^[a-z][a-zA-Z0-9-]*$/.test(a) || words.length === 2) break;
    words.push(a);
  }
  return words.length === 0 ? undefined : words.join(".");
}

/**
 * A failed result's code: the error shape's (`code`), the tool's (`error.code`: a timeout, an
 * interrupt), `fin`'s own answer (`stdout.error.code`), or `fin`'s answer inside a CLI's text
 * output. A value that is not a code is `OTHER`; none found leaves it absent.
 */
function resultCode(output: unknown): string | undefined {
  const o = obj(output);
  for (const c of [o?.code, obj(o?.error)?.code, obj(o?.stdout)?.error === undefined ? undefined : obj(obj(o?.stdout)?.error)?.code]) {
    if (typeof c === "string") return CODE.test(c) ? c : "OTHER";
  }
  const text =
    typeof output === "string"
      ? output
      : Array.isArray(output)
        ? output.map((b) => (typeof b === "string" ? b : typeof obj(b)?.text === "string" ? (obj(b)!.text as string) : "")).join("\n")
        : typeof o?.stdout === "string"
          ? o.stdout
          : undefined;
  return text === undefined ? undefined : FIN_ERROR_IN_TEXT.exec(text)?.[1];
}
