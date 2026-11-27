/**
 * The Lottie worker (6F Decisions 6, 19; Task 17): one per player, a module worker that draws
 * Lottie layers with dotlottie-web (its software renderer, thorvg in wasm) from what `fin-wasm`
 * computes (`slots.ts`). Started only as
 * `new Worker(new URL("./lottie/worker.js", import.meta.url), {type: "module"})` and only while
 * `lottie/client.json` says `enabled` (Decision 21: on since Task 18's T2 measurement passed).
 *
 * Messages (host → worker): `{init: true, module?}` first (the main build compiled by the host,
 * as the raster worker takes it), answered `{ready: true}`; then `{id, template: {key, bytes?},
 * draw}`, answered `{id, ok: true, frame}` (the RGBA buffer transferred) or `{id, ok: false,
 * error}` for a refusal (`{code, message, details}`: `TEMPLATE_UNCHECKED` (no verdict, or bytes
 * that do not hash to the verdict's BLAKE3: the look's rule), `TEMPLATE_INVALID`, `FONT_UNPINNED`,
 * `MEDIA_LIMIT`, `UNSUPPORTED_CONTAINER`, `ORIGINALS_MISSING`); `{close: key}` frees a template.
 * A template's bytes are sent once per key (its file's BLAKE3); a draw of a key the worker does
 * not hold is `{id, ok: false, error: {code: "INTERNAL", details: {reason: "noTemplate"}}}`, so
 * the host sends them again. Anything else (a wasm trap, dotlottie-web failing to load) is thrown
 * out of the handler, so the host sees the worker's `error` and replaces it.
 *
 * At most [`TEMPLATES_KEPT`] templates are held (least recently used out first), as the look's
 * worker keeps them.
 */
import type { DotLottie } from "@lottiefiles/dotlottie-web";
import { type Checked, type LottieDraw, LottieLayer, type LottieTemplateLike, type MakePlayer, type PlayerLike } from "./slots.ts";

/** Templates held (the look's worker's `TEMPLATES_KEPT`). */
export const TEMPLATES_KEPT = 4;

/** What the worker needs of the main build (`fin-wasm` `bindings/lottie.rs`, `bindings/fonts.rs`). */
export interface LottieEngine {
  openTemplate(bytes: Uint8Array): LottieTemplateLike;
  /** BLAKE3 (hex) of `bytes`: what a template verdict names. */
  blake3(bytes: Uint8Array): string;
  /** A new `FetchedFonts`. */
  fonts(): FontsLike;
  /** A dotlottie-web player on `surface`. */
  player: MakePlayer;
}

export interface FontsLike {
  insert(sha256: string, bytes: Uint8Array): void;
  has(sha256: string): boolean;
}

/** One draw as the host sends it. */
export interface DrawMessage {
  readonly graphic: string;
  readonly scale: number;
  readonly pins: string;
  /** Pinned font files not sent before: `[sha256, bytes]`. */
  readonly fonts?: readonly (readonly [string, Uint8Array])[];
  /** Image slot assets' bytes: `[asset, bytes]`. */
  readonly images?: readonly (readonly [string, Uint8Array])[];
  /** The size classes the template's pass covers (absent: none, so no raster draws). */
  readonly checked?: Checked;
}

export interface DrawRequest {
  readonly id: number;
  /** `verdict`: the BLAKE3 a passing `media.templateVerdict` names (the bytes must hash to it). */
  readonly template: { readonly key: string; readonly verdict?: string; readonly bytes?: Uint8Array };
  readonly draw: DrawMessage;
}

export interface LayerError {
  readonly code: string;
  readonly message: string;
  readonly details: Record<string, unknown>;
  readonly fix?: string;
  /** The refusal came after the look's size gate (#238) let the raster through (`slots.ts` `LottieLayer.draw`). */
  readonly pastGate?: true;
}

export interface FrameReply {
  readonly width: number;
  readonly height: number;
  readonly display: { readonly width: number; readonly height: number };
  readonly frame: number;
  /** Straight RGBA8, uploaded as it is (`upload.ts`; the compositor's ingest premultiplies it). */
  readonly rgba: Uint8Array;
}

export type Reply = { readonly id: number; readonly ok: true; readonly frame: FrameReply } | { readonly id: number; readonly ok: false; readonly error: LayerError };

export interface LottieScopeLike {
  postMessage(message: unknown, transfer?: Transferable[]): void;
  onmessage: ((e: { readonly data: unknown }) => void) | null;
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null;

/** A refusal the engine answered (`{code, message, details}`), as opposed to a crash. */
export function asRefusal(e: unknown): LayerError | undefined {
  if (!isObj(e) || typeof e.code !== "string" || typeof e.message !== "string") return undefined;
  return { code: e.code, message: e.message, details: isObj(e.details) ? (e.details as Record<string, unknown>) : {}, ...(typeof e.fix === "string" ? { fix: e.fix } : {}), ...(e.pastGate === true ? { pastGate: true as const } : {}) };
}

/** The worker's state: templates by key (most recently used last), the fetched fonts. */
export class LottieWorker {
  readonly #engine: LottieEngine;
  readonly #layers = new Map<string, LottieLayer>();
  readonly #fonts: FontsLike;

  constructor(engine: LottieEngine) {
    this.#engine = engine;
    this.#fonts = engine.fonts();
  }

