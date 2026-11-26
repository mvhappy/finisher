// The decode rows' page side (6F Task 13, `specs/decode.spec.ts`): the shipped decode path
// (`DecoderPool`, `GopFetcher`, `FrameRing`, `CapUrls`) over `fin-wasm`'s demux and sampling rule
// and the browser's `VideoDecoder`, fed the generated fixtures the spec serves (with byte ranges)
// at `decode-fixtures/` beside the page. Every frame is read back as I420 planes and hashed, so
// the spec compares it with dav1d's planes of the same frame. Test tooling, never shipped.
import { DecoderPool, type FrameLike, type SourceFramesLike } from "./decode/pool.ts";
import type { DemuxLike } from "./decode/gop-fetcher.ts";
import { CapUrls, type CapTarget } from "./session/cap-urls.ts";
import type { MediaUrlResult } from "./session/rpc.ts";

const FIXTURES = "decode-fixtures/";
/** Not a literal: the glue is `dist/wasm/`'s, which the type check never sees. */
const WASM_GLUE: string = "./wasm/fin_wasm.js";

interface Glue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  ProxyDemux: new (len: number) => DemuxLike;
  SourceFrames: new (tableBin: Uint8Array) => SourceFramesLike;
}

let glue: Promise<Glue> | undefined;
function wasm(): Promise<Glue> {
  return (glue ??= (async () => {
    const g = (await import(new URL(WASM_GLUE, import.meta.url).href)) as Glue;
    await g.default({ module_or_path: new URL("wasm/fin_wasm_bg.wasm", import.meta.url) });
    return g;
  })());
}

export interface FrameHash {
  /** The original frame index the frame came back as (its timestamp). */
  index: number;
  format: string | null;
  width: number;
  height: number;
  /** SHA-256 of the Y, U and V planes packed without padding (`null` when the frame is not I420). */
  sha256: string | null;
}

export interface T3Report {
  supported: boolean;
  codec: string;
  frames: FrameHash[];
}

export interface ProbeAnswer {
  label: string;
  index: number | null;
  tier: string | null;
  stale: boolean;
  outOfRange: boolean;
  frame: FrameHash | null;
}

const hex = (b: ArrayBuffer): string => Array.from(new Uint8Array(b), (x) => x.toString(16).padStart(2, "0")).join("");

/** The frame's visible I420 planes, packed, hashed (`VideoFrame.copyTo` with a tight layout). */
async function hashFrame(frame: VideoFrame, index: number): Promise<FrameHash> {
  const { width, height } = frame.visibleRect ?? { width: frame.codedWidth, height: frame.codedHeight };
  const base = { index, format: frame.format, width, height };
  if (frame.format !== "I420") return { ...base, sha256: null };
  const cw = (width + 1) >> 1;
  const ch = (height + 1) >> 1;
  const buf = new Uint8Array(width * height + 2 * cw * ch);
  await frame.copyTo(buf, {
    layout: [
      { offset: 0, stride: width },
      { offset: width * height, stride: cw },
      { offset: width * height + cw * ch, stride: cw },
    ],
  });
  return { ...base, sha256: hex(await crypto.subtle.digest("SHA-256", buf)) };
}

async function fixtureBytes(file: string): Promise<Uint8Array> {
  const res = await fetch(FIXTURES + file);
  if (!res.ok) throw new Error(`${file}: HTTP ${res.status}`);
  return new Uint8Array(await res.arrayBuffer());
}

