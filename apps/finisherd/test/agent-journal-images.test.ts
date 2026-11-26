// Images as blobs in the agent-trace store (#329; agent spec §12.4): an image a model was given
// (a `data:image/png|webp;base64,…` URL in the request) is stored once, as a blob of its decoded
// bytes, and the turn's delta (`v: 2`) keeps the text around it in chunks; the replay splices
// the base64 back and the body still checks against `bodyBlake3`. Turns without images stay
// `v: 1`, byte for byte.
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { BlobRef, Body } from "@finisher/core-types";
import { blake3Hex } from "@finisher/fin-node";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { chatBody, type InputBlock, type ModelRequest } from "../src/agent/builtin/request.ts";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { AgentJournal, type JournalSink } from "../src/agent/journal.ts";
import { BLOB_MAX, type BlobSink, hashOf, type MessagesDelta, type ReplayTurn, replayBodies, splitRequest, turnContent } from "../src/agent/journal-content.ts";
import { agentEntries, blobBytes, blobFiles, content, EMPTY_STORE, type Entry, flush, openStores, type Stores, session, usage } from "./support/agent-journal.ts";

let dir: string;
const cleanups: (() => Promise<void> | void)[] = [];

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "agent-journal-images-"));
});

afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
  rmSync(dir, { recursive: true, force: true });
});

function stores(traceTest?: { maxTotalBytes?: number; maxFileBytes?: number }): Stores {
  const s = openStores(dir, { diagnostics: "on", training: "on" }, traceTest);
  cleanups.push(() => s.close());
  return s;
}

const of = (es: Entry[], kind: string) => es.filter((e) => e.kind === kind);
const turnsOf = () => of(agentEntries(dir, "agent-traces"), "agent.turn");

const SIG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
/** A PNG as the journal sees one: the signature, then `n - 8` bytes. */
const png = (n: number, fill: number) => Buffer.concat([SIG, Buffer.alloc(n - 8, fill)]);
/** A WebP as the journal sees one: `RIFF`, a size, `WEBP`, then bytes. */
const webp = (n: number, fill: number) => {
  const b = Buffer.alloc(n, fill);
  b.write("RIFF", 0, "latin1");
  b.writeUInt32LE(n - 8, 4);
  b.write("WEBP", 8, "latin1");
  return b;
};
const block = (bytes: Buffer, mediaType = "image/png"): InputBlock => ({ type: "image", mediaType, data: bytes.toString("base64") });
const shown = (...blocks: InputBlock[]): ModelRequest["messages"][number] => ({ role: "user", content: [...blocks, { type: "text", text: "the frames" }] });

const req = (messages: ModelRequest["messages"]): ModelRequest => ({
  system: "You are the editor. Use fin.",
  tools: [{ name: "fin", description: "Run fin.", parameters: { type: "object", properties: { argv: { type: "array" } } } }],
  messages,
  model: "anthropic/claude-sonnet-5.5",
  maxTokens: 1000,
});
const body = (r: ModelRequest) => JSON.stringify(chatBody(r, { preset: "openrouter", caching: "none" }));
const USER = { role: "user", content: [{ type: "text", text: "look at the intro" }] } as const;
const CALLED = { role: "assistant", toolCalls: [{ id: "call_1", name: "fin", arguments: '{"argv":["look","0"]}' }] } as const;
const RESULT = { role: "tool", toolCallId: "call_1", content: '{"frames":[]}' } as const;
const SAID = { role: "assistant", text: "Looked." } as const;
const RUN = "01JR0000000000000000000001";
const RESPONSE = { chunks: [{ choices: [{ delta: { content: "ok" } }] }], stopReason: "endTurn", latencyMs: 5 };

const newJournal = (s: Stores, traces: JournalSink = s.traces) => {
  const clock = manualClock();
  return new AgentJournal({ diagnostics: s.diag, traces, store: EMPTY_STORE, ids: systemIds(clock), clock });
};