  /** Draws `r`; a refusal is the answer, anything else throws. */
  async draw(r: DrawRequest): Promise<Reply> {
    try {
      let layer = this.#layers.get(r.template.key);
      if (layer === undefined) {
        if (r.template.bytes === undefined) return { id: r.id, ok: false, error: { code: "INTERNAL", message: `the Lottie worker holds no template ${r.template.key}`, details: { reason: "noTemplate", key: r.template.key } } };
        // The look's rule: loaded only behind a passing check of these very bytes.
        const why = r.template.verdict === undefined ? "noVerdict" : this.#engine.blake3(r.template.bytes) === r.template.verdict ? undefined : "otherBytes";
        if (why !== undefined) return { id: r.id, ok: false, error: { code: "TEMPLATE_UNCHECKED", message: `the template ${r.template.key} is drawn only behind a passing check of its bytes`, details: { reason: why, retryable: why === "noVerdict" } } };
        layer = new LottieLayer(this.#engine.openTemplate(r.template.bytes), this.#engine.player);
        this.#layers.set(r.template.key, layer);
        for (const [k, old] of this.#layers) {
          if (this.#layers.size <= TEMPLATES_KEPT) break;
          old.close();
          this.#layers.delete(k);
        }
      } else {
        this.#layers.delete(r.template.key);
        this.#layers.set(r.template.key, layer);
      }
      for (const [sha, bytes] of r.draw.fonts ?? []) if (!this.#fonts.has(sha)) this.#fonts.insert(sha, bytes);
      const d: LottieDraw = { graphic: r.draw.graphic, scale: r.draw.scale, pins: r.draw.pins, fonts: this.#fonts, images: new Map(r.draw.images ?? []), checked: r.draw.checked ?? { side: 0 } };
      const f = await layer.draw(d);
      return { id: r.id, ok: true, frame: f };
    } catch (e) {
      const refusal = asRefusal(e);
      if (refusal === undefined) throw e;
      return { id: r.id, ok: false, error: refusal };
    }
  }

  close(key: string): void {
    this.#layers.get(key)?.close();
    this.#layers.delete(key);
  }
}

/** Serves draws on `scope`, one at a time, in order. */
export function serveLottie(scope: LottieScopeLike, load: (module?: WebAssembly.Module) => Promise<LottieEngine>): void {
  let worker: Promise<LottieWorker> | undefined;
  let queue: Promise<unknown> = Promise.resolve();
  const fail = (err: unknown) =>
    setTimeout(() => {
      throw err;
    });
  scope.onmessage = (e) => {
    const m = e.data as Record<string, unknown>;
    if (m.init === true) {
      worker = load(m.module as WebAssembly.Module | undefined).then((en) => new LottieWorker(en));
      worker.then(() => scope.postMessage({ ready: true }), fail);
      return;
    }
    worker ??= load().then((en) => new LottieWorker(en));
    const w = worker;
    queue = queue
      .then(async () => {
        const lw = await w;
        if (typeof m.close === "string") return lw.close(m.close);
        const reply = await lw.draw(m as unknown as DrawRequest);
        scope.postMessage(reply, reply.ok ? [reply.frame.rgba.buffer as ArrayBuffer] : []);
      })
      .catch(fail);
  };
}

interface Glue {
  default(o: { module_or_path: URL | WebAssembly.Module }): Promise<unknown>;
  blake3Hex(bytes: Uint8Array): string;
  LottieTemplate: new (bytes: Uint8Array) => LottieTemplateLike;
  FetchedFonts: new () => FontsLike;
}

type DotLottieClass = { new (config: Record<string, unknown>): DotLottie; setWasmUrl(url: string): void; preload(): Promise<unknown> };

/** The engine over loaded modules: the main build's glue and dotlottie-web's `DotLottie`. */
export function engineOf(glue: Pick<Glue, "LottieTemplate" | "FetchedFonts" | "blake3Hex">, dotLottie: DotLottieClass): LottieEngine {
  return {
    openTemplate: (bytes) => new glue.LottieTemplate(bytes),
    blake3: (bytes) => glue.blake3Hex(bytes),
    fonts: () => new glue.FetchedFonts(),
    player: (surface, config) => new dotLottie({ ...config, canvas: surface }) as unknown as PlayerLike,
  };
}

/**
 * The browser's engine: the main build beside this module's folder (`dist/wasm/`; `module`:
 * compiled by the host) and dotlottie-web vendored beside it (`dist/vendor/dotlottie-web/`, its
 * wasm URL set explicitly, so it never falls back to a CDN; Decision 30: relative URLs only).
 */
export async function loadLottieEngine(module?: WebAssembly.Module): Promise<LottieEngine> {
  const glue = (await import(new URL("../wasm/fin_wasm.js", import.meta.url).href)) as Glue;
  await glue.default({ module_or_path: module ?? new URL("../wasm/fin_wasm_bg.wasm", import.meta.url) });
  const dl = (await import(new URL("../vendor/dotlottie-web/index.js", import.meta.url).href)) as { DotLottie: DotLottieClass };
  dl.DotLottie.setWasmUrl(new URL("../vendor/dotlottie-web/dotlottie-player.wasm", import.meta.url).href);
  // Fetched and compiled before the worker answers `ready`, so no draw's deadline pays for it.
  await dl.DotLottie.preload();
  return engineOf(glue, dl.DotLottie);
}

// The entry: only inside a dedicated worker (importing this module elsewhere starts nothing).
const scope = globalThis as unknown as { WorkerGlobalScope?: unknown; importScripts?: unknown } & LottieScopeLike;
if (typeof scope.WorkerGlobalScope === "function" && typeof scope.importScripts === "function") serveLottie(scope, loadLottieEngine);
