// The ingest rows' page side (6F Task 9, `specs/ingest.spec.ts`): a generated AV1 frame-id clip
// decoded by the browser's `VideoDecoder` (chunks from `fin-wasm`'s demux), each frame drawn by
// `fin-wasm`'s WebGPU compositor through both ingests (`src/ingest.ts`: `copyExternalImageToTexture`
// and `VideoFrame.copyTo` planes) and read back, and compared in the page: the two ingests with each
// other (`external_copy_t1`, the shipped `measureIngest` on the first frame), and the planes ingest
// with the CPU reference of the same planes (`ref-<frame>-<plan>.rgba`, rendered natively by
// `fin-wasm`'s `ingest_fixtures` example from dav1d's planes, which the browser's equal: T3). The
// fixtures are served by the spec at `ingest-fixtures/` beside the page. Test tooling, never shipped.
import { colourTagsOf, fullFramePlan, type IngestCompositor, measureIngest, setPlanes, type T1, t1 } from "./ingest.ts";
import { lottieUpload, writeLottieFrame } from "./lottie/upload.ts";

const FIXTURES = "ingest-fixtures/";
/** Not a literal: the glue is `dist/wasm/`'s, which the type check never sees. */
const WASM_GLUE: string = "./wasm/fin_wasm.js";

interface DemuxLike {
  insert(at: number, bytes: Uint8Array): void;
  open(): unknown;
  chunk(n: number, key: boolean): unknown;
  take(): { data: Uint8Array; key: boolean; durUs: number } | undefined;
  readonly codec: string;
  readonly description: Uint8Array;
  readonly codedWidth: number;
  readonly codedHeight: number;
  readonly samples: number;
  free(): void;
}
interface CompositorLike extends IngestCompositor {
  removePicture(key: string): void;
  renderReadback(planJson: string, width: number, height: number): Promise<{ readonly rgba: Uint8Array; readonly skipped: ReadonlyArray<{ item: string; code: string; details: Record<string, unknown> }> }>;
  setPicture(asset: string, width: number, height: number, colour: string, rgba: Uint8Array): void;
  importTexture(asset: string, texture: unknown, width: number, height: number, displayWidth: number, displayHeight: number, colour: string, premultiplied: boolean): void;
  device(): GPUDevice;
  importBitmap(asset: string, bitmap: ImageBitmap, colour: string, displayWidth: number, displayHeight: number): Promise<void>;
  adapterJson(): string;
  free(): void;
}
interface Glue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  ProxyDemux: new (len: number) => DemuxLike;
  Compositor: { open(canvasFormat: string): Promise<CompositorLike> };
}

let glue: Promise<Glue> | undefined;
function wasm(): Promise<Glue> {
  return (glue ??= (async () => {
    const g = (await import(new URL(WASM_GLUE, import.meta.url).href)) as Glue;
    await g.default({ module_or_path: new URL("wasm/fin_wasm_bg.wasm", import.meta.url) });
    return g;
  })());
}

async function fixture(file: string): Promise<Uint8Array> {
  const res = await fetch(FIXTURES + file);
  if (!res.ok) throw new Error(`${file}: HTTP ${res.status}`);
  return new Uint8Array(await res.arrayBuffer());
}

const hex = (b: ArrayBuffer): string => Array.from(new Uint8Array(b), (x) => x.toString(16).padStart(2, "0")).join("");

/** Every frame of `file`, decoded by `VideoDecoder`; `undefined` when the shell decodes no such stream. */
async function decodeAll(g: Glue, file: string): Promise<{ codec: string; frames: VideoFrame[] | undefined }> {
  const bytes = await fixture(file);
  const demux = new g.ProxyDemux(bytes.length);
  try {
    demux.insert(0, bytes);
    if (demux.open() !== undefined) throw new Error(`${file}: the demux wants more than the whole file`);
    const config: VideoDecoderConfig = { codec: demux.codec, description: demux.description, codedWidth: demux.codedWidth, codedHeight: demux.codedHeight };
    if (typeof VideoDecoder === "undefined" || (await VideoDecoder.isConfigSupported(config)).supported !== true) return { codec: config.codec, frames: undefined };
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
    return { codec: config.codec, frames: out };
  } finally {
    demux.free();
  }
}

export interface IngestPlan {
  readonly name: string;
  readonly width: number;
  readonly height: number;
  readonly plan: unknown;
}

