// The sampling-rule rows' page side (6F Task 21, `specs/sampling.spec.ts`; Decision 11, spec
// §10.2): a project on the run's server is evaluated by `fin-wasm`'s `Session` (the snapshot over
// the wire client) and each probe time drawn by the shipped compositor provider (the decoder pool
// over the server's proxies through `CapUrls`, `frame_at` on the proxy's `table.bin` in `fin-wasm`,
// the WebGPU compositor) with the planes ingest. Every frame the provider hands the compositor is
// read back at the ingest: the frame id in its Y plane (`fin_media::frame_id`, from the parity
// build), under the layer's picture key. So a row says which source frame the preview drew each
// clip layer with, at that time. Test tooling, never shipped.
import { CompositorProvider, type CompositorGlue, pictureKey, resetMeasuredIngest, type WasmCompositor } from "./compositor-provider.ts";
import { pictureContext } from "./mount.ts";
import { proxyCodecHere } from "./probe.ts";
import type { Surface } from "./provider.ts";
import { connect } from "./rpc/ws-client.ts";
import { CapUrls } from "./session/cap-urls.ts";

/** Not literals: `dist/wasm/`'s glue and the parity build's, which the type check never sees. */
const MAIN_GLUE: string = "./wasm/fin_wasm.js";
const PARITY_GLUE: string = "./parity-wasm/fin_wasm_parity.js";

interface SessionHandle {
  frameJson(timeline: string, t: string): string;
  free(): void;
}
interface MainGlue extends CompositorGlue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  Session: { fromSnapshot(projectJson: string, rev: number, generationJson: string | undefined): SessionHandle };
}
interface ParityGlue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  /** The frame id in a tight Y plane, or `undefined` (`fin_media::frame_id::read_id_y`). */
  readIdY(y: Uint8Array, width: number, height: number): number | undefined;
}

export interface SamplingOptions {
  readonly ws: string;
  readonly projectId: string;
  readonly timeline: string;
  /** The probe times, exact rationals. */
  readonly times: readonly string[];
  /** The output size of each draw. */
  readonly width: number;
  readonly height: number;
}

export interface LayerSeen {
  readonly item: string;
  /** The layer's source time in the preview's plan (`fin-wasm`'s evaluation). */
  readonly sourceTime: string | null;
  /** The frame id read from the frame the provider set for the layer; `null` when none was set or none reads. */
  readonly id: number | null;
}

export interface ProbeSeen {
  readonly time: string;
  readonly stale: boolean;
  readonly tries: number;
  readonly layers: readonly LayerSeen[];
  readonly skipped: ReadonlyArray<{ item: string; code: string; reason?: unknown }>;
}

async function glue<T>(path: string, wasm: string): Promise<T> {
  const g = (await import(new URL(path, import.meta.url).href)) as T & { default(o: { module_or_path: URL }): Promise<unknown> };
  await g.default({ module_or_path: new URL(wasm, import.meta.url) });
  return g;
}

interface PlanLayer {
  item: string;
  kind: string;
  local?: string;
  source?: { asset: string; time: string };
  children?: PlanLayer[];
}

function clips(layers: readonly PlanLayer[], out: PlanLayer[] = []): PlanLayer[] {
  for (const l of layers) {
    if (l.kind === "clip") out.push(l);
    if (l.children !== undefined) clips(l.children, out);
  }
  return out;
}

/** The longest one draw may take (a decode of the probe's GOP included). */
const DRAW_MS = 30_000;

const noSurface: Surface = { width: 0, height: 0, show: () => undefined };

