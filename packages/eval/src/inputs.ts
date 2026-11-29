// The injected inputs of one key (plan 7H Decision 16), for what a final snapshot does not hold,
// read from the eval server after the session and written beside the snapshot:
//
// - `history.json`: `fin log` of the session branch, every page (`next` null at the end), as
//   `crates/fin-eval/src/checks_inputs.rs` `HistoryInput` reads it.
// - `layouts.json`: per caption item of the final snapshot, its layout at the block's midpoint
//   from `fin eval frame` (the server's measurer, with the fonts the eval server has): `{layout}`,
//   or `{layout: null, unmeasured}` with the reason `eval.frame` gave. The eval server fetches no
//   fonts: only the run's task fonts (`fonts.ts`, copied into its cache before it starts) measure;
//   a block in any other font is unmeasured, and a `noOverflow` check fails closed on it. A block `eval.frame` does not draw at its midpoint
//   (disabled, hidden by a solo) is unmeasured `noMeasurer`.
// - `words.json`: the task's word table, when it has one from a fixture (Decision 5), and
//   `reference.json`, the task's reference: both with the key's tag in every string, as the
//   task is (a table names the project's assets, `a1_<tag>`). A table from the project's 8C
//   transcript is not built: Task 12's tasks take their tables from the corpora.
import { readFileSync, renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { RunRecord, Score } from "./generated/eval-types.ts";
import type { ServerRef } from "./server.ts";
import { runFin } from "./setup.ts";
import { withTag } from "./tag.ts";

export class InputError extends Error {
  readonly code = "EVAL_INPUT";
  constructor(message: string) {
    super(message);
    this.name = "InputError";
  }
}

/** Writes `value` as `<dir>/<name>` through a temp file, so a crash never leaves half a file. */
export function writeJson(dir: string, name: string, value: unknown): string {
  const file = join(dir, name);
  writeFileSync(`${file}.tmp`, `${JSON.stringify(value)}\n`);
  renameSync(`${file}.tmp`, file);
  return file;
}

interface FinCtx {
  readonly fin: string;
  readonly server: ServerRef;
  readonly projectDir: string;
}

function finJson(c: FinCtx, argv: readonly string[]): Record<string, unknown> {
  const r = runFin(c.fin, c.server, c.projectDir, argv);
  if (r.status !== 0 || r.json === null || typeof r.json !== "object") {
    const code = (r.json as { error?: { code?: unknown } } | undefined)?.error?.code;
    throw new InputError(`fin ${argv.slice(0, 2).join(" ")} exited ${r.status}${typeof code === "string" ? ` (${code})` : ""}`);
  }
  return r.json as Record<string, unknown>;
}

/** `fin log` of `branch`, every page, newest first. */
export function readHistory(c: FinCtx, branch: string): { branch: string; records: unknown[]; next: null } {
  const records: unknown[] = [];
  let before: number | undefined;
  for (let page = 0; page < 10_000; page++) {
    const doc = finJson(c, ["log", "--branch", branch, "--limit", "100", ...(before === undefined ? [] : ["--before", String(before)])]);
    const list = Array.isArray(doc.records) ? doc.records : [];
    records.push(...list);
    if (doc.next === null || doc.next === undefined || list.length === 0) return { branch, records, next: null };
    const oldest = (list.at(-1) as { rev?: unknown }).rev;
    if (typeof oldest !== "number") throw new InputError("fin log: a record without a rev");
    before = oldest;
  }
  throw new InputError("fin log: too many pages");
}

/** `a/b` (or an integer) as a numerator and denominator. */
function rational(s: unknown): [bigint, bigint] {
  if (typeof s !== "string" || !/^-?\d+(\/\d+)?$/.test(s)) throw new InputError(`not a rational: ${JSON.stringify(s)}`);
  const [n, d] = s.split("/");
  return [BigInt(n!), BigInt(d ?? "1")];
}

/** `start + duration / 2`, as `n/d`. */
export function midpoint(start: unknown, duration: unknown): string {
  const [sn, sd] = rational(start);
  const [dn, dd] = rational(duration);
  const num = sn * dd * 2n + dn * sd;
  const den = sd * dd * 2n;
  const g = (a: bigint, b: bigint): bigint => (b === 0n ? (a < 0n ? -a : a) : g(b, a % b));
  const k = g(num, den);
  return `${num / k}/${den / k}`;
}

interface Layer {
  readonly item?: string;
  readonly caption?: { readonly layout?: unknown; readonly unmeasured?: unknown };
  readonly children?: readonly Layer[];
}

const findLayer = (layers: readonly Layer[], id: string): Layer | undefined => {
  for (const l of layers) {
    if (l.item === id) return l;
    const inChild = l.children === undefined ? undefined : findLayer(l.children, id);
    if (inChild) return inChild;
  }
  return undefined;
};

interface ProjectShape {
  readonly timelines?: ReadonlyArray<{ readonly id: string; readonly tracks?: ReadonlyArray<{ readonly items?: ReadonlyArray<{ readonly id: string; readonly kind: string; readonly start: unknown; readonly duration: unknown }> }> }>;
}

/** Every caption item of `snapshot`'s timelines measured at its midpoint on `branch`. */
export function readLayouts(c: FinCtx, branch: string, snapshot: unknown): { blocks: Record<string, unknown> } {
  const blocks: Record<string, unknown> = {};
  for (const tl of (snapshot as ProjectShape).timelines ?? []) {
    for (const track of tl.tracks ?? []) {
      for (const item of track.items ?? []) {
        if (item.kind !== "caption") continue;
        const plan = finJson(c, ["eval", "frame", "--at", midpoint(item.start, item.duration), "--branch", branch, "--timeline", tl.id]);
        const layer = findLayer(((plan.plan as { layers?: Layer[] } | undefined)?.layers as Layer[] | undefined) ?? [], item.id);
        const cap = layer?.caption;
        if (cap === undefined) blocks[item.id] = { layout: null, unmeasured: { reason: "noMeasurer", keys: [] } };
        else if (cap.layout !== null && cap.layout !== undefined) blocks[item.id] = { layout: cap.layout };
        else blocks[item.id] = { layout: null, unmeasured: cap.unmeasured ?? { reason: "noMeasurer", keys: [] } };
      }
    }
  }
  return { blocks };
}

/** `<dir>/<name>`: `file`'s JSON with `<tag>` as `tag` in every string (as it is without one). */
function writeTagged(dir: string, name: string, file: string, tag: string | undefined): string {
  const v = JSON.parse(readFileSync(file, "utf8")) as unknown;
  const to = join(dir, name);
  writeFileSync(`${to}.tmp`, `${JSON.stringify(tag === undefined ? v : withTag(v, tag))}\n`);
  renameSync(`${to}.tmp`, to);
  return to;
}

/** The task's word table (a cached fixture file) as `<dir>/words.json`, with the key's tag. */
export const writeWords = (dir: string, wordsFile: string, tag: string | undefined): string => writeTagged(dir, "words.json", wordsFile, tag);

/** The task's reference as `<dir>/reference.json`, with the key's tag. */
export const writeReference = (dir: string, referenceFile: string, tag: string | undefined): string => writeTagged(dir, "reference.json", referenceFile, tag);

/** The `Process` of a result no session scored (an infra stop, a skip). */
export const emptyProcess = (stopReason?: string): Score["process"] => ({
  success: false,
  modelCalls: 0,
  toolCalls: 0,
  finErrors: {},
  retries: 0,
  undos: 0,
  tokens: 0,
  wallMs: 0,
  approvalsAsked: 0,
  budgetStop: false,
  ...(stopReason === undefined ? {} : { stopReason }),
});

/**
 * The session id of a refused start's record, or of a server crash during the start: no session
 * id came back, but the guard counted one before the start, so its stop rules count this result
 * (`guard.ts` `ranSession`); `"none"` otherwise.
 */
export const REFUSED_SESSION = "refused";

/** A record for an infra result without a session's record (setup failed, the server crashed, the start was refused): its code, nothing else. */
export const infraRecord = (harness: string, code: string, sessionId?: string): RunRecord => {
  const now = Date.now();
  return {
    v: 1,
    session: { id: sessionId ?? "none", harness, provider: "none", status: "ended", statusReason: code, createdAt: now, endedAt: now, usage: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0, reasoning: 0, moneyMicros: 0 } },
    runs: [],
    nodes: [],
    txs: [],
    outcomes: [],
    approvals: [],
  };
};