export interface PlanRow {
  readonly frame: number;
  readonly plan: string;
  /** External ingest against planes ingest, this plan; `null` when the copy was refused. */
  readonly externalVsPlanes: T1 | null;
  /** Planes ingest against the CPU reference of the same planes. */
  readonly planesVsReference: T1;
  /** External ingest against the CPU reference (recorded). */
  readonly externalVsReference: T1 | null;
  /** Why the browser refused `copyExternalImageToTexture(VideoFrame)`. */
  readonly refused?: string;
  /** Recorded only: the frame through `createImageBitmap` and `copyExternalImageToTexture(ImageBitmap)` (not a shipped path) against the planes ingest. */
  readonly bitmapVsPlanes?: T1 | string;
}

export interface IngestReport {
  readonly supported: boolean;
  readonly codec: string;
  readonly adapter?: unknown;
  readonly canvasFormat?: string;
  /** Each frame's packed I420 planes as the browser decoded them (SHA-256). */
  readonly planes?: string[];
  /** The colour tags the planes ingest read from the first frame's `VideoColorSpace`. */
  readonly colour?: unknown;
  /** The shipped measure on the first frame: its choice and the two ingests' T1. */
  readonly measure?: { readonly ingest: string; readonly t1: T1 | null; readonly refused?: string; readonly lost?: boolean };
  readonly rows?: PlanRow[];
}

/** Packed I420 of `frame` (as the decode rows hash it). */
async function packed(frame: VideoFrame): Promise<string> {
  const w = frame.codedWidth;
  const h = frame.codedHeight;
  const cw = (w + 1) >> 1;
  const ch = (h + 1) >> 1;
  const buf = new Uint8Array(w * h + 2 * cw * ch);
  await frame.copyTo(buf, { layout: [{ offset: 0, stride: w }, { offset: w * h, stride: cw }, { offset: w * h + cw * ch, stride: cw }] });
  return hex(await crypto.subtle.digest("SHA-256", buf));
}

/** The rows: every frame of `o.file` through both ingests and every plan, compared in the page. */
async function rows(o: { file: string; plans: IngestPlan[] }): Promise<IngestReport> {
  const g = await wasm();
  const { codec, frames } = await decodeAll(g, o.file);
  if (frames === undefined) return { supported: false, codec };
  const canvasFormat = navigator.gpu.getPreferredCanvasFormat();
  const c = await g.Compositor.open(canvasFormat);
  try {
    const planes: string[] = [];
    for (const f of frames) planes.push(await packed(f));
    // The planes rows first: an external copy can take the device down (Electron).
    const viaPlanes = new Map<string, Uint8Array>();
    const vsReference = new Map<string, T1>();
    for (const [i, f] of frames.entries()) {
      for (const p of o.plans) {
        await setPlanes(c, "clip", f);
        const got = (await c.renderReadback(JSON.stringify(p.plan), p.width, p.height)).rgba;
        viaPlanes.set(`${i}/${p.name}`, got);
        vsReference.set(`${i}/${p.name}`, t1(got, await fixture(`ref-${i}-${p.name}.rgba`)));
      }
    }
    const m = await measureIngest(c, frames[0]!);
    const out: PlanRow[] = [];
    for (const [i, f] of frames.entries()) {
      for (const p of o.plans) {
        const json = JSON.stringify(p.plan);
        const key = `${i}/${p.name}`;
        const mine = viaPlanes.get(key)!;
        const reference = await fixture(`ref-${i}-${p.name}.rgba`);
        let external: Uint8Array | null = null;
        let refused: string | undefined = m.lost === true ? `the device was lost: ${m.refused}` : undefined;
        let bitmapVsPlanes: T1 | string = refused ?? "not tried";
        if (m.lost !== true) {
          try {
            await c.importVideoFrame("clip", f, 0, 0);
            external = (await c.renderReadback(json, p.width, p.height)).rgba;
          } catch (e) {
            refused = String((e as { message?: unknown })?.message ?? e);
          }
          try {
            const bmp = await createImageBitmap(f);
            await c.importBitmap("clip", bmp, "srgb", 0, 0);
            bitmapVsPlanes = t1((await c.renderReadback(json, p.width, p.height)).rgba, mine);
            bmp.close();
          } catch (e) {
            bitmapVsPlanes = String((e as { message?: unknown })?.message ?? e);
          }
        }
        out.push({
          frame: i,
          plan: p.name,
          externalVsPlanes: external === null ? null : t1(external, mine),
          planesVsReference: vsReference.get(key)!,
          externalVsReference: external === null ? null : t1(external, reference),
          ...(refused === undefined ? {} : { refused }),
          bitmapVsPlanes,
        });
      }
    }
    return { supported: true, codec, adapter: JSON.parse(c.adapterJson()), canvasFormat, planes, colour: JSON.parse(colourTagsOf(frames[0]!.colorSpace)), measure: { ingest: m.ingest, t1: m.t1, ...(m.refused === undefined ? {} : { refused: m.refused }), ...(m.lost === true ? { lost: true } : {}) }, rows: out };
  } finally {
    for (const f of frames) f.close();
    try {
      c.free();
    } catch {
      // A render that failed left it borrowed; the page is torn down after the row.
    }
  }
}

