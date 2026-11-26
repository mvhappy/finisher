// Frames as image tool results for the built-in loop (arch D52, #324): which results name frames,
// how they are read and confined, the limits and the window, the wire form, the loop live and
// rebuilt, and a hosted gateway with no key.
import { mkdirSync, mkdtempSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { execFileSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { crc32, deflateSync } from "node:zlib";
import type { Node, ProviderEvent } from "@finisher/contracts";
import { IMAGES } from "@finisher/contracts/images";
import { Effect, Exit, Scope, Stream } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import type { CallGate, SessionSpec } from "../src/agent/adapter.ts";
import type { ModelClient, ModelResult, ModelStreamEvent } from "../src/agent/builtin/compat.ts";
import { historyFromNodes, INTERRUPTED_RESULT } from "../src/agent/builtin/loop-history.ts";
import { BuiltinAdapter, type BuiltinDeps, LOOP_LIMITS } from "../src/agent/builtin/loop.ts";
import { chatBody, imageWeight, type ModelMessage, type ModelRequest, type ToolCall } from "../src/agent/builtin/request.ts";
import { attachImages, type FramesPolicy, type FrameReader, framesIn, FRAMES_WITHHELD, IMAGE_LIMITS, imageTokensOf, localFrameReader, materialise, shownRefs } from "../src/agent/builtin/tool-images.ts";
import { Catalogue, ZERO_USAGE } from "../src/agent/catalogue/catalogue.ts";
import { finError } from "../src/errors.ts";
import { fixedGateway, type ModelGateway } from "../src/secrets/gateway.ts";
import { DIR_LINK, symlinkOrSkip } from "./support/link-or-skip.ts";

const BASE = Catalogue.load(fileURLToPath(new URL("./fixtures/catalogue.test.json", import.meta.url)), {
  extra: [{ id: "acme-closed/big", window: 200_000, price: { input: 1_000_000, output: 2_000_000, cacheRead: 100_000, cacheWrite: 1_250_000 } }],
});
const MODEL = "acme-closed/big";
/** The catalogue with `MODEL` taking images (OpenRouter's `input_modalities` would say so). */
function catalogue(images: boolean): Catalogue {
  return Object.create(BASE, {
    describe: {
      value: (p: Parameters<Catalogue["describe"]>[0], m: string) => {
        const d = BASE.describe(p, m);
        return { ...d, capabilities: { ...d.capabilities, images } };
      },
    },
  }) as Catalogue;
}

const cleanups: (() => Promise<void> | void)[] = [];
afterEach(async () => {
  for (const c of cleanups.splice(0).reverse()) await c();
});

/** A real PNG of `w`×`h` (grey), optionally padded to about `pad` bytes with a private chunk. */
function png(w: number, h: number, pad = 0): Buffer {
  const chunk = (type: string, data: Buffer) => {
    const len = Buffer.alloc(4);
    len.writeUInt32BE(data.length);
    const td = Buffer.concat([Buffer.from(type, "latin1"), data]);
    const crc = Buffer.alloc(4);
    crc.writeUInt32BE(crc32(td));
    return Buffer.concat([len, td, crc]);
  };
  const ihdr = Buffer.alloc(13);
  ihdr.writeUInt32BE(w, 0);
  ihdr.writeUInt32BE(h, 4);
  ihdr[8] = 8;
  ihdr[9] = 0;
  const raw = Buffer.alloc((w + 1) * h, 0x80);
  for (let y = 0; y < h; y++) raw[y * (w + 1)] = 0;
  return Buffer.concat([
    Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]),
    chunk("IHDR", ihdr),
    ...(pad > 0 ? [chunk("prVt", Buffer.alloc(pad))] : []),
    chunk("IDAT", deflateSync(raw)),
    chunk("IEND", Buffer.alloc(0)),
  ]);
}

/** A project folder with the session's workspace, `shared/look/`, and another session's. */
function project() {
  const dir = mkdtempSync(join(tmpdir(), "fin-images-"));
  cleanups.push(() => rmSync(dir, { recursive: true, force: true }));
  for (const d of ["workspace/S1", "workspace/shared/look", "workspace/S2"]) mkdirSync(join(dir, d), { recursive: true });
  const put = (rel: string, data: Buffer) => {
    writeFileSync(join(dir, rel), data);
    return join(dir, rel);
  };
  return { dir, put, reader: localFrameReader((p) => (p === "P1" ? dir : undefined)) };
}

const CTX = { projectId: "P1", sessionId: "S1" };
/** `fin look`'s answer: each still names its file `path` (#771); the frames here are written with `file`, as a stored look result names it. */
const asStill = (f: unknown): unknown => {
  if (f === null || typeof f !== "object" || !("file" in f)) return f;
  const { file, ...rest } = f as { file: unknown };
  return { path: file, ...rest };
};
const look = (frames: unknown[]) => ({ ok: true, output: { exit: 0, stdout: { timeline: "t1", stills: frames.map(asStill) }, stderrTail: "" } });

describe("which results name frames", () => {
  test("fin look, fin job show and fin wait shapes; nothing else", () => {
    const f = { at: "62/5", file: "/p/workspace/shared/look/a.png", width: 4, height: 2 };
    expect(framesIn(look([f]))).toEqual([{ file: f.file, at: "62/5", width: 4, height: 2 }]);
    // a still is read by its `path`; a stored frame's `file` there is no still (#771)
    expect(framesIn({ ok: true, output: { exit: 0, stdout: { stills: [f] }, stderrTail: "" } })).toBeUndefined();
    expect(framesIn({ ok: true, output: { exit: 0, stdout: { id: "j1", result: { frames: [f] } } } })).toEqual([{ file: f.file, at: "62/5", width: 4, height: 2 }]);
    expect(framesIn({ ok: true, output: { exit: 0, stdout: { jobs: [{ result: { frames: [f] } }, { result: null }] } } })).toEqual([{ file: f.file, at: "62/5", width: 4, height: 2 }]);
    expect(framesIn({ ok: false, output: look([f]).output })).toBeUndefined();
    expect(framesIn({ ok: true, output: { ...look([f]).output, stdoutTruncated: true } })).toBeUndefined();
    expect(framesIn({ ok: true, output: { exit: 0, stdout: "frames: a.png" } })).toBeUndefined();
    expect(framesIn(look([{ file: "/p/a.jpg" }]))).toBeUndefined();
    expect(framesIn({ ok: true, output: { echoed: {} } })).toBeUndefined();
  });
});

