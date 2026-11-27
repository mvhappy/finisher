// The Lottie rows' page side (6F Task 17, `specs/lottie.spec.ts`): the shipped Lottie worker
// (`lottie/worker.js`, dotlottie-web vendored beside it, the main wasm build) driven through its
// host (`lottie/host.ts`) with client Lottie forced on (independent of `lottie/client.json`,
// on since Task 18). The template is generated here (a rectangle moving across a 200 × 120 composition, packed
// as a stored dotLottie 1 archive); nothing is downloaded. Test tooling, never shipped.
import { LottieHost } from "./lottie/host.ts";
import { compileMain } from "./raster-host.ts";

/** Not a literal: the glue is `dist/wasm/`'s, which the type check never sees. */
const WASM_GLUE: string = "./wasm/fin_wasm.js";

interface Glue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  blake3Hex(bytes: Uint8Array): string;
  LottieTemplate: new (bytes: Uint8Array) => { rasterSize(scale: number): { width: number; height: number }; free(): void };
}

const CRC_TABLE = Array.from({ length: 256 }, (_, n) => {
  let c = n;
  for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
  return c >>> 0;
});
const crc32 = (b: Uint8Array) => {
  let c = 0xffffffff;
  for (const x of b) c = (CRC_TABLE[(c ^ x) & 0xff] as number) ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
};

/** A zip of `files`, stored (no compression), as a dotLottie archive is read. */
export function storedZip(files: readonly (readonly [string, string])[]): Uint8Array {
  const enc = new TextEncoder();
  const parts: Uint8Array[] = [];
  const central: Uint8Array[] = [];
  let offset = 0;
  for (const [name, text] of files) {
    const n = enc.encode(name);
    const body = enc.encode(text);
    const crc = crc32(body);
    const local = new DataView(new ArrayBuffer(30));
    [[0, 0x04034b50, 4], [4, 20, 2], [14, crc, 4], [18, body.length, 4], [22, body.length, 4], [26, n.length, 2]].forEach(([at, v, w]) => (w === 4 ? local.setUint32(at as number, v as number, true) : local.setUint16(at as number, v as number, true)));
    const dir = new DataView(new ArrayBuffer(46));
    [[0, 0x02014b50, 4], [4, 20, 2], [6, 20, 2], [16, crc, 4], [20, body.length, 4], [24, body.length, 4], [28, n.length, 2], [42, offset, 4]].forEach(([at, v, w]) => (w === 4 ? dir.setUint32(at as number, v as number, true) : dir.setUint16(at as number, v as number, true)));
    parts.push(new Uint8Array(local.buffer), n, body);
    central.push(new Uint8Array(dir.buffer), n);
    offset += 30 + n.length + body.length;
  }
  const size = central.reduce((s, p) => s + p.length, 0);
  const end = new DataView(new ArrayBuffer(22));
  end.setUint32(0, 0x06054b50, true);
  end.setUint16(8, files.length, true);
  end.setUint16(10, files.length, true);
  end.setUint32(12, size, true);
  end.setUint32(16, offset, true);
  const all = [...parts, ...central, new Uint8Array(end.buffer)];
  const out = new Uint8Array(all.reduce((s, p) => s + p.length, 0));
  let at = 0;
  for (const p of all) {
    out.set(p, at);
    at += p.length;
  }
  return out;
}

/** A 200 × 120, 30 fps, 30-frame template: a red rectangle moving from x = 20 to x = 180, its fill a colour slot. */
export function movingRect(): string {
  const ks = { o: { a: 0, k: 100 }, r: { a: 0, k: 0 }, p: { a: 0, k: [0, 0, 0] }, a: { a: 0, k: [0, 0, 0] }, s: { a: 0, k: [100, 100, 100] } };
  const pos = { a: 1, k: [{ t: 0, s: [20, 60], o: { x: [0], y: [0] }, i: { x: [1], y: [1] } }, { t: 29, s: [180, 60] }] };
  return JSON.stringify({
    v: "5.7.0", fr: 30, ip: 0, op: 30, w: 200, h: 120,
    slots: { fill: { p: { a: 0, k: [1, 0, 0] } } },
    layers: [{ ty: 4, ind: 1, ip: 0, op: 30, st: 0, sr: 1, ks, shapes: [{ ty: "rc", p: pos, s: { a: 0, k: [30, 30] }, r: { a: 0, k: 0 } }, { ty: "fl", c: { a: 0, k: [1, 0, 0], sid: "fill" }, o: { a: 0, k: 100 } }] }],
  });
}

export interface LottieFrameSeen {
  time: string;
  ok: boolean;
  error?: unknown;
  width: number;
  height: number;
  frame: number;
  bytes: number;
  /** Pixels with any alpha. */
  drawn: number;
  /** The mean x of drawn pixels (the rectangle's place). */
  meanX: number;
  /** The first drawn pixel, straight RGBA. */
  first: number[];
}

export interface LottieWorkerReport {
  /** The wasm's ladder size of the scale asked (what every frame must be). */
  raster: { width: number; height: number };
  frames: LottieFrameSeen[];
}

async function workerFrames(scale: number, times: readonly string[]): Promise<LottieWorkerReport> {
  const g = (await import(new URL(WASM_GLUE, import.meta.url).href)) as Glue;
  await g.default({ module_or_path: new URL("wasm/fin_wasm_bg.wasm", import.meta.url) });
  const archive = storedZip([
    ["manifest.json", JSON.stringify({ version: "1.0", animations: [{ id: "main" }] })],
    ["animations/main.json", movingRect()],
  ]);
  const t = new g.LottieTemplate(archive);
  const raster = t.rasterSize(scale);
  t.free();
  const verdict = { state: "pass" as const, blake3: g.blake3Hex(archive), side: 1024 };
  const module = await compileMain(new URL("wasm/fin_wasm_bg.wasm", import.meta.url));
  const host = new LottieHost({ enabled: true, module, spawn: () => new Worker(new URL("lottie/worker.js", import.meta.url), { type: "module" }) as never });
  const frames: LottieFrameSeen[] = [];
  try {
    for (const time of times) {
      const graphic = JSON.stringify({ asset: "lt1", time, slots: { fill: [0, 0, 1, 1] } });
      const r = await host.draw({ layer: "g1", asset: "lt1", verdict, bytes: async () => archive, draw: { graphic, scale, pins: "{}" } });
      if (!r.ok) {
        frames.push({ time, ok: false, error: r.error, width: 0, height: 0, frame: -1, bytes: 0, drawn: 0, meanX: 0, first: [] });
        continue;
      }
      const f = r.frame;
      let drawn = 0;
      let sumX = 0;
      let first: number[] = [];
      for (let i = 0; i < f.width * f.height; i++) {
        if ((f.rgba[i * 4 + 3] as number) === 0) continue;
        if (drawn === 0) first = [...f.rgba.subarray(i * 4, i * 4 + 4)];
        drawn++;
        sumX += i % f.width;
      }
      frames.push({ time, ok: true, width: f.width, height: f.height, frame: f.frame, bytes: f.rgba.length, drawn, meanX: drawn === 0 ? 0 : sumX / drawn, first });
    }
  } finally {
    host.close();
  }
  return { raster, frames };
}

export const lottieRows = { workerFrames };
export type LottieRows = typeof lottieRows;