/** A straight frame as dotlottie-web's raw buffer is: a colour gradient under an alpha ramp from transparent to opaque. */
function straightFrame(w: number, h: number): { straight: Uint8Array; premultiplied: Uint8Array } {
  const straight = new Uint8Array(w * h * 4);
  const premultiplied = new Uint8Array(w * h * 4);
  for (let y = 0; y < h; y++) {
    for (let x = 0; x < w; x++) {
      const i = 4 * (y * w + x);
      const a = Math.floor(((x + y) * 255) / (w + h - 2));
      const c = [(x * 9 + 31) % 256, (y * 13 + 17) % 256, (((x ^ y) * 5) + 11) % 256];
      c.forEach((v, k) => {
        straight[i + k] = v;
        premultiplied[i + k] = Math.floor((v * a + 127) / 255);
      });
      straight[i + 3] = a;
      premultiplied[i + 3] = a;
    }
  }
  return { straight, premultiplied };
}

/**
 * The Lottie upload on a GPU (Task 17's hand-off): a straight frame written into a texture on the
 * compositor's device by `lottie/upload.ts` (one `writeTexture` of the bytes as they are) and
 * handed over as `premultiplied: false`, against the same frame premultiplied as native does it
 * (`round(c·a/255)`) and set as an RGBA picture; two plans (filling the frame over black; scaled,
 * turned and faded).
 */
async function lottieUploadRows(): Promise<Array<{ plan: string; t1: T1 }>> {
  const g = await wasm();
  const c = await g.Compositor.open(navigator.gpu.getPreferredCanvasFormat());
  try {
    const [w, h] = [61, 37];
    const { straight, premultiplied } = straightFrame(w, h);
    const frame = { width: w, height: h, display: { width: w, height: h }, frame: 0, rgba: straight };
    const device = c.device();
    const u = lottieUpload(frame);
    const texture = device.createTexture(u.texture as GPUTextureDescriptor);
    const picture = writeLottieFrame(device.queue as never, texture, frame);
    c.importTexture("tex", texture, picture.size.width, picture.size.height, picture.display.width, picture.display.height, "srgb", picture.premultiplied);
    c.setPicture("raster", w, h, "srgb", premultiplied);
    const layer = (asset: string, scale: number, rotation: number, opacity: number) => ({ item: "g1", kind: "image", track: "V1", local: "0", source: { asset, time: "0" }, transform: { position: [3.5, -2], scale: [scale, scale], rotation, anchor: [0.5, 0.5] }, crop: { left: 0, right: 0, top: 0, bottom: 0 }, opacity, blend: "normal" });
    const out: Array<{ plan: string; t1: T1 }> = [];
    for (const [name, scale, rotation, opacity] of [["fill", 1.3, 0, 1], ["placed", 0.47, 11, 0.8]] as const) {
      const plan = (asset: string) => JSON.stringify({ timeline: "lottie", t: "0", resolution: { width: 80, height: 48 }, layers: [layer(asset, scale, rotation, opacity)] });
      const viaTexture = (await c.renderReadback(plan("tex"), 80, 48)).rgba;
      const viaRaster = (await c.renderReadback(plan("raster"), 80, 48)).rgba;
      out.push({ plan: name, t1: t1(viaTexture, viaRaster) });
    }
    texture.destroy();
    return out;
  } finally {
    try {
      c.free();
    } catch {
      // A render that failed left it borrowed.
    }
  }
}

/** A layer of the review rows (`kind`, at `local`, placed by `position` and `scale`). */
const reviewLayer = (item: string, kind: string, local: string, asset: string, position: [number, number], scale: number) => ({ item, kind, track: "V1", local, source: { asset, time: local }, transform: { position, scale: [scale, scale], rotation: 0, anchor: [0.5, 0.5] }, crop: { left: 0, right: 0, top: 0, bottom: 0 }, opacity: 1, blend: "normal" });
const solid = (w: number, h: number, rgba: readonly number[]): Uint8Array => {
  const out = new Uint8Array(w * h * 4);
  for (let i = 0; i < out.length; i += 4) out.set(rgba, i);
  return out;
};
const pixel = (rgba: Uint8Array, w: number, x: number, y: number): number[] => Array.from(rgba.subarray(4 * (y * w + x), 4 * (y * w + x) + 4));