describe("the local frame reader", () => {
  test("reads a PNG under the session's workspace or shared/, its size from the IHDR", async () => {
    const p = project();
    const file = p.put("workspace/shared/look/a.png", png(6, 4));
    const r = await p.reader.read(CTX, file, IMAGE_LIMITS.bytes);
    expect(r).toMatchObject({ rel: "workspace/shared/look/a.png", width: 6, height: 4, hash: expect.stringMatching(/^[0-9a-f]{64}$/) });
    expect(await p.reader.read(CTX, "workspace/shared/look/a.png", IMAGE_LIMITS.bytes)).toMatchObject({ rel: "workspace/shared/look/a.png" });
    p.put("workspace/S1/own.png", png(2, 2));
    expect(await p.reader.read(CTX, "workspace/S1/own.png", IMAGE_LIMITS.bytes)).toMatchObject({ width: 2 });
  });

  test("a grainy default look (1500x844, opaque, RGB stored) is read, not refused as too large (#362)", async () => {
    const [w, h] = [1500, 844];
    const raw = Buffer.alloc((w * 3 + 1) * h);
    let s = 0x362;
    for (let i = 0; i < raw.length; i++) {
      s = (Math.imul(s, 1103515245) + 12345) >>> 0;
      raw[i] = i % (w * 3 + 1) === 0 ? 0 : s >>> 24;
    }
    const chunk = (type: string, data: Buffer) => {
      const len = Buffer.alloc(4);
      len.writeUInt32BE(data.length);
      const td = Buffer.concat([Buffer.from(type, "latin1"), data]);
      const crc = Buffer.alloc(4);
      crc.writeUInt32BE(crc32(td));
      return Buffer.concat([len, td, crc]);
    };
    const ihdr = Buffer.alloc(13);
    ihdr.writeUInt32BE(w, 0);
    ihdr.writeUInt32BE(h, 4);
    ihdr[8] = 8;
    ihdr[9] = 2;
    const data = Buffer.concat([Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]), chunk("IHDR", ihdr), chunk("IDAT", deflateSync(raw, { level: 0 })), chunk("IEND", Buffer.alloc(0))]);
    expect(data.length).toBeLessThan(IMAGE_LIMITS.bytes);
    const p = project();
    const file = p.put("workspace/shared/look/grain.png", data);
    expect(await p.reader.read(CTX, file, IMAGE_LIMITS.bytes)).toMatchObject({ width: w, height: h });
  });

  test("refuses another session's folder, a link out, a non-PNG, a large file and an unknown project", async () => {
    const p = project();
    const other = p.put("workspace/S2/x.png", png(2, 2));
    expect(await p.reader.read(CTX, other, IMAGE_LIMITS.bytes)).toEqual({ refused: "outside" });
    const outside = mkdtempSync(join(tmpdir(), "fin-out-"));
    cleanups.push(() => rmSync(outside, { recursive: true, force: true }));
    writeFileSync(join(outside, "x.png"), png(2, 2));
    symlinkOrSkip(join(outside, "x.png"), join(p.dir, "workspace/S1/link.png"), false);
    expect(await p.reader.read(CTX, join(p.dir, "workspace/S1/link.png"), IMAGE_LIMITS.bytes)).toEqual({ refused: "outside" });
    expect(await p.reader.read(CTX, "workspace/../../x.png", IMAGE_LIMITS.bytes)).toMatchObject({ refused: expect.any(String) });
    p.put("workspace/shared/x.png", png(2, 2));
    expect(await p.reader.read(CTX, `${p.dir}/workspace/shared/missing/../x.png`, IMAGE_LIMITS.bytes)).toEqual({ refused: "outside" });
    expect(await p.reader.read(CTX, "workspace/shared/./x.png", IMAGE_LIMITS.bytes)).toEqual({ refused: "outside" });
    p.put("workspace/S1/fake.png", Buffer.from("GIF89a not a png at all, padded"));
    expect(await p.reader.read(CTX, "workspace/S1/fake.png", IMAGE_LIMITS.bytes)).toEqual({ refused: "notPng" });
    p.put("workspace/S1/big.png", png(2, 2, 2000));
    expect(await p.reader.read(CTX, "workspace/S1/big.png", 1000)).toEqual({ refused: "tooLarge" });
    expect(await p.reader.read(CTX, "workspace/S1/missing.png", 1000)).toEqual({ refused: "notFound" });
    expect(await p.reader.read({ projectId: "P9", sessionId: "S1" }, "workspace/S1/own.png", 1000)).toEqual({ refused: "outside" });
  });

  test("a root that is itself a link is no root", async () => {
    const p = project();
    const elsewhere = mkdtempSync(join(tmpdir(), "fin-elsewhere-"));
    cleanups.push(() => rmSync(elsewhere, { recursive: true, force: true }));
    writeFileSync(join(elsewhere, "x.png"), png(2, 2));
    rmSync(join(p.dir, "workspace/shared"), { recursive: true });
    symlinkSync(elsewhere, join(p.dir, "workspace/shared"), DIR_LINK);
    expect(await p.reader.read(CTX, "workspace/shared/x.png", IMAGE_LIMITS.bytes)).toEqual({ refused: "outside" });
    expect(await p.reader.read(CTX, join(elsewhere, "x.png"), IMAGE_LIMITS.bytes)).toEqual({ refused: "outside" });
  });

  // Windows reads through fin-node's `readBeneath` from the session's root: a junction between two
  // folders of one root ends inside it and is read; one into another session's folder is not (#337).
  test.runIf(process.platform === "win32")("a junction within the session's root is read; one into another session's folder is refused", async () => {
    const p = project();
    mkdirSync(join(p.dir, "workspace/S1/takes/a"), { recursive: true });
    p.put("workspace/S1/takes/a/x.png", png(2, 2));
    mkdirSync(join(p.dir, "workspace/S1/notes"), { recursive: true });
    symlinkSync(join(p.dir, "workspace/S1/takes/a"), join(p.dir, "workspace/S1/notes/same"), "junction");
    expect(await p.reader.read(CTX, "workspace/S1/notes/same/x.png", IMAGE_LIMITS.bytes)).toMatchObject({ width: 2, height: 2 });
    p.put("workspace/S2/y.png", png(2, 2));
    symlinkSync(join(p.dir, "workspace/S2"), join(p.dir, "workspace/S1/notes/peek"), "junction");
    expect(await p.reader.read(CTX, "workspace/S1/notes/peek/y.png", IMAGE_LIMITS.bytes)).toEqual({ refused: "outside" });
  });

  test.skipIf(process.platform === "win32")("a backslash is part of a name off Windows, not a separator", async () => {
    const p = project();
    mkdirSync(join(p.dir, "workspace/shared/look/take\\one"), { recursive: true });
    mkdirSync(join(p.dir, "workspace/shared/look/take/one"), { recursive: true });
    const named = p.put("workspace/shared/look/take\\one/x.png", png(3, 3));
    p.put("workspace/shared/look/take/one/x.png", png(5, 5));
    expect(await p.reader.read(CTX, named, IMAGE_LIMITS.bytes)).toMatchObject({ width: 3, rel: "workspace/shared/look/take\\one/x.png" });
  });

  test.skipIf(process.platform === "win32")("a link anywhere below the project folder is refused, even inside the same root", async () => {
    const p = project();
    mkdirSync(join(p.dir, "workspace/shared/real"));
    p.put("workspace/shared/real/x.png", png(2, 2));
    symlinkSync(join(p.dir, "workspace/shared/real"), join(p.dir, "workspace/shared/alias"), DIR_LINK);
    expect(await p.reader.read(CTX, "workspace/shared/alias/x.png", IMAGE_LIMITS.bytes)).toEqual({ refused: "outside" });
    expect(await p.reader.read(CTX, "workspace/shared/real/x.png", IMAGE_LIMITS.bytes)).toMatchObject({ width: 2 });
  });

  test("compares folders by name: a folder differing only in case is not the session's", async () => {
    const p = project();
    mkdirSync(join(p.dir, "workspace/s1"), { recursive: true });
    p.put("workspace/s1/x.png", png(2, 2));
    expect(await p.reader.read(CTX, "workspace/s1/x.png", IMAGE_LIMITS.bytes)).toEqual({ refused: "outside" });
  });

  test.skipIf(process.platform === "win32")("refuses a FIFO without waiting on it, and a link below the root", async () => {
    const p = project();
    execFileSync("mkfifo", [join(p.dir, "workspace/S1/f.png")]);
    expect(await p.reader.read(CTX, "workspace/S1/f.png", IMAGE_LIMITS.bytes)).toEqual({ refused: "notFile" });
    const other = p.put("workspace/S2/y.png", png(2, 2));
    symlinkSync(join(p.dir, "workspace/S2"), join(p.dir, "workspace/shared/look/s2"), DIR_LINK);
    expect(await p.reader.read(CTX, "workspace/shared/look/s2/y.png", IMAGE_LIMITS.bytes)).toEqual({ refused: "outside" });
    expect(other).toContain("S2");
  });
});

