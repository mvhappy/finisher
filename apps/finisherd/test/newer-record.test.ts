// A record one model version up (arch D39, plan arch-schema9 Task 3 point 6, server side): the
// op stream's reads (`opsSince`, the registry's `subscribe`) and the `applied` event of its import
// serve the record's stored JSON, so an op or a member this Finisher does not know reaches
// clients as the newer writer wrote it (TS readers skip unknown members, #299). The record is
// synthetic (`schemaVersion = SCHEMA_VERSION + 1`, floor `SCHEMA_VERSION`): a newer writer's
// segment planted in the folder after the project's own, as fin-store's `tests/additive.rs` does.
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { SCHEMA_VERSION } from "@finisher/core-types";
import type { FinError } from "@finisher/contracts";
import { blake3Hex, Engine } from "@finisher/fin-node";
import { Effect, Exit, Scope, Stream } from "effect";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { makeProjectRegistry } from "../src/projects.ts";

let tmp: string;
let dir: string;
let serverData: string;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-newer-"));
  dir = join(tmp, "P");
  serverData = join(tmp, "sd");
});

afterEach(() => rmSync(tmp, { recursive: true, force: true }));

/** CRC-32C (Castagnoli, reflected), as a segment's trailer holds it. */
function crc32c(b: Uint8Array): number {
  let c = ~0;
  for (const byte of b) {
    c ^= byte;
    for (let k = 0; k < 8; k++) c = c & 1 ? (c >>> 1) ^ 0x82f63b78 : c >>> 1;
  }
  return ~c >>> 0;
}

const SEGMENTS = (): string => join(dir, ".finisher", "segments", "main");

/**
 * The project's one exported segment, then a newer writer's after it: a marker with a member
 * this reader does not know and an op it does not know, at `SCHEMA_VERSION + 1`, floor
 * `SCHEMA_VERSION`. Returns the newer record as stored.
 */
function plantNewer(): Record<string, unknown> {
  const [name] = readdirSync(SEGMENTS());
  const lines = readFileSync(join(SEGMENTS(), name!), "utf8").trimEnd().split("\n");
  const header = JSON.parse(lines[0]!) as Record<string, unknown>;
  const last = lines.at(-2)!;
  const prev = JSON.parse(lines.at(-1)!) as { hash: string };
  const own = JSON.parse(last) as { seq: number; bindings: Record<string, string> };
  const tag = Object.values(own.bindings)[0]!.split("_")[1]!;
  const seq = own.seq + 1;
  const marker = `m${seq}_${tag}`;
  const ops = (id: string) => [
    { op: "marker.add", id, timeline: "tl1", at: String(seq), label: `m${seq}`, novel: true },
    { op: "future.op", target: "tl1" },
  ];
  const record = {
    txId: `newer-${seq}`,
    seq,
    kind: "edit",
    schemaVersion: SCHEMA_VERSION + 1,
    minSchemaVersion: SCHEMA_VERSION,
    parentHash: `blake3:${blake3Hex(Buffer.from(last))}`,
    author: "newer",
    committedAt: 1_700_000_000_000,
    intent: { txId: `newer-${seq}`, author: "newer", branch: "main", baseRev: seq - 1, schemaVersion: SCHEMA_VERSION + 1, ops: ops("$m") },
    resolved: ops(marker),
    inverse: [{ op: "marker.remove", marker }],
    bindings: { $m: marker },
  };
  const head = { ...header, writerId: "someone-newer", firstSeq: seq, lastSeq: seq, prevSegmentHash: prev.hash, opSchemaVersions: [SCHEMA_VERSION + 1, SCHEMA_VERSION + 1], createdAt: 0 };
  const body = Buffer.from(`${JSON.stringify(head)}\n${JSON.stringify(record)}\n`);
  const hash = blake3Hex(body);
  const trailer = `${JSON.stringify({ crc32c: crc32c(body).toString(16).padStart(8, "0"), hash: `blake3:${hash}` })}\n`;
  const pad = (n: number, w: number) => String(n).padStart(w, "0");
  writeFileSync(join(SEGMENTS(), `${pad(Number(header.epoch), 8)}-${pad(seq, 12)}-${pad(seq, 12)}-${hash.slice(0, 12)}.fseg`), Buffer.concat([body, Buffer.from(trailer)]));
  return record;
}

/** A project with one marker of its own, exported and closed, then the newer segment. */
async function projectWithNewer(): Promise<Record<string, unknown>> {
  const e = await Engine.create(serverData, dir, "P", "25");
  await e.commit(JSON.stringify({ txId: "own-1", author: "test", branch: "main", baseRev: 0, schemaVersion: SCHEMA_VERSION, ops: [{ op: "marker.add", id: "$m", timeline: "tl1", at: "0", label: "m0" }] }));
  await e.close();
  return plantNewer();
}

/** What a served record must show: the newer writer's tx as stored, unknown op and member included. */
function expectServedAsStored(tx: unknown, stored: Record<string, unknown>): void {
  const intent = stored.intent as { ops: unknown[] };
  expect(tx).toMatchObject({ txId: stored.txId, author: "newer", schemaVersion: SCHEMA_VERSION + 1 });
  expect((tx as { ops: unknown[] }).ops).toEqual(intent.ops);
}

describe("a newer record's stored JSON (arch-schema9 Task 3 point 6)", () => {
  test("ops_since_and_the_applied_event_serve_it_as_stored", async () => {
    const stored = await projectWithNewer();
    const e = await Engine.open(serverData, dir);
    try {
      const events: Array<{ type?: string; tx?: { rev?: number; tx?: unknown } }> = [];
      e.onEvent((json) => void events.push(JSON.parse(json) as never));
      // Imported at open: the event was buffered until the callback came.
      for (let t0 = Date.now(); !events.some((v) => v.type === "applied"); ) {
        if (Date.now() - t0 > 10_000) throw new Error(`no applied event: ${JSON.stringify(events)}`);
        await new Promise((r) => setTimeout(r, 20));
      }
      const applied = events.find((v) => v.type === "applied")!;
      expect(applied.tx?.rev).toBe(2);
      expectServedAsStored(applied.tx?.tx, stored);
      const ops = JSON.parse(await e.opsSince("main", 0)) as Array<{ rev: number; tx: { schemaVersion: number; ops: unknown[] } }>;
      expect(ops.map((o) => o.rev)).toEqual([1, 2]);
      // The project's own record at its version, decoded; the newer one as written.
      expect(ops[0]!.tx.schemaVersion).toBe(SCHEMA_VERSION);
      expectServedAsStored(ops[1]!.tx, stored);
      // What this reader built from it holds the marker it knows, none of the rest.
      const snap = await e.snapshot("main");
      expect(snap).toContain(`"${(stored.bindings as Record<string, string>).$m}"`);
      expect(snap).not.toContain("novel");
    } finally {
      await e.close();
    }
  });

  test("the_op_stream_replays_it_as_stored", async () => {
    const stored = await projectWithNewer();
    const scope = Effect.runSync(Scope.make());
    try {
      const r = await Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(serverData)));
      const run = <A>(x: Effect.Effect<A, FinError>) => Effect.runPromise(x);
      const { projectId } = await run(r.open(dir));
      const got = await run(Stream.runCollect(Stream.take(r.subscribe(projectId, "main", 0), 2)));
      const records = [...got];
      expect(records.map((c) => c.rev)).toEqual([1, 2]);
      expectServedAsStored(records[1]!.tx, stored);
    } finally {
      await Effect.runPromise(Scope.close(scope, Exit.void));
    }
  });
});
