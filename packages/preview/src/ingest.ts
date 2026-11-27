/**
 * A decoded frame into the compositor (6F Decision 4): two ingests.
 *
 * - `external`: `copyExternalImageToTexture(VideoFrame)` into an `rgba8unorm` texture (one GPU
 *   copy; the browser converts YUV to RGB), drawn as a texture picture.
 * - `planes`: `VideoFrame.copyTo` into tight I420 or NV12 planes, drawn by the compositor's YUV
 *   ingest, which is native's exactly (the frame's colour tags, the same matrix and range).
 *
 * Because the browser does the conversion of the first, **parity is measured, not assumed**:
 * [`measureIngest`] draws one frame both ways (a clip filling the frame, read back) and keeps
 * `external` only when the two are within T1 (spec §13.3) on this browser and OS; otherwise
 * `planes`. The compositor provider measures once per mount on its first frame and reports the
 * choice (`ProviderReport.ingest`); the harness's `external_copy_t1` runs the same measure.
 */

/** Tolerance T1 (spec §13.3, `fin_compositor::compare`): PSNR over R, G, B; per-channel max and the fraction of pixels past 2. */
export interface T1 {
  readonly psnr: number;
  readonly maxAbs: number;
  readonly over2: number;
}

/** `fin_compositor::compare::t1` of two RGBA8 images (different lengths: as far apart as images can be). */
export function t1(a: Uint8Array, b: Uint8Array): T1 {
  if (a.length !== b.length || a.length % 4 !== 0) return { psnr: 0, maxAbs: 255, over2: 1 };
  const pixels = a.length / 4;
  let sq = 0;
  let maxAbs = 0;
  let over = 0;
  for (let i = 0; i < a.length; i += 4) {
    let worst = 0;
    for (let k = 0; k < 4; k++) {
      const d = Math.abs(a[i + k]! - b[i + k]!);
      if (k < 3) sq += d * d;
      if (d > worst) worst = d;
    }
    if (worst > maxAbs) maxAbs = worst;
    if (worst > 2) over++;
  }
  const psnr = sq === 0 ? Infinity : 10 * Math.log10((255 * 255) / (sq / (pixels * 3)));
  return { psnr, maxAbs, over2: pixels === 0 ? 0 : over / pixels };
}

/** Whether `m` is within T1: ≤ 0.1 % of pixels past 2/255, max ≤ 8/255, PSNR ≥ 50 dB. */
export function passesT1(m: T1): boolean {
  return m.over2 <= 0.001 && m.maxAbs <= 8 && m.psnr >= 50;
}

export type Ingest = "external" | "planes";

/** What the ingests need of `fin-wasm`'s `Compositor`. */
export interface IngestCompositor {
  /** Settles once the copy's validation scope answered: a copy refused or left invalid rejects with its cause. */
  importVideoFrame(key: string, frame: VideoFrame, displayWidth: number, displayHeight: number): Promise<void>;
  setFrame(asset: string, format: string, width: number, height: number, data: Uint8Array, layoutJson: string, colourJson: string, displayWidth: number, displayHeight: number): void;
  renderReadback(planJson: string, width: number, height: number): Promise<{ readonly rgba: Uint8Array; readonly skipped: readonly unknown[] }>;
}

/** The colour tags of a frame (`ColourTags` JSON) from its `VideoColorSpace`; untagged fields as a proxy's (BT.709, limited, left siting). */
export function colourTagsOf(cs: VideoColorSpaceInit | null | undefined): string {
  const primaries = ({ bt709: "bt709", bt470bg: "bt601_625", smpte170m: "bt601_525", bt2020: "bt2020", smpte432: "displayP3" } as Record<string, string>)[cs?.primaries ?? ""] ?? "bt709";
  const transfer = ({ bt709: "bt709", smpte170m: "bt709", iec61966_2_1: "srgb", pq: "pq", hlg: "hlg", linear: "linear" } as Record<string, string>)[cs?.transfer ?? ""] ?? "bt709";
  const matrix = ({ bt709: "bt709", bt470bg: "bt601", smpte170m: "bt601", bt2020_ncl: "bt2020Ncl", rgb: "identity" } as Record<string, string>)[cs?.matrix ?? ""] ?? "bt709";
  return JSON.stringify({ primaries, transfer, matrix, range: cs?.fullRange === true ? "full" : "limited", siting: "left" });
}

/** The frame's visible size (its coded size when it has no visible rect). */
function visible(frame: VideoFrame): { width: number; height: number } {
  const r = frame.visibleRect;
  return r === null ? { width: frame.codedWidth, height: frame.codedHeight } : { width: r.width, height: r.height };
}