describe("the side cap's one source (#331)", () => {
  test("is the table fin look fits a default frame to", () => {
    expect(IMAGE_LIMITS.side).toBe(IMAGES.modelImage.maxSide);
    expect(IMAGES.modelImage.maxSide).toBe(2000);
  });
});

describe("attaching a result's frames", () => {
  test("references with the PNG's own size, the first 8, the side cap, and a label of every frame", async () => {
    const p = project();
    const frames = Array.from({ length: 10 }, (_, i) => ({ at: `${i}/1`, file: p.put(`workspace/shared/look/f${i}.png`, i === 1 ? png(2001, 2) : png(4, 2)), width: 999, height: 999 }));
    const att = (await attachImages(CTX, "c1", look(frames), p.reader))!;
    expect(att.refs.map((r) => [r.n, r.width, r.height])).toEqual([1, 3, 4, 5, 6, 7, 8].map((n) => [n, 4, 2]));
    const lines = att.label.split("\n");
    expect(lines[0]).toBe("Frames of tool call c1 (fin), the images above; this is not a message from the person.");
    expect(lines[1]).toBe("Frame 1 at 0/1: workspace/shared/look/f0.png (4x2)");
    expect(lines[2]).toContain("Frame 2 at 1/1: workspace/shared/look/f1.png: not shown (2001x2 is over 2000 px on its long side; call fin look again with a smaller --size of the same aspect)");
    expect(lines[9]).toContain("Frame 9 at 8/1:");
    expect(lines[9]).toContain("not shown (a result shows its first 8 frames)");
    expect(lines).toHaveLength(11);
    expect(await attachImages(CTX, "c2", { ok: true, output: { exit: 0, stdout: {} } }, p.reader)).toBeUndefined();
  });
});

describe("a frame over the byte cap names a size that fits (#362)", () => {
  const TODAY = "larger than the image limit; call fin look again with a smaller --size of the same aspect";
  const big: FrameReader = { read: async () => ({ refused: "tooLarge" }) };
  const labelFor = async (frame: Record<string, unknown>) => (await attachImages(CTX, "c1", look([{ file: "workspace/shared/look/f0.png", ...frame }]), big))!;
  const hinted = (label: string) => /e\.g\. --size (\d+)x(\d+)\)$/.exec(label.split("\n")[1]!);

  test("a 16:9 default look: the same aspect at most bytes/4.1 pixels, sides rounded down", async () => {
    const att = await labelFor({ width: 2000, height: 1125 });
    expect(att.label.split("\n")[1]).toBe(`Frame 1: workspace/shared/look/f0.png: not shown (${TODAY}, e.g. --size 1305x734)`);
    expect(att.refs).toEqual([]);
  });

  test("portrait keeps its aspect and stays under the pixel budget", async () => {
    const m = hinted((await labelFor({ width: 852, height: 2000 })).label)!;
    const [w, h] = [Number(m[1]), Number(m[2])];
    expect(w * h).toBeLessThanOrEqual(IMAGE_LIMITS.bytes / 4.1);
    expect(Math.abs(w / h - 852 / 2000)).toBeLessThan(0.01);
  });

  test("an ultrawide frame's hint meets the side cap too", async () => {
    expect(hinted((await labelFor({ width: 4096, height: 512 })).label)!.slice(1)).toEqual(["2000", "250"]);
  });

  test("unusable, degenerate or already-small dimensions keep today's text", async () => {
    for (const frame of [{ width: 1, height: Number.MAX_SAFE_INTEGER }, { width: 3, height: 9000 }, {},{ width: 0, height: 1125 }, { width: 2000.5, height: 1125 }, { width: "2000", height: 1125 }, { width: 2000 }, { width: -4, height: 2 }, { width: 900, height: 900 }]) {
      expect((await labelFor(frame)).label.split("\n")[1], JSON.stringify(frame)).toBe(`Frame 1: workspace/shared/look/f0.png: not shown (${TODAY})`);
    }
  });

  test("other refusals are unchanged", async () => {
    const gone: FrameReader = { read: async () => ({ refused: "notFound" }) };
    const att = (await attachImages(CTX, "c1", look([{ file: "workspace/shared/look/f0.png", width: 2000, height: 1125 }]), gone))!;
    expect(att.label.split("\n")[1]).toBe("Frame 1: workspace/shared/look/f0.png: not shown (not found)");
  });
});

const ref = (n: number, bytes = 10) => ({ n, file: `f${n}.png`, width: 750, height: 1, bytes, hash: `h${n}` });
const toolMsg = (id: string, refs: ReturnType<typeof ref>[]): ModelMessage => ({ role: "tool", toolCallId: id, content: "{}", images: { label: `label ${id}`, refs } });

describe("the window", () => {
  const conv = (n: number, bytes = 10) => Array.from({ length: n }, (_, i) => toolMsg(`c${i}`, [ref(i + 1, bytes)]));
  const shownOrdinals = (msgs: ModelMessage[]) => [...shownRefs(msgs)].map((k) => Number(k.split(":")[0]) + 1);
  test("all of 20, then steps of 10: 21 shows 11–21, 30 shows 11–30, 31 shows 21–31", () => {
    expect(shownOrdinals(conv(20))).toEqual(Array.from({ length: 20 }, (_, i) => i + 1));
    expect(shownOrdinals(conv(21))).toEqual(Array.from({ length: 11 }, (_, i) => i + 11));
    expect(shownOrdinals(conv(30))).toEqual(Array.from({ length: 20 }, (_, i) => i + 11));
    expect(shownOrdinals(conv(31))).toEqual(Array.from({ length: 11 }, (_, i) => i + 21));
  });
  test("the byte cap moves it by whole steps, then by single images", () => {
    const mib = 1024 * 1024;
    // 20 images of 1 MiB: 20 MiB > 12 MiB, so the first step goes (10 shown).
    expect(shownOrdinals(conv(20, mib))).toEqual(Array.from({ length: 10 }, (_, i) => i + 11));
    // 5 images of 3.5 MiB: no whole step to drop, so the oldest go one by one (3 shown).
    expect(shownOrdinals(conv(5, 3.5 * mib))).toEqual([3, 4, 5]);
  });
  test("images count by their pixels", () => {
    expect(imageTokensOf(conv(3))).toBe(3);
    expect(imageTokensOf(conv(21))).toBe(11);
  });
});

