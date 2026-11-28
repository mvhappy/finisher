// The H.264 decode host row's page side (6F Tasks 24–25, spec §12 *(verify)*, `specs/h264.spec.ts`):
// a frame-id clip the OS encoder made (VideoToolbox on macOS) is demuxed by `fin-wasm` and decoded
// by the browser's `VideoDecoder` with the hardware preference the row names; each frame's id is read
// from its Y plane (`fin_media::frame_id`, from the parity build). Which decoder ran is not
// knowable from JavaScript: the spec reads it from Chromium's media log. Test tooling, never shipped.
import type { DemuxLike } from "./decode/gop-fetcher.ts";

/** Not literals: `dist/wasm/`'s glue and the parity build's, which the type check never sees. */
const MAIN_GLUE: string = "./wasm/fin_wasm.js";
const PARITY_GLUE: string = "./parity-wasm/fin_wasm_parity.js";
const FIXTURES = "h264-fixtures/";
/** How long `flush` may take for one clip before the row reports the decoder as stalled. */
const FLUSH_TIMEOUT_MS = 30_000;

interface MainGlue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  ProxyDemux: new (len: number) => DemuxLike;
}
interface ParityGlue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  readIdY(y: Uint8Array, width: number, height: number): number | undefined;
}

const glues = new Map<string, Promise<unknown>>();
function glue<T>(path: string, wasm: string): Promise<T> {
  let g = glues.get(path);
  if (g === undefined) {
    g = (async () => {
      const m = (await import(new URL(path, import.meta.url).href)) as T & { default(o: { module_or_path: URL }): Promise<unknown> };
      await m.default({ module_or_path: new URL(wasm, import.meta.url) });
      return m;
    })();
    glues.set(path, g);
  }
  return g as Promise<T>;
}

export interface H264Frame {
  /** The frame's place in presentation order (the rank of its timestamp, the sample's presentation time). */
  index: number;
  format: string | null;
  width: number;
  height: number;
  /** The frame id read from its Y plane, `null` when none reads (or the frame has no readable planes). */
  id: number | null;
}

export interface H264Report {
  codec: string;
  hardwareAcceleration: HardwareAcceleration;
  /** `VideoDecoder.isConfigSupported` with that preference: a hint, never proof (Decision 8). */
  supported: boolean;
  /** The decoder's error, if `configure` or a decode failed. */
  error: string | null;
  samples: number;
  frames: H264Frame[];
  /** Wall time from the first `decode` to the end of `flush`. */
  decodeMs: number;
}

/** The visible Y plane of `frame`, tight (plane 0 of every planar YUV format), or `null`. */
async function yPlane(frame: VideoFrame, width: number, height: number): Promise<Uint8Array | null> {
  if (frame.format === null) return null;
  const buf = new Uint8Array(frame.allocationSize());
  const layout = await frame.copyTo(buf);
  const { offset, stride } = layout[0]!;
  const y = new Uint8Array(width * height);
  for (let r = 0; r < height; r++) y.set(buf.subarray(offset + r * stride, offset + r * stride + width), r * width);
  return y;
}

/** Decodes every sample of `file` with `hardwareAcceleration` and reads each frame's id. */
async function decode(file: string, hardwareAcceleration: HardwareAcceleration): Promise<H264Report> {
  const [main, parity] = await Promise.all([glue<MainGlue>(MAIN_GLUE, "wasm/fin_wasm_bg.wasm"), glue<ParityGlue>(PARITY_GLUE, "parity-wasm/fin_wasm_parity_bg.wasm")]);
  const res = await fetch(FIXTURES + file);
  if (!res.ok) throw new Error(`${file}: HTTP ${res.status}`);
  const bytes = new Uint8Array(await res.arrayBuffer());
  const demux = new main.ProxyDemux(bytes.length);
  try {
    demux.insert(0, bytes);
    if (demux.open() !== undefined) throw new Error(`${file}: the demux wants more than the whole file`);
    const config: VideoDecoderConfig = { codec: demux.codec, description: demux.description, codedWidth: demux.codedWidth, codedHeight: demux.codedHeight, hardwareAcceleration };
    const base = { codec: config.codec, hardwareAcceleration, samples: demux.samples };
    const supported = typeof VideoDecoder !== "undefined" && (await VideoDecoder.isConfigSupported(config)).supported === true;
    if (typeof VideoDecoder === "undefined") return { ...base, supported, error: "no VideoDecoder", frames: [], decodeMs: 0 };
    const pts: number[] = [];
    let failure: Error | undefined;
    // Each frame is read and closed as it comes out: a hardware decoder outputs into a fixed pool of
    // surfaces (D3D11 on Windows), and one whose frames are all held stops decoding, so `flush`
    // would never resolve (6F Task 25).
    const read: Array<Promise<Omit<H264Frame, "index"> & { timestamp: number }>> = [];
    const output = (f: VideoFrame): void => {
      read.push(
        (async () => {
          try {
            const { width, height } = f.visibleRect ?? { width: f.codedWidth, height: f.codedHeight };
            const y = await yPlane(f, width, height);
            return { timestamp: f.timestamp, format: f.format, width, height, id: y === null ? null : (parity.readIdY(y, width, height) ?? null) };
          } finally {
            f.close();
          }
        })(),
      );
    };
    const decoder = new VideoDecoder({ output, error: (e) => (failure ??= e) });
    const started = performance.now();
    try {
      decoder.configure(config);
      for (let n = 0; n < demux.samples; n++) {
        if (demux.chunk(n, false) !== undefined) throw new Error(`${file}: sample ${n} is not held`);
        const c = demux.take()!;
        // Stamped with the presentation time: with B-frames the output comes in that order.
        pts.push(c.ptsUs);
        decoder.decode(new EncodedVideoChunk({ type: c.key ? "key" : "delta", timestamp: c.ptsUs, duration: c.durUs, data: c.data }));
        (c as { free?: () => void }).free?.();
      }
      // A decoder that stops answering is a result, not a hang of the row.
      let timer: ReturnType<typeof setTimeout> | undefined;
      const stalled = new Promise<never>((_, reject) => (timer = setTimeout(() => reject(new Error(`flush did not resolve in ${FLUSH_TIMEOUT_MS} ms (${read.length} of ${demux.samples} frames out)`)), FLUSH_TIMEOUT_MS)));
      try {
        await Promise.race([decoder.flush(), stalled]);
      } finally {
        clearTimeout(timer);
      }
    } catch (e) {
      failure ??= e as Error;
    }
    const decodeMs = performance.now() - started;
    if (decoder.state !== "closed") decoder.close();
    const rank = new Map([...pts].sort((a, b) => a - b).map((t, i) => [t, i]));
    const frames: H264Frame[] = (await Promise.all(read)).map(({ timestamp, ...f }) => ({ index: rank.get(timestamp) ?? -1, ...f }));
    return { ...base, supported, error: failure === undefined ? null : `${failure.name}: ${failure.message}`, frames, decodeMs };
  } finally {
    demux.free();
  }
}

export const h264Rows = { decode };
export type H264Rows = typeof h264Rows;
