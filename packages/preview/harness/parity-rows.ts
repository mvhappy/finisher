// The T1 and T0 parity rows' page side (6F Task 21, `specs/t1.spec.ts`; spec §13.2–13.4, Decision
// 25). Every case of the exported corpus (`corpus.ts`) is drawn twice in the page from the same
// plan and the same pictures: by `fin-wasm`'s WebGPU compositor (SwiftShader on Linux CI) and by
// its CPU reference compiled to wasm, both in the parity build (`parity-wasm/`, never in `dist/`),
// whose provider answers each layer with the picture the native provider recorded for it
// (`core::parity`: video frames as planes, so the GPU reads them through the YUV ingest, native's
// planes path). The rows hold the GPU's T1 against the in-page reference, the reference's BLAKE3
// (against the committed T0 and the native reference) and, for the transition ends, whether the
// end equals its side byte for byte on each. Test tooling, never shipped.

const CORPUS = "parity-corpus/";
/** Not a literal: the parity glue is the spec's to serve, which the type check never sees. */
const PARITY_GLUE: string = "./parity-wasm/fin_wasm_parity.js";

interface Rendered {
  readonly rgba: Uint8Array;
  readonly skipped: ReadonlyArray<readonly [string, string, string]>;
  readonly missed: readonly string[];
}
interface ParityLike {
  /** The case's recorded pictures (`corpus.json`'s `pictures`, as JSON). */
  load(picturesJson: string): void;
  reference(planJson: string, width: number, height: number, start: string): Rendered & { readonly blake3: string };
  gpu(planJson: string, width: number, height: number, start: string): Promise<Rendered>;
  adapterJson(): string;
  free(): void;
}
interface ParityGlue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  Parity: { open(blob: Uint8Array): Promise<ParityLike> };
  parityT1(a: Uint8Array, b: Uint8Array): { psnr: number; maxAbs: number; over2: number; passes: boolean };
}

interface CaseLike {
  group: string;
  name: string;
  out: [number, number];
  start: string;
  plan: unknown;
  side: unknown | null;
  pictures: unknown;
}

export interface T1Row {
  /** `null` when the two are equal (infinite PSNR). */
  readonly psnr: number | null;
  readonly maxAbs: number;
  readonly over2: number;
  readonly passes: boolean;
}

export interface ParityRow {
  readonly group: string;
  readonly name: string;
  readonly out: readonly [number, number];
  /** The in-page reference's BLAKE3. */
  readonly reference: string;
  readonly referenceSkipped: ReadonlyArray<readonly [string, string, string]>;
  /** Keys a renderer asked for that the recording does not hold (each is a parity bug). */
  readonly missed: readonly string[];
  /** The GPU against the in-page reference; absent when the GPU failed (`gpuError`). */
  readonly t1?: T1Row;
  readonly gpuSkipped?: ReadonlyArray<readonly [string, string, string]>;
  readonly gpuError?: string;
  /** `ends`: the end equals its side byte for byte, on the GPU and in the reference. */
  readonly ends?: { readonly gpu: boolean; readonly reference: boolean };
}

export interface ParityReport {
  readonly adapter: string;
  readonly rows: readonly ParityRow[];
}

let glue: Promise<ParityGlue> | undefined;
function wasm(): Promise<ParityGlue> {
  return (glue ??= (async () => {
    const g = (await import(new URL(PARITY_GLUE, import.meta.url).href)) as ParityGlue;
    await g.default({ module_or_path: new URL("parity-wasm/fin_wasm_parity_bg.wasm", import.meta.url) });
    return g;
  })());
}

async function fetched(file: string): Promise<Response> {
  const res = await fetch(CORPUS + file);
  if (!res.ok) throw new Error(`${file}: HTTP ${res.status}`);
  return res;
}

const message = (e: unknown): string => (typeof e === "object" && e !== null && "code" in e ? `${String((e as { code: unknown }).code)}: ${String((e as { message?: unknown }).message)}` : String((e as Error)?.message ?? e));

const t1Of = (g: ParityGlue, a: Uint8Array, b: Uint8Array): T1Row => {
  const m = g.parityT1(a, b);
  return { psnr: Number.isFinite(m.psnr) ? m.psnr : null, maxAbs: m.maxAbs, over2: m.over2, passes: m.passes };
};

const equal = (a: Uint8Array, b: Uint8Array): boolean => a.length === b.length && a.every((x, i) => x === b[i]);

/** Every case of `groups` (default all), drawn both ways. */
async function rows(o: { groups?: string[] } = {}): Promise<ParityReport> {
  const g = await wasm();
  const doc = (await (await fetched("corpus.json")).json()) as { cases: CaseLike[] };
  const blob = new Uint8Array(await (await fetched("corpus.bin")).arrayBuffer());
  const p = await g.Parity.open(blob);
  const out: ParityRow[] = [];
  try {
    for (const c of doc.cases) {
      if (o.groups !== undefined && !o.groups.includes(c.group)) continue;
      const [w, h] = c.out;
      const plan = JSON.stringify(c.plan);
      p.load(JSON.stringify(c.pictures));
      const ref = p.reference(plan, w, h, c.start);
      const missed = [...ref.missed];
      const row: { -readonly [K in keyof ParityRow]: ParityRow[K] } = { group: c.group, name: c.name, out: c.out, reference: ref.blake3, referenceSkipped: ref.skipped, missed };
      try {
        const gpu = await p.gpu(plan, w, h, c.start);
        missed.push(...gpu.missed);
        row.t1 = t1Of(g, gpu.rgba, ref.rgba);
        row.gpuSkipped = gpu.skipped;
        if (c.side !== null) {
          const side = JSON.stringify(c.side);
          const sideRef = p.reference(side, w, h, c.start);
          const sideGpu = await p.gpu(side, w, h, c.start);
          missed.push(...sideRef.missed, ...sideGpu.missed);
          row.ends = { gpu: equal(gpu.rgba, sideGpu.rgba), reference: equal(ref.rgba, sideRef.rgba) };
        }
      } catch (e) {
        row.gpuError = message(e);
      }
      out.push(row);
    }
    return { adapter: p.adapterJson(), rows: out };
  } finally {
    p.free();
  }
}

export const parityRows = { rows };
export type ParityRows = typeof parityRows;