/** Records each request as a turn of `RUN` (`purpose` per turn), flushing after each. */
async function record(s: Stores, j: AgentJournal, requests: string[], opts: { purpose?: (i: number) => "compaction" | undefined; mid?: (i: number) => void } = {}) {
  const ss = session();
  for (const [i, request] of requests.entries()) {
    const p = opts.purpose?.(i);
    j.capture({ session: ss, runId: RUN, request, response: { ...RESPONSE, ...(p === undefined ? {} : { purpose: p }) } });
    opts.mid?.(i);
    j.turn({ session: ss, runId: RUN, usage: usage() });
    await flush(s);
  }
}

/** The trace store's turns with content, as the replay reads them (image blobs read back raw). */
function replayInput(): ReplayTurn[] {
  return turnsOf()
    .filter((t) => t.payload.messagesDelta !== undefined)
    .map((t) => ({
      turnId: t.payload.turnId,
      delta: content(dir, t.payload.messagesDelta) as MessagesDelta,
      system: JSON.stringify(content(dir, t.payload.system)),
      tools: JSON.stringify(content(dir, t.payload.tools)),
      bodyBlake3: t.payload.bodyBlake3,
      images: ((t.payload.images ?? []) as BlobRef[]).map((r) => blobBytes(dir, r)),
    }));
}

/** A trace sink over `t` whose blobs of `media` are refused while `refuse()` holds. */
function refusing(t: JournalSink, refuse: (media: string) => boolean): JournalSink {
  return {
    get enabled() {
      return t.enabled;
    },
    get training() {
      return t.training;
    },
    record: (...a) => t.record(...a),
    recordsProject: (p) => t.recordsProject(p),
    attachBlob: (b, m) => (refuse(m) ? undefined : t.attachBlob(b, m)),
  };
}

/** A sink in memory: what `turnContent` attached, keyed by an unkeyed BLAKE3. */
function memorySink() {
  const blobs = new Map<string, { bytes: Uint8Array; mediaType: string }>();
  const calls: string[] = [];
  const sink: BlobSink = {
    attachBlob(bytes, mediaType) {
      const hash = `kb:${blake3Hex(Buffer.from(bytes))}`;
      blobs.set(hash, { bytes: new Uint8Array(bytes), mediaType });
      calls.push(mediaType);
      return { blob: { hash, bytes: bytes.length, mediaType } as BlobRef };
    },
  };
  const json = (b: Body): unknown => ("inline" in b ? b.inline : JSON.parse(Buffer.from(blobs.get(b.blob.hash)!.bytes).toString("utf8")));
  return { sink, blobs, calls, json };
}