/** `frame`'s visible planes copied tight (`VideoFrame.copyTo`) into `asset`'s picture: the `planes` ingest. I420 and NV12 only. */
export async function setPlanes(c: IngestCompositor, asset: string, frame: VideoFrame, display?: { width: number; height: number }): Promise<void> {
  const format = frame.format;
  if (format !== "I420" && format !== "NV12") throw { code: "UNSUPPORTED_PIXEL_FORMAT", message: `the planes ingest reads I420 or NV12, not ${String(format)}`, details: { format: String(format), reason: "the compositor reads 4:2:0 as I420, NV12 or P010" } };
  const { width, height } = visible(frame);
  const cw = (width + 1) >> 1;
  const ch = (height + 1) >> 1;
  const layout = format === "I420" ? [{ offset: 0, stride: width }, { offset: width * height, stride: cw }, { offset: width * height + cw * ch, stride: cw }] : [{ offset: 0, stride: width }, { offset: width * height, stride: 2 * cw }];
  const data = new Uint8Array(width * height + 2 * cw * ch);
  await frame.copyTo(data, { layout });
  c.setFrame(asset, format, width, height, data, JSON.stringify(layout), colourTagsOf(frame.colorSpace), display?.width ?? 0, display?.height ?? 0);
}

/** `frame` into `asset`'s picture by `ingest`. */
export async function importFrame(c: IngestCompositor, asset: string, frame: VideoFrame, ingest: Ingest, display?: { width: number; height: number }): Promise<void> {
  if (ingest === "external") await c.importVideoFrame(asset, frame, display?.width ?? 0, display?.height ?? 0);
  else await setPlanes(c, asset, frame, display);
}

/** A plan drawing `asset` as a clip filling a `width × height` frame. */
export function fullFramePlan(asset: string, width: number, height: number): string {
  return JSON.stringify({
    timeline: "ingest",
    t: "0",
    resolution: { width, height },
    layers: [
      {
        item: "ingest",
        kind: "clip",
        track: "V1",
        local: "0",
        source: { asset, time: "0" },
        transform: { position: [0, 0], scale: [1, 1], rotation: 0, anchor: [0.5, 0.5] },
        crop: { left: 0, right: 0, top: 0, bottom: 0 },
        opacity: 1,
        blend: "normal",
      },
    ],
  });
}

export interface IngestMeasure {
  readonly ingest: Ingest;
  /** The two ingests' T1; `null` when the browser refused the external copy. */
  readonly t1: T1 | null;
  /** Why the external copy was refused (the browser's message). */
  readonly refused?: string;
  /**
   * The copy lost the device (Electron on SwiftShader: `copyExternalImageToTexture(VideoFrame)` takes
   * every device of the page down). The compositor is unusable afterwards: open another.
   */
  readonly lost?: boolean;
  readonly external: Uint8Array | null;
  readonly planes: Uint8Array;
}

/**
 * Draws `frame` both ways (as `asset`, a clip filling the frame) and picks `external` when the two
 * are within T1. A copy the browser refuses ("Failed to copy content from video element"), leaves
 * invalid (the frame drawn after it fails validation) or that loses the device (`lost`) is `planes`
 * too. Measured on this repository's Linux harness (SwiftShader): Chromium and Electron leave the
 * texture invalid, so the choice there is `planes`. The frame stays open.
 */
export async function measureIngest(c: IngestCompositor, frame: VideoFrame, asset = "ingest probe"): Promise<IngestMeasure> {
  const { width, height } = visible(frame);
  const plan = fullFramePlan(asset, width, height);
  await setPlanes(c, asset, frame);
  const planes = (await c.renderReadback(plan, width, height)).rgba;
  try {
    await c.importVideoFrame(asset, frame, 0, 0);
  } catch (e) {
    return { ingest: "planes", t1: null, refused: String((e as { message?: unknown })?.message ?? e), external: null, planes };
  }
  let external: Uint8Array;
  try {
    external = (await c.renderReadback(plan, width, height)).rgba;
  } catch (e) {
    // A copy the browser takes but cannot do (Chromium on SwiftShader with Vulkan: the texture is
    // left invalid, a validation error) is refused as well; one that lost the device says so.
    const code = (e as { code?: unknown })?.code;
    const refused = String((e as { message?: unknown })?.message ?? code ?? e);
    return { ingest: "planes", t1: null, refused, ...(code === "GPU_DEVICE_LOST" ? { lost: true } : {}), external: null, planes };
  }
  const m = t1(external, planes);
  return { ingest: passesT1(m) ? "external" : "planes", t1: m, external, planes };
}