/** T3: every frame of `file` decoded by `VideoDecoder` (chunks from `fin-wasm`'s demux), hashed. */
async function t3(file: string): Promise<T3Report> {
  const g = await wasm();
  const bytes = await fixtureBytes(file);
  const demux = new g.ProxyDemux(bytes.length);
  try {
    demux.insert(0, bytes);
    if (demux.open() !== undefined) throw new Error(`${file}: the demux wants more than the whole file`);
    const config: VideoDecoderConfig = { codec: demux.codec, description: demux.description, codedWidth: demux.codedWidth, codedHeight: demux.codedHeight };
    if (typeof VideoDecoder === "undefined" || (await VideoDecoder.isConfigSupported(config)).supported !== true) return { supported: false, codec: config.codec, frames: [] };
    const out: VideoFrame[] = [];
    let failure: Error | undefined;
    const decoder = new VideoDecoder({ output: (f) => out.push(f), error: (e) => (failure ??= e) });
    decoder.configure(config);
    for (let n = 0; n < demux.samples; n++) {
      if (demux.chunk(n, false) !== undefined) throw new Error(`${file}: sample ${n} is not held`);
      const c = demux.take()!;
      decoder.decode(new EncodedVideoChunk({ type: c.key ? "key" : "delta", timestamp: n, duration: c.durUs, data: c.data }));
      (c as { free?: () => void }).free?.();
    }
    await decoder.flush().catch((e: Error) => (failure ??= e));
    if (decoder.state !== "closed") decoder.close();
    if (failure !== undefined) throw failure;
    const frames: FrameHash[] = [];
    for (const f of out) {
      frames.push(await hashFrame(f, f.timestamp));
      f.close();
    }
    return { supported: true, codec: config.codec, frames };
  } finally {
    demux.free();
  }
}

/**
 * The frame-id row: a `DecoderPool` over the fixture proxy (`proxy` as `proxy.mp4`, `table` as
 * `table.bin`, both read through `CapUrls` with byte ranges), asked for the frame at each probe
 * time in three passes: forward (playback steps through the ring and the decoder's queue),
 * backward (each step a seek), and the midpoints again as a fast drag (the `540` lane; the
 * fixture stands for both tiers). Each answer's frame is hashed.
 */
async function frameIds(o: { proxy: string; table: string; probes: Array<{ label: string; num: number; den: number }> }): Promise<{ forward: ProbeAnswer[]; backward: ProbeAnswer[]; drag: ProbeAnswer[] }> {
  const g = await wasm();
  const files: Record<string, string> = { "proxy.mp4": o.proxy, "table.bin": o.table };
  const mint = async (t: CapTarget): Promise<MediaUrlResult> => {
    const file = "file" in t ? files[t.file] : undefined;
    if (file === undefined) throw new Error(`no fixture for ${JSON.stringify(t)}`);
    return { url: new URL(FIXTURES + file, location.href).pathname, expiresAt: Date.now() + 600_000 } as MediaUrlResult;
  };
  const caps = new CapUrls({ rpc: { mediaUrl: mint }, baseUrl: location.origin, mint });
  const notices: unknown[] = [];
  // The drag pass's wall clock: 1 ms a request, so a frame a request is a fast drag.
  const clock = { t: 0 };
  const pool = new DecoderPool({
    rpc: {
      mediaProxy: async (p) => ({ asset: p.asset, tier: p.tier ?? "1080", codec: "av1", key: `fixture-${p.tier ?? "1080"}`, state: "ready", job: null }),
      jobsWatch: () => {
        throw new Error("no job is watched here");
      },
    },
    caps,
    projectId: "harness",
    codec: "av1",
    now: () => clock.t,
    createDemux: (len) => new g.ProxyDemux(len),
    createSourceFrames: (bin) => new g.SourceFrames(bin),
    onEvent: (e) => notices.push(e),
  });
  const ask = async (p: { label: string; num: number; den: number }, dragging: boolean): Promise<ProbeAnswer> => {
    clock.t += dragging ? 1 : 1_000;
    const a = await pool.seek("fixture", { num: p.num, den: p.den }, { dragging });
    if (a.stale) throw new Error(`${p.label}: no frame (${a.reason}): ${JSON.stringify(notices)}`);
    const frame = a.frame === null ? null : await hashFrame(a.frame as unknown as VideoFrame, (a.frame as FrameLike).timestamp);
    return { label: p.label, index: a.index, tier: a.tier, stale: a.stale, outOfRange: a.outOfRange, frame };
  };
  try {
    const forward: ProbeAnswer[] = [];
    for (const p of o.probes) forward.push(await ask(p, false));
    const backward: ProbeAnswer[] = [];
    for (const p of [...o.probes].reverse()) backward.push(await ask(p, false));
    const drag: ProbeAnswer[] = [];
    for (const p of o.probes.filter((x) => x.label.startsWith("mid "))) drag.push(await ask(p, true));
    return { forward, backward, drag };
  } finally {
    pool.close();
  }
}

export const decodeRows = { t3, frameIds };
export type DecodeRows = typeof decodeRows;