describe("images become blobs", () => {
  test("a 3 MiB PNG turn: one image/png blob of the decoded bytes, a small v2 delta, not truncated; it replays to bodyBlake3", async () => {
    const s = stores();
    const image = png(3 * 1024 * 1024, 7);
    const sent = [body(req([USER, CALLED, RESULT, shown(block(image))]))];
    await record(s, newJournal(s), sent);
    const [t] = turnsOf();
    expect(t!.payload.images).toHaveLength(1);
    const ref = t!.payload.images[0] as BlobRef;
    expect(ref).toMatchObject({ mediaType: "image/png", bytes: image.length });
    expect(Buffer.from(blobBytes(dir, ref)!).equals(image)).toBe(true);
    // The delta keeps the text around the base64: inline, and not a truncated blob.
    expect("inline" in t!.payload.messagesDelta).toBe(true);
    const d = content(dir, t!.payload.messagesDelta) as Record<string, unknown>;
    expect(d).toMatchObject({ v: 2, from: 0, images: [0] });
    expect(d.messages).toHaveLength(2);
    expect(JSON.stringify(d)).not.toContain(image.toString("base64").slice(0, 64));
    expect(replayBodies(replayInput())).toEqual(sent);
    // The diagnostics journal's copy has no content, images included.
    expect(of(agentEntries(dir, "events"), "agent.turn")[0]!.payload.images).toBeUndefined();
  });

  test("the same image twice in one turn, and again in the next: one blob, attached once a turn", async () => {
    const s = stores();
    const image = png(20_000, 3);
    let attached = 0;
    const counting = refusing(s.traces, (m) => {
      if (m === "image/png") attached += 1;
      return false;
    });
    const first = [USER, CALLED, RESULT, shown(block(image), block(image))];
    const sent = [body(req(first)), body(req([...first, SAID, shown(block(image))]))];
    await record(s, newJournal(s, counting), sent);
    const turns = turnsOf();
    expect(attached).toBe(2);
    expect(turns.map((t) => (t.payload.images as BlobRef[]).length)).toEqual([1, 1]);
    expect(turns[0]!.payload.images[0].hash).toBe(turns[1]!.payload.images[0].hash);
    expect((content(dir, turns[0]!.payload.messagesDelta) as { images: number[] }).images).toEqual([0, 0]);
    const imageBlobs = blobFiles(dir, "agent-traces").filter((n) => readFileSync(join(dir, "agent-traces", "blobs", n)).subarray(0, 8).equals(SIG));
    expect(imageBlobs).toHaveLength(1);
    expect(replayBodies(replayInput())).toEqual(sent);
  });

  test("a from-0 delta after a compaction with 12 MiB of images keeps its content", async () => {
    const s = stores();
    const images = [1, 2, 3, 4].map((f) => png(3 * 1024 * 1024, f));
    const after = [USER, CALLED, RESULT, shown(...images.map((i) => block(i)))];
    const sent = [body(req([USER, CALLED, RESULT])), body(req(after))];
    await record(s, newJournal(s), sent, { purpose: (i) => (i === 0 ? "compaction" : undefined) });
    const turns = turnsOf();
    expect(turns.map((t) => t.payload.messagesDelta !== undefined)).toEqual([true, true]);
    expect((content(dir, turns[1]!.payload.messagesDelta) as { from: number }).from).toBe(0);
    expect(turns[1]!.payload.images).toHaveLength(4);
    expect(replayBodies(replayInput())).toEqual(sent);
  });

  test("a WebP is a blob of its own media type", () => {
    const m = memorySink();
    const image = webp(5000, 9);
    const request = body(req([USER, CALLED, RESULT, shown(block(image, "image/webp"))]));
    const c = turnContent(m.sink, request, [], splitRequest(request, []))!;
    expect(c.images).toEqual([expect.objectContaining({ mediaType: "image/webp", bytes: 5000 })]);
  });

  test("a raw body (one that does not rebuild from a delta) keeps its images as blobs and replays", () => {
    const m = memorySink();
    const image = png(9000, 5);
    // Spaces between the keys: the delta's rebuild would not be these bytes, so it is raw.
    const request = JSON.stringify(chatBody(req([USER, shown(block(image))]), { preset: "openrouter", caching: "none" }), null, 1);
    const split = splitRequest(request, []);
    expect("raw" in split.delta).toBe(true);
    const c = turnContent(m.sink, request, [], split)!;
    const d = m.json(c.messagesDelta) as { v: number; raw: string[]; images: number[] };
    expect([d.v, d.raw.length, d.images]).toEqual([2, 2, [0]]);
    const images = c.images!.map((r) => m.blobs.get(r.hash)!.bytes);
    expect(replayBodies([{ turnId: "T1", delta: d as unknown as MessagesDelta, system: "null", tools: "null", bodyBlake3: c.bodyBlake3, images }])).toEqual([request]);
  });
});