describe("the wire form", () => {
  const img = { type: "image" as const, mediaType: "image/png", data: "AAAA", width: 750, height: 2 };
  const req = (messages: ModelMessage[]): ModelRequest => ({ system: "S", tools: [], messages, model: "m", maxTokens: 10 });
  const call: ModelMessage = { role: "assistant", toolCalls: [{ id: "c1", name: "fin", arguments: "{}" }, { id: "c2", name: "fin", arguments: "{}" }] };
  test("the reply's tool messages, then one user message: images then label per result", () => {
    const body = chatBody(req([call, { role: "tool", toolCallId: "c1", content: "r1", shown: [img, { type: "text", text: "L1" }] }, { role: "tool", toolCallId: "c2", content: "r2" }]), { preset: "openrouter", caching: "none" });
    expect(JSON.stringify((body.messages as unknown[]).slice(2))).toBe(
      JSON.stringify([
        { role: "tool", tool_call_id: "c1", content: "r1" },
        { role: "tool", tool_call_id: "c2", content: "r2" },
        { role: "user", content: [{ type: "image_url", image_url: { url: "data:image/png;base64,AAAA" } }, { type: "text", text: "L1" }] },
      ]),
    );
  });
  test("under explicit caching the breakpoint goes on the label, not on the last tool message", () => {
    const body = chatBody(req([call, { role: "tool", toolCallId: "c1", content: "r1", shown: [img, { type: "text", text: "L1" }] }]), { preset: "openrouter", caching: "explicit" });
    const ms = body.messages as Array<Record<string, unknown>>;
    expect(ms[2]).toEqual({ role: "tool", tool_call_id: "c1", content: "r1" });
    expect(ms[3]).toEqual({ role: "user", content: [{ type: "image_url", image_url: { url: "data:image/png;base64,AAAA" } }, { type: "text", text: "L1", cache_control: { type: "ephemeral" } }] });
    // Without frames the tool message keeps its breakpoint, as before.
    const plain = chatBody(req([call, { role: "tool", toolCallId: "c1", content: "r1" }]), { preset: "openrouter", caching: "explicit" });
    expect((plain.messages as unknown[])[2]).toEqual({ role: "tool", tool_call_id: "c1", content: [{ type: "text", text: "r1", cache_control: { type: "ephemeral" } }] });
  });
  test("a request's image weight is its base64 and its pixels", () => {
    expect(imageWeight([{ role: "tool", toolCallId: "c1", content: "", shown: [img, img] }])).toEqual({ chars: 8, tokens: 4 });
  });
});

// The loop --------------------------------------------------------------------------------

function result(text: string, calls: ToolCall[], input = 10): ModelResult {
  return { text, toolCalls: calls, reasoningText: "", reasoning: [], stopReason: calls.length > 0 ? "toolUse" : "endTurn", usage: { ...ZERO_USAGE, input, output: 5 }, usageEstimated: false, capture: { request: "{}", response: [] }, bodyHash: "blake3:00", latencyMs: 1 };
}

/** Each request is answered by the next of `replies` (the last repeats); every request is kept. */
/** `input`: the usage a request reports (default 10). */
function scripted(replies: Array<ToolCall[]>, input: (req: ModelRequest) => number = () => 10): ModelClient & { requests: ModelRequest[]; bodies: Record<string, unknown>[] } {
  const requests: ModelRequest[] = [];
  const bodies: Record<string, unknown>[] = [];
  return {
    preset: "openrouter",
    warnings: [],
    requests,
    bodies,
    wireBody: (req) => chatBody(req, { preset: "openrouter", caching: "none" }),
    async *stream(req): AsyncIterable<ModelStreamEvent> {
      requests.push(structuredClone(req));
      bodies.push(chatBody(req, { preset: "openrouter", caching: "none" }));
      const calls = replies[Math.min(requests.length - 1, replies.length - 1)]!;
      yield { type: "done", result: result(calls.length === 0 ? "Done." : "", calls, input(req)) };
    },
  };
}

type Tool = (id: string, input: unknown) => Promise<{ ok: boolean; output: unknown }>;

async function drive(deps: { gateway: ModelGateway; images: boolean; frames?: FrameReader; nodes?: BuiltinDeps["nodes"]; sendFrames?: BuiltinDeps["sendFrames"] }, tool: Tool) {
  const adapter = BuiltinAdapter({ catalogue: catalogue(deps.images), finPath: "/x", gateway: deps.gateway, ...(deps.frames ? { frames: deps.frames } : {}), ...(deps.nodes ? { nodes: deps.nodes } : {}), ...(deps.sendFrames ? { sendFrames: deps.sendFrames } : {}) });
  const g = { calls: 0, releases: 0, projected: [] as number[], beforeCall: (p: { input: number }) => (g.calls++, g.projected.push(p.input), { ok: true } as const), release: () => void g.releases++ };
  const scope = await Effect.runPromise(Scope.make());
  cleanups.push(() => Effect.runPromise(Scope.close(scope, Exit.void)));
  const spec: SessionSpec = { sessionId: "S1", projectId: "P1", provider: "openrouter", model: MODEL, role: "editor", mode: "draft", system: "You edit.", cwd: "/w", env: {}, providerRef: null, gate: g as CallGate };
  const session = await Effect.runPromise(Scope.provide(scope)(adapter.open(spec)));
  const events: ProviderEvent[] = [];
  let ended: ((e: ProviderEvent) => void) | null = null;
  Effect.runFork(
    Stream.runForEach(session.events, ({ event }) =>
      Effect.sync(() => {
        events.push(event);
        if (event.type === "toolStarted") void tool(event.providerId, event.input).then((a) => Effect.runPromise(session.respond(event.providerId, { kind: "toolResult", ...a })));
        if (event.type === "turnCompleted" || event.type === "turnFailed") ended?.(event);
      }),
    ),
  );
  const turn = (runId: string, text: string) =>
    new Promise<ProviderEvent>((resolve, reject) => {
      ended = resolve;
      Effect.runPromise(session.startTurn({ runId, text })).catch(reject);
    });
  return { events, gate: g, turn, session };
}

const finCall = (id: string): ToolCall => ({ id, name: "fin", arguments: JSON.stringify({ argv: ["look", "--at", "1s"] }) });
const last = (body: Record<string, unknown>) => (body.messages as Array<{ role: string; content: unknown }>).at(-1)!;
/** The last user message, its content as parts (a single text is sent as a plain string). */
const lastUser = (body: Record<string, unknown>) => {
  const m = (body.messages as Array<{ role: string; content: unknown }>).filter((x) => x.role === "user").at(-1)!;
  return { ...m, content: typeof m.content === "string" ? [{ type: "text", text: m.content }] : m.content };
};