/** Each probe drawn by the compositor provider, and the frame ids it drew each clip with. */
async function frameIds(o: SamplingOptions): Promise<ProbeSeen[]> {
  const ticket = window.__finTicket;
  if (ticket === undefined) throw new Error("the spec exposes __finTicket");
  const [main, parity] = await Promise.all([glue<MainGlue>(MAIN_GLUE, "wasm/fin_wasm_bg.wasm"), glue<ParityGlue>(PARITY_GLUE, "parity-wasm/fin_wasm_parity_bg.wasm")]);
  const client = connect({ url: o.ws, ticket: () => ticket() });
  const snap = (await client.snapshotGet({ projectId: o.projectId, branch: "main" })) as { rev: number; project: unknown; generation?: unknown };
  const session = main.Session.fromSnapshot(JSON.stringify(snap.project), snap.rev, snap.generation === undefined ? undefined : JSON.stringify(snap.generation));
  // The frame id of every picture the provider sets, by key: read at the planes ingest.
  const ids = new Map<string, number | null>();
  const watched: CompositorGlue = {
    ...main,
    Compositor: {
      open: async (format: string) => {
        const c = await main.Compositor.open(format);
        const setFrame = c.setFrame.bind(c);
        c.setFrame = (key: string, fmt: string, w: number, h: number, data: Uint8Array, ...rest: unknown[]) => {
          ids.set(key, parity.readIdY(data.subarray(0, w * h), w, h) ?? null);
          return (setFrame as (...a: unknown[]) => void)(key, fmt, w, h, data, ...rest);
        };
        return c as WasmCompositor;
      },
    },
  };
  // The planes ingest: what native draws from, and what every T1 golden uses (Decision 4).
  resetMeasuredIngest("planes");
  const caps = new CapUrls({ rpc: client, baseUrl: location.origin });
  const canvas = new OffscreenCanvas(o.width, o.height);
  const gpu = (navigator as { gpu?: { getPreferredCanvasFormat(): string } }).gpu;
  if (gpu === undefined) throw new Error("no WebGPU in this shell");
  const rate = (snap.project as { timelines?: Array<{ id: string; rate?: unknown }> }).timelines?.find((t) => t.id === o.timeline)?.rate;
  const fps = typeof rate === "string" ? rate : typeof rate === "number" ? String(rate) : "30";
  const ctx = { rpc: client, bytes: caps, projectId: o.projectId, branch: "main", timeline: o.timeline, fps, surface: noSurface, onNotice: () => undefined, ...pictureContext(snap.project as never) };
  // Whether the shipped render worker accepts the server's H.264 here (Decision 8: where it decodes
  // H.264 in hardware); the codec the proxies came in is logged after the probes.
  const codec = await proxyCodecHere();
  console.log(`sampling: accepts ${codec === "h264" ? "the server's H.264" : "AV1 only"}`);
  const provider = await CompositorProvider.open(ctx as never, { glue: watched, canvas, canvasFormat: gpu.getPreferredCanvasFormat(), assets: ctx.assets, fontPins: ctx.fontPins, lottie: false, codec });
  const out: ProbeSeen[] = [];
  try {
    let seq = 0;
    for (const time of o.times) {
      const planJson = session.frameJson(o.timeline, time);
      const plan = JSON.parse(planJson) as { layers: PlanLayer[] };
      ids.clear();
      // A seek draws once its frames are decoded; a stale answer (the last good frame) is asked again.
      let drawn;
      let tries = 0;
      do {
        tries++;
        const n = ++seq;
        drawn = await Promise.race([provider.draw({ seq: n, tick: n, time, frame: 0, planJson, dragging: false, playing: false }), new Promise<never>((_, no) => setTimeout(() => no(new Error(`the draw at ${time} took over ${DRAW_MS} ms`)), DRAW_MS))]);
      } while (drawn.stale && tries < 20);
      console.log(`sampling: ${time} tries ${tries} stale ${drawn.stale} ids ${JSON.stringify([...ids])}`);
      const layers = clips(plan.layers).map((l) => ({ item: l.item, sourceTime: l.source?.time ?? null, id: ids.get(pictureKey({ item: l.item, kind: l.kind, ...(l.local === undefined ? {} : { local: l.local }) })) ?? null }));
      out.push({ time, stale: drawn.stale, tries, layers, skipped: drawn.skipped.map((s) => ({ item: s.item, code: s.code, reason: s.details["reason"] })) });
    }
    console.log(`sampling: proxy codec ${provider.report().codec ?? "none"}`);
    return out;
  } finally {
    provider.close();
    session.free();
    client.close();
    resetMeasuredIngest();
  }
}

export const samplingRows = { frameIds };
export type SamplingRows = typeof samplingRows;