describe("what stays as it was", () => {
  test("a turn without images is v1, byte for byte, and has no images field", () => {
    const m = memorySink();
    const request = body(req([USER, CALLED, RESULT]));
    const split = splitRequest(request, []);
    const c = turnContent(m.sink, request, [], split)!;
    expect(JSON.stringify(c.messagesDelta)).toBe(JSON.stringify({ inline: split.delta }));
    expect("images" in c).toBe(false);
    expect(m.calls).toEqual(["application/json", "application/json"]);
  });

  test("non-canonical base64, a wrong signature, image/jpeg and an image over 4 MiB stay inline (v1)", () => {
    const small = png(10, 1); // 10 bytes: base64 ends in "=="
    const variants: Record<string, InputBlock> = {
      nonCanonical: { type: "image", mediaType: "image/png", data: small.toString("base64").replace(/=+$/, "") },
      wrongSignature: block(Buffer.from("GIF89a-not-a-png-at-all")),
      jpeg: block(png(2000, 2), "image/jpeg"),
      tooLarge: block(png(BLOB_MAX + 1, 4)),
    };
    for (const [name, b] of Object.entries(variants)) {
      const m = memorySink();
      const request = body(req([USER, shown(b)]));
      const c = turnContent(m.sink, request, [], splitRequest(request, []))!;
      expect(m.calls.filter((t) => t.startsWith("image/")), name).toEqual([]);
      expect("images" in c, name).toBe(false);
      const d = m.json(c.messagesDelta) as { v: number; truncated?: boolean };
      if (name === "tooLarge") expect(d.truncated, name).toBe(true);
      else expect(d.v, name).toBe(1);
    }
  });

  test("base64 longer than BLOB_MAX encodes to is not decoded; an image of exactly BLOB_MAX is a blob", () => {
    const limit = Math.ceil(BLOB_MAX / 3) * 4;
    const from = vi.spyOn(Buffer, "from");
    try {
      const m = memorySink();
      const request = body(req([USER, shown(block(png(BLOB_MAX + 3, 4)))]));
      const c = turnContent(m.sink, request, [], splitRequest(request, []))!;
      expect("images" in c).toBe(false);
      const decoded = (from.mock.calls as unknown[][]).filter(([x, enc]) => enc === "base64" && typeof x === "string" && x.length > limit);
      expect(decoded).toHaveLength(0);
    } finally {
      from.mockRestore();
    }
    const m = memorySink();
    const request = body(req([USER, shown(block(png(BLOB_MAX, 4)))]));
    const c = turnContent(m.sink, request, [], splitRequest(request, []))!;
    expect(c.images).toEqual([expect.objectContaining({ mediaType: "image/png", bytes: BLOB_MAX })]);
  });

  test("a data URL that is not an image part's whole url stays inline, the turn v1 byte for byte", () => {
    const b64 = png(600, 0xff).toString("base64");
    expect(b64).toContain("/");
    const url = `data:image/png;base64,${b64}`;
    const said = (text: string): ModelRequest["messages"][number] => ({ role: "user", content: [{ type: "text", text }] });
    const part = (data: string) => shown({ type: "image", mediaType: "image/png", data });
    const plain = (msgs: ModelRequest["messages"]) => body(req(msgs));
    const variants: Record<string, string> = {
      textBlock: plain([said(`see ${url}`)]),
      wholeTextBlock: plain([said(url)]),
      notFollowedByQuote: plain([part(`${b64}#frame`)]),
      escapedQuote: plain([part(`${b64}"`)]),
      quotedInText: plain([said(`"${url}"`)]),
      unicodeEscape: plain([part(`${b64}\u0001`)]),
      // Valid JSON, the same request parsed, but not the bytes JSON.stringify writes: a raw delta.
      escapedSlashes: plain([part(b64)]).replace(url, url.replaceAll("/", "\\/")),
    };
    expect(variants.escapedSlashes).toContain("data:image\\/png");
    for (const [name, request] of Object.entries(variants)) {
      const m = memorySink();
      const split = splitRequest(request, []);
      const c = turnContent(m.sink, request, [], split)!;
      expect(m.calls.filter((t) => t.startsWith("image/")), name).toEqual([]);
      expect("images" in c, name).toBe(false);
      expect(JSON.stringify(m.json(c.messagesDelta)), name).toBe(JSON.stringify(split.delta));
      expect((split.delta as { v: number }).v, name).toBe(1);
      const t: ReplayTurn = { turnId: "T1", delta: split.delta as MessagesDelta, system: split.system, tools: split.tools, bodyBlake3: c.bodyBlake3 };
      expect(replayBodies([t]), name).toEqual([request]);
    }
  });
});