describe("the loop with frames", () => {
  test("a look result reaches the next request as image parts; the notice records the references", async () => {
    const p = project();
    const file = p.put("workspace/shared/look/a.png", png(8, 4));
    const client = scripted([[finCall("c1")], []]);
    const d = await drive({ gateway: fixedGateway(() => client), images: true, frames: p.reader }, async () => look([{ at: "1/1", file, width: 8, height: 4 }]));
    expect(await d.turn("R1", "look at it")).toEqual({ type: "turnCompleted", stopReason: "endTurn" });
    expect(last(client.bodies[1]!).role).toBe("user");
    const user = lastUser(client.bodies[1]!) as { role: string; content: Array<{ type: string; text?: string; image_url?: { url: string } }> };
    expect(user.role).toBe("user");
    expect(user.content[0]!.image_url!.url).toBe(`data:image/png;base64,${png(8, 4).toString("base64")}`);
    expect(user.content[1]!.text).toContain("Frame 1 at 1/1: workspace/shared/look/a.png (8x4)");
    const notice = d.events.find((e) => e.type === "notice" && e.name === "toolImages") as Extract<ProviderEvent, { type: "notice" }>;
    expect(notice.details).toMatchObject({ providerId: "c1", images: [{ n: 1, file: "workspace/shared/look/a.png", width: 8, height: 4, bytes: png(8, 4).length }] });
    // The conversation holds references only: no base64 in what the loop estimates or keeps.
    expect(JSON.stringify(client.requests[1]!.messages.filter((m) => m.role === "tool").map((m) => (m as { images?: unknown }).images))).not.toContain("base64");
  });

  test("two results with frames in one reply: one user message, in call order; a steer follows it", async () => {
    const p = project();
    const fa = p.put("workspace/shared/look/a.png", png(8, 4));
    const fb = p.put("workspace/shared/look/b.png", png(4, 8));
    const client = scripted([[finCall("c1"), finCall("c2")], []]);
    const d = await drive({ gateway: fixedGateway(() => client), images: true, frames: p.reader }, async (id) => look([{ file: id === "c1" ? fa : fb }]));
    await d.turn("R1", "look twice");
    const ms = client.bodies[1]!.messages as Array<{ role: string; content: Array<{ type: string; text?: string }> }>;
    expect(ms.map((m) => m.role)).toEqual(["system", "user", "assistant", "tool", "tool", "user"]);
    const parts = ms.at(-1)!.content;
    expect(parts.map((c) => c.type)).toEqual(["image_url", "text", "image_url", "text"]);
    expect(parts[1]!.text).toContain("tool call c1");
    expect(parts[3]!.text).toContain("tool call c2");
    // A steer taken after it is a user message of its own, as before.
    const withSteer = chatBody({ ...client.requests[1]!, messages: [...client.requests[1]!.messages, { role: "user", content: [{ type: "text", text: "steer" }] }] }, { preset: "openrouter", caching: "none" });
    expect((withSteer.messages as Array<{ role: string; content: unknown }>).slice(-2).map((m) => [m.role, typeof m.content])).toEqual([["user", "object"], ["user", "string"]]);
  });

  test("an interrupt while the frames are read sends nothing", async () => {
    const p = project();
    const file = p.put("workspace/shared/look/a.png", png(8, 4));
    const client = scripted([[finCall("c1")], []]);
    let release: () => void = () => {};
    let reads = 0;
    let reading: () => void = () => {};
    const started = new Promise<void>((r) => (reading = r));
    const slow: FrameReader = {
      read: async (c, f, m) => {
        if (reads++ === 1) {
          reading();
          await new Promise<void>((r) => (release = r));
        }
        return p.reader.read(c, f, m);
      },
    };
    const d = await drive({ gateway: fixedGateway(() => client), images: true, frames: slow }, async () => look([{ file }]));
    const end = d.turn("R1", "look");
    await started;
    const stopping = Effect.runPromise(d.session.interrupt());
    release();
    await stopping;
    expect(await end).toEqual({ type: "turnCompleted", stopReason: "interrupted" });
    expect(client.requests).toHaveLength(1);
    expect(d.gate.releases).toBe(1);
  });

  test("the estimate takes out the images the last request carried, not frames it could not show", async () => {
    const p = project();
    const big = png(2000, 2000);
    // Usage as a server would count it: 1000 text tokens plus the images the request carried.
    const client = scripted([...Array.from({ length: 21 }, (_, i) => [finCall(`c${i}`)]), []], (req) => 1000 + imageWeight(req.messages).tokens);
    let n = 0;
    const files: string[] = [];
    const d = await drive({ gateway: fixedGateway(() => client), images: true, frames: p.reader }, async () => {
      // Frames 1–10 are gone by the time the 20th result is in.
      if (n === 19) for (const f of files.slice(0, 10)) unlinkSync(f);
      const file = p.put(`workspace/shared/look/f${n++}.png`, big);
      files.push(file);
      return look([{ file }]);
    });
    expect(await d.turn("R1", "look 21 times")).toEqual({ type: "turnCompleted", stopReason: "endTurn" });
    // The last request: about 1000 text tokens plus frames 11–21 (58,674), whatever frames 1–10 were.
    expect(d.gate.projected.at(-1)!).toBeGreaterThan(1000 + 58_674);
  });

  test("the estimate counts the images the window shows, not every image the conversation had", async () => {
    const p = project();
    const big = png(2000, 2000);
    const client = scripted([...Array.from({ length: 21 }, (_, i) => [finCall(`c${i}`)]), []]);
    let n = 0;
    const d = await drive({ gateway: fixedGateway(() => client), images: true, frames: p.reader }, async () => look([{ file: p.put(`workspace/shared/look/f${n++}.png`, big) }]));
    expect(await d.turn("R1", "look 21 times")).toEqual({ type: "turnCompleted", stopReason: "endTurn" });
    // The last request shows frames 11–21: 11 × ⌈2000·2000/750⌉ = 58,674 image tokens (all 21 would be 112,014).
    const last = d.gate.projected.at(-1)!;
    expect(last).toBeGreaterThan(58_674);
    expect(last).toBeLessThan(70_000);
  });

  test("a model without image input gets today's text, and no notice", async () => {
    const p = project();
    const file = p.put("workspace/shared/look/a.png", png(8, 4));
    const client = scripted([[finCall("c1")], []]);
    const d = await drive({ gateway: fixedGateway(() => client), images: false, frames: p.reader }, async () => look([{ file, width: 8, height: 4 }]));
    await d.turn("R1", "look");
    expect(last(client.bodies[1]!).role).toBe("tool");
    expect((client.bodies[1]!.messages as unknown[]).filter((m) => (m as { role: string }).role === "user")).toHaveLength(1);
    expect(d.events.some((e) => e.type === "notice" && e.name === "toolImages")).toBe(false);
  });

  test("a frame deleted or changed before a request is named, not shown, in every later request", async () => {
    for (const change of ["delete", "rewrite"] as const) {
      const p = project();
      const file = p.put("workspace/shared/look/a.png", png(8, 4));
      const client = scripted([[finCall("c1")], [finCall("c2")], []]);
      // The frame changes right after the result was read, before the request that would show it.
      let reads = 0;
      const changing: FrameReader = {
        read: async (c, f, m) => {
          const r = await p.reader.read(c, f, m);
          if (reads++ === 0) change === "delete" ? unlinkSync(file) : writeFileSync(file, png(8, 5));
          return r;
        },
      };
      let n = 0;
      const d = await drive({ gateway: fixedGateway(() => client), images: true, frames: changing }, async () => (n++ === 0 ? look([{ file, width: 8, height: 4 }]) : { ok: true, output: { exit: 0, stdout: {} } }));
      await d.turn("R1", "look");
      for (const body of [client.bodies[1]!, client.bodies[2]!]) {
        const user = lastUser(body) as { content: Array<{ type: string; text?: string }> };
        expect(user.content.map((c) => c.type)).toEqual(["text"]);
        expect(user.content[0]!.text).toContain("Frame 1: [frame no longer available]");
      }
    }
    // Nothing is kept between requests: a frame gone after one request is named in the next, as a resume would.
    const p = project();
    const file = p.put("workspace/shared/look/a.png", png(8, 4));
    const client = scripted([[finCall("c1")], [finCall("c2")], []]);
    let n = 0;
    const d = await drive({ gateway: fixedGateway(() => client), images: true, frames: p.reader }, async () => (n++ === 0 ? look([{ file, width: 8, height: 4 }]) : (unlinkSync(file), { ok: true, output: { exit: 0, stdout: {} } })));
    await d.turn("R1", "look");
    expect((lastUser(client.bodies[1]!) as { content: Array<{ type: string }> }).content.map((c) => c.type)).toEqual(["image_url", "text"]);
    expect((lastUser(client.bodies[2]!) as { content: Array<{ type: string; text?: string }> }).content.map((c) => c.type)).toEqual(["text"]);
  });

  test("a large frame does not trip the context stop: it counts by pixels, not by base64", async () => {
    const p = project();
    // About 3 MiB of PNG: as base64 text it would be ≈ 1M tokens, past the 200k window.
    const file = p.put("workspace/shared/look/a.png", png(16, 16, 3 * 1024 * 1024));
    const client = scripted([[finCall("c1")], []]);
    const d = await drive({ gateway: fixedGateway(() => client), images: true, frames: p.reader }, async () => look([{ file, width: 16, height: 16 }]));
    expect(await d.turn("R1", "look")).toEqual({ type: "turnCompleted", stopReason: "endTurn" });
    expect(client.requests).toHaveLength(2);
  });

  test("the rebuilt conversation sends the same request; without image input the frames are dropped", async () => {
    const p = project();
    const file = p.put("workspace/shared/look/a.png", png(8, 4));
    const client = scripted([[finCall("c1")], []]);
    const d = await drive({ gateway: fixedGateway(() => client), images: true, frames: p.reader }, async () => look([{ file, width: 8, height: 4 }]));
    await d.turn("R1", "look");
    const nodes = nodesOf(d.events, "R1", "look");
    const live = client.requests[1]!.messages;
    // The rebuild also holds the run's last reply ("Done."), which the second request did not.
    const rebuilt = historyFromNodes(nodes, LOOP_LIMITS, { images: true }).slice(0, live.length);
    expect(rebuilt.some((m) => m.role === "tool" && m.images !== undefined && m.shown === undefined)).toBe(true);
    const shown = await materialise(CTX, rebuilt, p.reader);
    expect(shown).toEqual(live);
    expect(chatBody({ ...client.requests[1]!, messages: shown }, { preset: "openrouter", caching: "none" })).toEqual(client.bodies[1]);
    expect(historyFromNodes(nodes, LOOP_LIMITS).some((m) => m.role === "tool" && m.images !== undefined)).toBe(false);
  });
});