/**
 * The review rows (Task 9 review B2–B4) on the real compositor:
 * - `removed`: a picture set under a layer's key draws; once removed (the layer's skip) the layer
 *   draws nothing and is the compositor's `LAYER_UNAVAILABLE {reason: notYet}`;
 * - `nested`: one timeline nested twice at two times, its clip child `c1` in both: each instance
 *   draws its own picture (`c1@1` red on the left, `c1@3` green on the right);
 * - `texture`: a page texture of another size or format than `importTexture` is told is refused,
 *   and one that is what it says draws.
 */
async function reviewRows(): Promise<{ removed: unknown; nested: unknown; texture: unknown }> {
  const g = await wasm();
  const c = await g.Compositor.open(navigator.gpu.getPreferredCanvasFormat());
  const [W, H] = [64, 32];
  const frame = (layers: unknown[]) => JSON.stringify({ timeline: "review", t: "0", resolution: { width: W, height: H }, layers });
  try {
    c.setPicture("c1@0", 4, 4, "srgb", solid(4, 4, [255, 0, 0, 255]));
    const one = frame([reviewLayer("c1", "clip", "0", "v1", [0, 0], 1)]);
    const drawn = await c.renderReadback(one, W, H);
    c.removePicture("c1@0");
    const after = await c.renderReadback(one, W, H);
    const removed = { drawn: pixel(drawn.rgba, W, 32, 16), after: pixel(after.rgba, W, 32, 16), skipped: after.skipped.map((s) => [s.item, s.code, s.details.reason]) };

    c.setPicture("c1@1", 4, 4, "srgb", solid(4, 4, [255, 0, 0, 255]));
    c.setPicture("c1@3", 4, 4, "srgb", solid(4, 4, [0, 255, 0, 255]));
    const inner = (item: string, local: string, x: number) => ({ ...reviewLayer(item, "nested", local, "", [x, 0], 0.5), source: undefined, nested: { timeline: "inner", time: local, resolution: { width: W, height: H } }, children: [reviewLayer("c1", "clip", local, "v1", [0, 0], 1)] });
    const twice = await c.renderReadback(frame([inner("n1", "1", -16), inner("n2", "3", 16)]), W, H);
    const nested = { left: pixel(twice.rgba, W, 16, 16), right: pixel(twice.rgba, W, 48, 16), skipped: twice.skipped.length };

    const device = c.device();
    const tex = (w: number, h: number, format: GPUTextureFormat) => device.createTexture({ size: { width: w, height: h }, format, usage: GPUTextureUsage.COPY_DST | GPUTextureUsage.TEXTURE_BINDING });
    const refusal = (f: () => void): unknown => {
      try {
        f();
        return null;
      } catch (e) {
        return { code: (e as { code?: string }).code, details: (e as { details?: unknown }).details };
      }
    };
    const wrongSize = tex(3, 2, "rgba8unorm");
    const wrongFormat = tex(4, 2, "bgra8unorm");
    const right = tex(4, 2, "rgba8unorm");
    device.queue.writeTexture({ texture: right }, solid(4, 2, [0, 0, 255, 255]), { bytesPerRow: 16, rowsPerImage: 2 }, { width: 4, height: 2 });
    const texture = {
      size: refusal(() => c.importTexture("t1", wrongSize, 4, 2, 0, 0, "srgb", true)),
      format: refusal(() => c.importTexture("t1", wrongFormat, 4, 2, 0, 0, "srgb", true)),
      right: refusal(() => c.importTexture("t1@0", right, 4, 2, 0, 0, "srgb", true)),
      drawn: pixel((await c.renderReadback(frame([reviewLayer("t1", "graphic", "0", "lottie", [0, 0], 1)]), W, H)).rgba, W, 32, 16),
    };
    for (const t of [wrongSize, wrongFormat, right]) t.destroy();
    return { removed, nested, texture };
  } finally {
    try {
      c.free();
    } catch {
      // A render that failed left it borrowed.
    }
  }
}

/** The plan `measureIngest` draws (exported for the spec's record). */
/** A refusal (`{code, message, details}`) as an `Error` the runner prints. */
const readable =
  <A extends unknown[], R>(f: (...a: A) => Promise<R>) =>
  async (...a: A): Promise<R> => {
    try {
      return await f(...a);
    } catch (e) {
      throw e instanceof Error ? e : new Error(JSON.stringify(e));
    }
  };

export const ingestRows = { rows: readable(rows), lottieUpload: readable(lottieUploadRows), review: readable(reviewRows), fullFramePlan };
export type IngestRows = typeof ingestRows;