describe("failures", () => {
  test("training revoked mid-turn: no trace of the turn and no image blob", async () => {
    const s = stores();
    const image = png(50_000, 6);
    const p = (on: boolean) => JSON.stringify({ diagnostics: "on", training: on ? "on" : "off" });
    await record(s, newJournal(s), [body(req([USER, shown(block(image))]))], {
      mid: () => {
        s.diag.applySettings(p(false));
        s.traces.applySettings(p(false));
      },
    });
    expect(turnsOf()).toEqual([]);
    expect(blobFiles(dir, "agent-traces")).toEqual([]);
  });

  test("an image blob refused part way: the turn has no content, and the image attached before is never written", async () => {
    const s = stores();
    const [a, b] = [png(30_000, 1), png(30_000, 2)];
    let images = 0;
    const j = newJournal(s, refusing(s.traces, (m) => m === "image/png" && ++images > 1));
    const sent = [body(req([USER, shown(block(a), block(b))])), body(req([USER, shown(block(a), block(b)), SAID, USER]))];
    await record(s, j, sent);
    const turns = turnsOf();
    expect(turns.map((t) => t.payload.messagesDelta !== undefined)).toEqual([false, false]);
    expect(turns.map((t) => t.payload.images)).toEqual([undefined, undefined]);
    for (const n of blobFiles(dir, "agent-traces")) expect(readFileSync(join(dir, "agent-traces", "blobs", n)).subarray(0, 8).equals(SIG)).toBe(false);
  });

  test("a missing or other image blob drops the turn and the turn based on it; a v1 replay is unchanged", async () => {
    const s = stores();
    const image = png(40_000, 8);
    const sent = [body(req([USER])), body(req([USER, CALLED, RESULT, shown(block(image))])), body(req([USER, CALLED, RESULT, shown(block(image)), SAID, USER]))];
    await record(s, newJournal(s), sent);
    const input = replayInput();
    expect(replayBodies(input)).toEqual(sent);
    expect(replayBodies(input.map((t, i) => (i === 1 ? { ...t, images: [undefined] } : t)))).toEqual([sent[0], undefined, undefined]);
    expect(replayBodies(input.map((t, i) => (i === 1 ? { ...t, images: [png(40_000, 9)] } : t)))).toEqual([sent[0], undefined, undefined]);
    expect(replayBodies(input.map((t, i) => (i === 1 ? { ...t, images: [] } : t)))).toEqual([sent[0], undefined, undefined]);
    // A v2 chunk that is not a string is dropped, as the Rust reader drops it.
    const v2 = input[1]!.delta as unknown as { messages: unknown[] };
    const chunk = (first: unknown) => ({ ...input[1]!, delta: { ...v2, messages: [first, ...v2.messages.slice(1)] } as unknown as MessagesDelta });
    expect(replayBodies([input[0]!, chunk(v2.messages[0])])).toEqual([sent[0], sent[1]]);
    expect(replayBodies([input[0]!, chunk([v2.messages[0]])])).toEqual([sent[0], undefined]);
    expect(replayBodies([input[0]!, chunk(123)])).toEqual([sent[0], undefined]);
    // A version this reader does not know is dropped (fail closed).
    expect(replayBodies([{ ...input[1]!, delta: { ...input[1]!.delta, v: 3 } as unknown as MessagesDelta }])).toEqual([undefined]);
  });

  test("evicting the last session that references an image deletes its blob", async () => {
    const s = stores({ maxTotalBytes: 96 * 1024, maxFileBytes: 16 * 1024 });
    const j = newJournal(s);
    const sessions = Array.from({ length: 12 }, (_, i) => session({ id: `01JS00000000000000000000${String(i).padStart(2, "0")}` }));
    for (const [i, ss] of sessions.entries()) {
      const runId = `${ss.id.slice(0, 24)}RR`;
      j.capture({ session: ss, runId, request: body(req([USER, shown(block(png(6000, i + 1)))])), response: RESPONSE });
      j.turn({ session: ss, runId, usage: usage() });
      j.session(ss.id, ss, "ended", null);
      await flush(s);
    }
    const kept = agentEntries(dir, "agent-traces");
    const live = new Set(kept.map((e) => e.ctx!.actor.session as string));
    expect(live.has(sessions[0]!.id)).toBe(false);
    expect(live.has(sessions[11]!.id)).toBe(true);
    const refs = new Set<string>();
    for (const e of of(kept, "agent.turn")) {
      for (const f of ["system", "tools", "messagesDelta", "output"]) if (e.payload[f]?.blob) refs.add(e.payload[f].blob.hash.slice(3));
      for (const r of (e.payload.images ?? []) as BlobRef[]) refs.add(r.hash.slice(3));
    }
    expect(new Set(blobFiles(dir, "agent-traces"))).toEqual(refs);
    const first = `kb:${blake3Hex(png(6000, 1))}`;
    expect([...refs].some((h) => `kb:${h}` === first)).toBe(false);
  });
});