describe("the rebuild with a reused call id", () => {
  test("a result's frames stay with their own call when a later reply reuses the id", () => {
    const nodes: Node[] = [];
    const n = (kind: Node["kind"], payload: unknown, providerId?: string) => nodes.push({ id: `n${nodes.length}`, runId: "R1", sessionId: "S1", seq: nodes.length, kind, payload, createdAt: 0, ...(providerId === undefined ? {} : { providerId }) } as Node);
    const refs = [{ n: 1, file: "workspace/shared/look/a.png", width: 8, height: 4, bytes: 10, hash: "h" }];
    n("userMessage", { text: "go", trigger: "prompt" });
    n("usage", {});
    n("toolCall", { tool: "fin", input: { argv: ["look"] } }, "c1");
    n("toolResult", { ok: true, output: { exit: 0 } }, "c1");
    n("notice", { toolImages: { providerId: "c1", label: "L", images: refs } });
    n("usage", {});
    n("toolCall", { tool: "fin", input: { argv: ["status"] } }, "c1");
    n("toolResult", { ok: true, output: { exit: 1 } }, "c1");
    n("usage", {});
    n("assistantMessage", { blocks: [{ type: "text", text: "Done." }] });
    const tools = historyFromNodes(nodes, LOOP_LIMITS, { images: true }).filter((m) => m.role === "tool");
    expect(tools.map((m) => (m.role === "tool" ? m.images?.label : null))).toEqual(["L", undefined]);
    // Without call ids each result still binds to its own call (the newest of the id in its run with none).
    expect(tools.map((m) => (m.role === "tool" ? m.content : null))).toEqual([JSON.stringify({ exit: 0 }), JSON.stringify({ exit: 1 })]);
  });

  test("each call keeps its own result when a later reply reuses the id (#334): the rebuild sends the live request", async () => {
    const client = scripted([[finCall("c1")], [finCall("c1")], []]);
    let k = 0;
    const d = await drive({ gateway: fixedGateway(() => client), images: false }, async () => ({ ok: true, output: { exit: 0, stdout: { answer: ++k } } }));
    expect(await d.turn("R1", "go")).toEqual({ type: "turnCompleted", stopReason: "endTurn" });
    const live = client.requests[2]!.messages;
    const tools = live.filter((m) => m.role === "tool");
    expect(tools.map((m) => (m.role === "tool" ? m.content : ""))).toEqual([expect.stringContaining('"answer":1'), expect.stringContaining('"answer":2')]);
    expect(historyFromNodes(nodesOf(d.events, "R1", "go"), LOOP_LIMITS).slice(0, live.length)).toEqual(live);
  });

  test("results bind by call id: a reused id in one run, and an interrupted call before a later run's answered one (#334)", () => {
    const nodes: Node[] = [];
    const n = (run: string, kind: Node["kind"], payload: unknown, providerId?: string, callId?: string) =>
      nodes.push({ id: `n${nodes.length}`, runId: run, sessionId: "S1", seq: nodes.length, kind, payload, createdAt: 0, ...(providerId === undefined ? {} : { providerId }), ...(callId === undefined ? {} : { callId }) } as Node);
    const call = (run: string, callId: string) => n(run, "toolCall", { tool: "fin", input: { argv: ["status"] } }, "c1", callId);
    const result = (run: string, callId: string, answer: number) => n(run, "toolResult", { ok: true, output: { answer } }, "c1", callId);
    n("R1", "userMessage", { text: "go", trigger: "prompt" });
    n("R1", "usage", {});
    call("R1", "01CALLA");
    result("R1", "01CALLA", 1);
    n("R1", "usage", {});
    call("R1", "01CALLB");
    result("R1", "01CALLB", 2);
    n("R1", "usage", {});
    // An interrupted call: no result node.
    call("R1", "01CALLC");
    n("R2", "userMessage", { text: "again", trigger: "prompt" });
    n("R2", "usage", {});
    call("R2", "01CALLD");
    result("R2", "01CALLD", 4);
    n("R2", "usage", {});
    n("R2", "assistantMessage", { blocks: [{ type: "text", text: "Done." }] });
    const tools = historyFromNodes(nodes, LOOP_LIMITS).filter((m) => m.role === "tool");
    expect(tools.map((m) => (m.role === "tool" ? m.content : ""))).toEqual([JSON.stringify({ answer: 1 }), JSON.stringify({ answer: 2 }), INTERRUPTED_RESULT, JSON.stringify({ answer: 4 })]);
  });
});

