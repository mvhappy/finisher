// T2's browser side (6F Task 18, Decision 20; `specs/t2.spec.ts`). The corpus `t2_native` wrote
// (each pass's JSON and slot document, served by the spec at `t2/`) is drawn by the shipped
// player code: `LottieLayer` (`lottie/slots.ts`: `PLAYER_CONFIG`, the slot document applied as
// it is, the frame stepped off and back after a change, the raw buffer copied) over the
// vendored dotlottie-web through the Lottie worker's own player factory (`engineOf`). Only what
// `fin-wasm` would answer is fixed by the case here: the template is the pass's JSON, already
// prepared as the look loads it, the raster is the case's size and the frame the case's frame.
// Each frame's raw buffer (straight RGBA8, dotlottie-web's `buffer`) is posted gzipped to
// `t2-out/<case>.rgba` as it is; the comparison (straight, against the native frames
// un-premultiplied by thorvg's own rule, PSNR) is `t2_native compare`'s, natively. Test tooling,
// never shipped.
import { LottieLayer, type LottieTemplateLike, type Size } from "./lottie/slots.ts";
import { engineOf } from "./lottie/worker.ts";

/** One case of `manifest.json` as the page needs it. */
export interface T2Case {
  readonly name: string;
  readonly json: string;
  readonly slots: string | null;
  readonly frame: number;
  readonly width: number;
  readonly height: number;
}

type DotLottieClass = Parameters<typeof engineOf>[1];

let dotLottie: Promise<DotLottieClass> | undefined;
/** dotlottie-web as the Lottie worker loads it: vendored beside the page, its wasm URL set. */
function loadDotLottie(): Promise<DotLottieClass> {
  dotLottie ??= (async () => {
    const dl = (await import(new URL("vendor/dotlottie-web/index.js", import.meta.url).href)) as { DotLottie: DotLottieClass };
    dl.DotLottie.setWasmUrl(new URL("vendor/dotlottie-web/dotlottie-player.wasm", import.meta.url).href);
    await dl.DotLottie.preload();
    return dl.DotLottie;
  })();
  return dotLottie;
}

/** What `fin-wasm`'s `LottieTemplate` answers, fixed by the case: the JSON to load once, its slot document, the size and frame asked. */
class CaseTemplate implements LottieTemplateLike {
  readonly #json: string;
  readonly #slots: string | null;
  readonly #intrinsic: Size;
  #loaded = false;
  raster: Size = { width: 1, height: 1 };
  frameAsked = 0;

  constructor(json: string, slots: string | null) {
    this.#json = json;
    this.#slots = slots;
    const t = JSON.parse(json) as { w: number; h: number };
    this.#intrinsic = { width: t.w, height: t.h };
  }
  intrinsic(): Size {
    return this.#intrinsic;
  }
  rasterSize(): Size {
    return this.raster;
  }
  frame(): number {
    return this.frameAsked;
  }
  imageAssets(): [string, string][] {
    return [];
  }
  sizeGate(): void {}
  prepareFrame() {
    if (this.#loaded) return { slots: "keep" as const };
    this.#loaded = true;
    return { load: this.#json, slots: this.#slots === null ? ("keep" as const) : { set: this.#slots } };
  }
  forget(): void {
    this.#loaded = false;
  }
  free(): void {}
}

async function text(url: string): Promise<string> {
  const r = await fetch(url);
  if (!r.ok) throw new Error(`${url}: ${r.status}`);
  return r.text();
}

async function gzip(bytes: Uint8Array): Promise<ArrayBuffer> {
  return new Response(new Blob([bytes as Uint8Array<ArrayBuffer>]).stream().pipeThrough(new CompressionStream("gzip"))).arrayBuffer();
}

/** One template pass of the corpus (`cases` share `json` and `slots`), drawn case by case in order and posted. */
async function drawPass(cases: readonly T2Case[]): Promise<{ drawn: number; ms: number }> {
  const first = cases[0];
  if (first === undefined) return { drawn: 0, ms: 0 };
  const started = performance.now();
  const DotLottie = await loadDotLottie();
  const json = await text(`t2/${first.json}`);
  const slots = first.slots === null ? null : await text(`t2/${first.slots}`);
  const t = new CaseTemplate(json, slots);
  const player = engineOf({ LottieTemplate: undefined as never, FetchedFonts: undefined as never, blake3Hex: undefined as never }, DotLottie).player;
  const layer = new LottieLayer(t, player);
  try {
    for (const c of cases) {
      if (c.json !== first.json || c.slots !== first.slots) throw new Error(`${c.name} is not of ${first.json}'s pass`);
      t.raster = { width: c.width, height: c.height };
      t.frameAsked = c.frame;
      const f = await layer.draw({ graphic: "{}", scale: 1, pins: "{}", fonts: undefined, images: new Map(), checked: { side: 8192 } });
      if (f.width !== c.width || f.height !== c.height || f.frame !== c.frame) throw new Error(`${c.name}: drew ${f.width} × ${f.height} frame ${f.frame}`);
      const r = await fetch(`t2-out/${c.name}.rgba`, { method: "POST", body: await gzip(f.rgba) });
      if (!r.ok) throw new Error(`posting ${c.name}: ${r.status}`);
    }
  } finally {
    layer.close();
  }
  return { drawn: cases.length, ms: performance.now() - started };
}

/** Decision 20 (2): the pinned version's raw buffer is straight RGBA — a half-opaque red fill reads `[255, 0, 0, 128]`, not premultiplied `[128, 0, 0, 128]`. */
async function bufferProbe(): Promise<number[]> {
  const DotLottie = await loadDotLottie();
  const ks = { o: { a: 0, k: 100 }, r: { a: 0, k: 0 }, p: { a: 0, k: [8, 8, 0] }, a: { a: 0, k: [0, 0, 0] }, s: { a: 0, k: [100, 100, 100] } };
  const json = JSON.stringify({
    v: "5.7.0", fr: 30, ip: 0, op: 2, w: 16, h: 16,
    layers: [{ ty: 4, ind: 1, ip: 0, op: 2, st: 0, sr: 1, ks, shapes: [{ ty: "rc", p: { a: 0, k: [0, 0] }, s: { a: 0, k: [16, 16] }, r: { a: 0, k: 0 } }, { ty: "fl", c: { a: 0, k: [1, 0, 0] }, o: { a: 0, k: 50.2 } }] }],
  });
  const t = new CaseTemplate(json, null);
  t.raster = { width: 16, height: 16 };
  const layer = new LottieLayer(t, engineOf({ LottieTemplate: undefined as never, FetchedFonts: undefined as never, blake3Hex: undefined as never }, DotLottie).player);
  try {
    const f = await layer.draw({ graphic: "{}", scale: 1, pins: "{}", fonts: undefined, images: new Map(), checked: { side: 8192 } });
    return [...f.rgba.subarray(8 * 16 * 4 + 32, 8 * 16 * 4 + 36)];
  } finally {
    layer.close();
  }
}

export const t2Rows = { drawPass, bufferProbe };
export type T2Rows = typeof t2Rows;