// The Rust replay (`fin-dataset-inputs`) reads the same v2 deltas: this fixture is
// `turnContent`'s output for a short run with images; `dedup_replay.rs` replays it.
const FIXTURE = join(import.meta.dirname, "../../../crates/fin-dataset-inputs/tests/fixtures/replay-images.json");

test("the Rust replay's image fixture is what turnContent makes now (FIN_UPDATE_FIXTURES=1 rewrites it)", () => {
  const a = png(48, 1);
  const b = webp(40, 2);
  const conv: ModelRequest["messages"][] = [[USER], [USER, CALLED, RESULT, shown(block(a))], [USER, CALLED, RESULT, shown(block(a)), SAID, shown(block(b, "image/webp"), block(a))]];
  let previous: unknown[] = [];
  let base: string | undefined;
  const turnsOut = conv.map((msgs, i) => {
    const m = memorySink();
    const request = body(req(msgs));
    const split = splitRequest(request, previous, base);
    const c = turnContent(m.sink, request, [], split)!;
    const turnId = `01JT00000000000000000000${String(i).padStart(2, "0")}`;
    previous = split.messages;
    base = turnId;
    const images = (c.images ?? []).map((r) => Buffer.from(m.blobs.get(r.hash)!.bytes).toString("base64"));
    return { turnId, delta: m.json(c.messagesDelta), system: split.system, tools: split.tools, bodyBlake3: c.bodyBlake3, images, body: request };
  });
  const text = `${JSON.stringify({ turns: turnsOut }, null, 2)}\n`;
  if (process.env.FIN_UPDATE_FIXTURES === "1") writeFileSync(FIXTURE, text);
  expect(readFileSync(FIXTURE, "utf8")).toBe(text);
  expect(turnsOut.map((t) => (t.delta as { v: number }).v)).toEqual([1, 2, 2]);
  expect(hashOf(turnsOut[2]!.body)).toBe(turnsOut[2]!.bodyBlake3);
  const replayed = replayBodies(turnsOut.map((t) => ({ ...t, delta: t.delta as MessagesDelta, images: t.images.map((x) => new Uint8Array(Buffer.from(x, "base64"))) })));
  expect(replayed).toEqual(turnsOut.map((t) => t.body));
});