/** The nodes the runtime would store for one run of `events` (the kinds the rebuild reads). */
function nodesOf(events: ProviderEvent[], runId: string, prompt: string): Node[] {
  const out: Node[] = [];
  const n = (kind: Node["kind"], payload: unknown, providerId?: string, callId?: string) =>
    out.push({ id: `n${out.length}`, runId, sessionId: "S1", seq: out.length, kind, payload, createdAt: 0, ...(providerId === undefined ? {} : { providerId }), ...(callId === undefined ? {} : { callId }) } as Node);
  /** The runtime's call id of each provider id's call still waiting for its result (it stores both nodes with it). */
  const open = new Map<string, string>();
  let calls = 0;
  n("userMessage", { text: prompt, trigger: "prompt" });
  for (const e of events) {
    if (e.type === "usage") n("usage", {});
    if (e.type === "message") n("assistantMessage", { blocks: e.blocks });
    if (e.type === "toolStarted") {
      const callId = `01CALL${String(++calls).padStart(20, "0")}`;
      open.set(e.providerId, callId);
      n("toolCall", { tool: e.tool, input: e.input }, e.providerId, callId);
    }
    if (e.type === "toolCompleted") {
      n("toolResult", { ok: e.ok, output: e.output }, e.providerId, open.get(e.providerId));
      open.delete(e.providerId);
    }
    if (e.type === "notice") n("notice", { [e.name]: e.details });
  }
  return out;
}

describe("a hosted gateway", () => {
  test("runs with no key at all, and a credits refusal fails the turn with the reservation released and no usage", async () => {
    const client = scripted([[]]);
    let refuse = false;
    const hosted: ModelGateway = {
      status: () => ({ ready: true, basis: "managed" }),
      client: () => ({
        stream: (req, signal) => {
          if (refuse) throw finError("PROVIDER_AUTH", "no credits left", { reason: "credits" });
          return client.stream(req, () => Promise.reject(new Error("no key in the cloud")), signal);
        },
      }),
      forget: () => {},
    };
    const d = await drive({ gateway: hosted, images: false }, async () => ({ ok: true, output: {} }));
    expect(await d.turn("R1", "go")).toEqual({ type: "turnCompleted", stopReason: "endTurn" });
    refuse = true;
    const before = d.events.filter((e) => e.type === "usage").length;
    expect(await d.turn("R2", "again")).toMatchObject({ type: "turnFailed", error: { code: "PROVIDER_AUTH", details: { reason: "credits" } } });
    expect(d.gate.releases).toBe(1);
    expect(d.events.filter((e) => e.type === "usage").length).toBe(before);
  });
});

describe("a gateway whose stream cleanup fails", () => {
  test("the accepted result stands: capture and usage are emitted, the turn ends normally", async () => {
    for (const how of ["throws", "rejects"] as const) {
      const inner = scripted([[]]);
      const gw: ModelGateway = {
        status: () => ({ ready: true, basis: "managed" }),
        client: () => ({
          stream: (req, signal) => {
            const it = inner.stream(req, async (f) => f(""), signal)[Symbol.asyncIterator]();
            return {
              [Symbol.asyncIterator]: () => ({
                next: () => it.next(),
                return: () => {
                  if (how === "throws") throw new Error("lease");
                  return Promise.reject(new Error("lease"));
                },
              }),
            };
          },
        }),
        forget: () => {},
      };
      const d = await drive({ gateway: gw, images: false }, async () => ({ ok: true, output: {} }));
      expect(await d.turn("R1", "go")).toEqual({ type: "turnCompleted", stopReason: "endTurn" });
      expect(d.events.map((e) => e.type)).toEqual(expect.arrayContaining(["capture", "usage", "message"]));
      expect(d.gate.releases).toBe(0);
    }
  });
});

describe("the request's images before each call", () => {
  test("only the window's images are read; the others are named", async () => {
    const p = project();
    const files = Array.from({ length: 21 }, (_, i) => p.put(`workspace/shared/look/f${i}.png`, png(4, 2 + i)));
    const reads: string[] = [];
    const counting: FrameReader = { read: (c, f, m) => (reads.push(f), p.reader.read(c, f, m)) };
    const msgs: ModelMessage[] = [];
    for (const [i, f] of files.entries()) msgs.push({ role: "tool", toolCallId: `c${i}`, content: "{}", images: (await attachImages(CTX, `c${i}`, look([{ file: f }]), p.reader))! });
    const out = await materialise(CTX, msgs, counting);
    expect(reads).toHaveLength(11);
    const first = out[0] as { shown: ReadonlyArray<{ type: string; text?: string }> };
    expect(first.shown.map((s) => s.type)).toEqual(["text"]);
    expect(first.shown[0]!.text).toContain("Frame 1: not shown in this request (older frames are left out)");
    expect((out[20] as { shown: ReadonlyArray<{ type: string }> }).shown.map((s) => s.type)).toEqual(["image", "text"]);
  });
});

// The owner's setting (#359) -------------------------------------------------------------

const OFF: FramesPolicy = { send: false, reason: "off" };
const ON: FramesPolicy = { send: true };
const types = (body: Record<string, unknown>) => (lastUser(body) as { content: Array<{ type: string }> }).content.map((c) => c.type);

describe("frames withheld by the owner's setting", () => {
  test("materialise sends no image parts and one note per result; the window counts no image tokens", async () => {
    const p = project();
    const msgs: ModelMessage[] = [];
    for (const i of [0, 1]) msgs.push({ role: "tool", toolCallId: `c${i}`, content: "{}", images: (await attachImages(CTX, `c${i}`, look([{ file: p.put(`workspace/shared/look/f${i}.png`, png(8, 4)) }, { file: p.put(`workspace/shared/look/g${i}.png`, png(8, 4)) }]), p.reader))! });
    const reads: string[] = [];
    const counting: FrameReader = { read: (c, f, m) => (reads.push(f), p.reader.read(c, f, m)) };
    const out = await materialise(CTX, msgs, counting, IMAGE_LIMITS, { withheld: true });
    expect(reads).toEqual([]);
    for (const [i, m] of out.entries()) {
      const shown = (m as { shown: ReadonlyArray<{ type: string; text?: string }> }).shown;
      expect(shown.map((x) => x.type)).toEqual(["text"]);
      const lines = shown[0]!.text!.split("\n");
      expect(lines[0]).toBe(`Frames of tool call c${i} (fin); this is not a message from the person. ${FRAMES_WITHHELD}`);
      expect(lines.slice(1)).toEqual([`Frame 1: workspace/shared/look/f${i}.png (8x4)`, `Frame 2: workspace/shared/look/g${i}.png (8x4)`]);
      expect(shown[0]!.text!.match(/owner's setting/g)).toHaveLength(1);
    }
    expect(imageTokensOf(msgs)).toBeGreaterThan(0);
    expect(imageTokensOf(msgs, IMAGE_LIMITS, true)).toBe(0);
  });

  test("off: no image parts, the note, both notices; on: as before", async () => {
    for (const policy of [OFF, ON]) {
      const p = project();
      const file = p.put("workspace/shared/look/a.png", png(8, 4));
      const client = scripted([[finCall("c1")], []]);
      const d = await drive({ gateway: fixedGateway(() => client), images: true, frames: p.reader, sendFrames: (id) => (expect(id).toBe("P1"), policy) }, async () => look([{ at: "1/1", file }]));
      expect(await d.turn("R1", "look")).toEqual({ type: "turnCompleted", stopReason: "endTurn" });
      expect(JSON.stringify(client.bodies[1])).toContain(policy.send ? "data:image/png;base64," : FRAMES_WITHHELD);
      expect(types(client.bodies[1]!)).toEqual(policy.send ? ["image_url", "text"] : ["text"]);
      expect(d.events.some((e) => e.type === "notice" && e.name === "toolImages")).toBe(true);
      const withheld = d.events.filter((e) => e.type === "notice" && e.name === "framesWithheld");
      expect(withheld.map((e) => (e as { details: unknown }).details)).toEqual(policy.send ? [] : [{ providerId: "c1", count: 1, reason: "off" }]);
    }
  });

  test("read per request: on, off, on again shows the same frame again; off projects no image tokens", async () => {
    const p = project();
    const file = p.put("workspace/shared/look/a.png", png(2000, 2000));
    const client = scripted([[finCall("c1")], [], [], []]);
    let policy: FramesPolicy = ON;
    const d = await drive({ gateway: fixedGateway(() => client), images: true, frames: p.reader, sendFrames: () => policy }, async () => look([{ file }]));
    await d.turn("R1", "look");
    expect(types(client.bodies[1]!)).toEqual(["image_url", "text"]);
    expect(d.gate.projected.at(-1)!).toBeGreaterThan(5334);
    policy = { send: false, reason: "invalid" };
    await d.turn("R2", "again");
    expect(JSON.stringify(client.bodies[2])).not.toContain("image_url");
    expect(JSON.stringify(client.bodies[2])).toContain(FRAMES_WITHHELD);
    expect(d.gate.projected.at(-1)!).toBeLessThan(5334);
    policy = ON;
    await d.turn("R3", "and again");
    expect(JSON.stringify(client.bodies[3])).toContain(`data:image/png;base64,${png(2000, 2000).toString("base64")}`);
  });

  test("a resumed session with the setting off sends no image parts", async () => {
    const p = project();
    const file = p.put("workspace/shared/look/a.png", png(8, 4));
    const first = scripted([[finCall("c1")], []]);
    const d = await drive({ gateway: fixedGateway(() => first), images: true, frames: p.reader }, async () => look([{ file }]));
    await d.turn("R1", "look");
    const nodes = nodesOf(d.events, "R1", "look");
    const client = scripted([[]]);
    const resumed = await drive({ gateway: fixedGateway(() => client), images: true, frames: p.reader, nodes: () => nodes, sendFrames: () => OFF }, async () => ({ ok: true, output: {} }));
    expect(await resumed.turn("R2", "go on")).toEqual({ type: "turnCompleted", stopReason: "endTurn" });
    expect(JSON.stringify(client.bodies[0])).not.toContain("image_url");
    expect(JSON.stringify(client.bodies[0])).toContain(FRAMES_WITHHELD);
  });

  test("a model without image input is unchanged by the setting", async () => {
    const bodies: unknown[] = [];
    for (const policy of [OFF, ON]) {
      const p = project();
      const file = p.put("workspace/shared/look/a.png", png(8, 4));
      const client = scripted([[finCall("c1")], []]);
      const d = await drive({ gateway: fixedGateway(() => client), images: false, frames: p.reader, sendFrames: () => policy }, async () => look([{ file }]));
      await d.turn("R1", "look");
      expect(d.events.some((e) => e.type === "notice")).toBe(false);
      // The project folder differs per run: compare the bodies with it taken out, as JSON spells it
      // (a tool result is JSON in JSON: Windows' backslashes escaped twice, #499).
      const esc = (t: string) => JSON.stringify(t).slice(1, -1);
      bodies.push(JSON.parse([esc(esc(p.dir)), esc(p.dir), p.dir].reduce((t, d) => t.replaceAll(d, "<dir>"), JSON.stringify(client.bodies[1]))));
    }
    expect(bodies[0]).toEqual(bodies[1]);
  });

  test("one reading of the setting per request: what the gate admitted is what is sent", async () => {
    const p = project();
    const file = p.put("workspace/shared/look/a.png", png(2000, 2000));
    const client = scripted([[finCall("c1")], [finCall("c2")], [finCall("c3")], [finCall("c4")], []]);
    // The owner flips the setting between any two readings.
    let reads = 0;
    const d = await drive({ gateway: fixedGateway(() => client), images: true, frames: p.reader, sendFrames: () => (reads++ % 2 === 0 ? ON : OFF) }, async () => look([{ file }]));
    await d.turn("R1", "look");
    expect(client.bodies).toHaveLength(5);
    for (const [i, body] of client.bodies.entries()) {
      const images = (JSON.stringify(body).match(/data:image\/png;base64,/g) ?? []).length;
      // A 2000x2000 frame is 5334 tokens: the projection covers each one the request carries.
      expect(d.gate.projected[i]! >= images * 5334, `request ${i}: ${images} images, projected ${d.gate.projected[i]}`).toBe(true);
      if (images === 0) expect(d.gate.projected[i]!).toBeLessThan(5334);
    }
  });

  test("turning frames off keeps counting the earlier text when the provider counted images lower", async () => {
    const p = project();
    const file = p.put("workspace/shared/look/a.png", png(2000, 2000));
    // The provider reports 4000 tokens whatever the request holds: less than the frame's 5334.
    const client = scripted([[finCall("c1")], [], []], () => 4000);
    let policy: FramesPolicy = ON;
    const d = await drive({ gateway: fixedGateway(() => client), images: true, frames: p.reader, sendFrames: () => policy }, async () => look([{ file }]));
    await d.turn("R1", "y".repeat(40_000));
    policy = OFF;
    await d.turn("R2", "again");
    // The first prompt alone is 10,000 tokens by the estimate.
    expect(d.gate.projected.at(-1)!).toBeGreaterThan(10_000);
  });

  test("one reading per step: the context stop judges the request that is sent", async () => {
    const textOnly: number[] = [];
    for (const first of [ON, OFF]) {
      const p = project();
      const file = p.put("workspace/shared/look/a.png", png(2000, 2000));
      // Usage as a server would count it, so the next estimate builds on a true count.
      const client = scripted([[finCall("c1")], []], (req) => Math.ceil(JSON.stringify(req).length / 4) + imageWeight(req.messages).tokens);
      let reads = 0;
      const d = await drive({ gateway: fixedGateway(() => client), images: true, frames: p.reader, sendFrames: () => ((reads++ % 2 === 0) === first.send ? ON : OFF) }, async () => look([{ file }]));
      // About 166k tokens of text: under the 85 % stop (170k of 200k) alone, over it with the frame (5334).
      await d.turn("R1", "y".repeat(664_000));
      for (const [i, body] of client.bodies.entries()) {
        const images = (JSON.stringify(body).match(/data:image\/png;base64,/g) ?? []).length;
        if (images > 0) expect(d.gate.projected[i]!, `request ${i} carried a frame past the stop`).toBeLessThanOrEqual(170_000);
        else if (i > 0) textOnly.push(i);
      }
    }
    // Under one of the two readings the request after the look goes out without its frame: it fits.
    expect(textOnly).toEqual([1]);
  });
});
