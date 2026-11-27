/**
 * The Lottie worker's host (6F Decisions 6, 19; Task 17): one Lottie worker per player, used by
 * the compositor provider (6F Task 9) for each graphic layer **only while `lottie/client.json`
 * says `enabled`** (`provider.ts` `LOTTIE_CLIENT`; Decision 21, on since Task 18's T2 pass).
 * Off, the player's Lottie layers are the server's rasters (`media.previewFrames {layers}`,
 * Decision 20 (4)).
 *
 * - **Checked bytes only.** A template is handed to the worker only with a passing
 *   `media.templateVerdict` of its current bytes (the look's rule: a template loads only behind a
 *   passing `media.templateCheck` of the same bytes); the worker refuses bytes whose BLAKE3 is not
 *   the pass's. Without a pass the layer is the look's skip, `TEMPLATE_UNCHECKED {reason:
 *   noVerdict, asset, retryable: true}` (the server's verdict request starts the check).
 * - **Size classes.** Only rasters of a class the pass covers are drawn (the look's #238 gate, in
 *   `fin-wasm`): else `TEMPLATE_INVALID {reason, side}` or `TEMPLATE_UNCHECKED {reason:
 *   sizeUnchecked, side}`, and the caller asks `media.templateVerdict {side}`, which starts that
 *   class's check.
 * - **Containment.** A wasm trap or a draw past its deadline ([`LOTTIE_DEADLINE_MS`], from the
 *   worker's `ready`) ends the worker: that layer is `LAYER_UNAVAILABLE {reason:
 *   rasterWorkerCrashed, layer, cause}` (as the raster worker's) and the next draw starts a fresh
 *   one. The throwaway worker is a second line behind the verdict, never instead of it.
 */
import { LOTTIE_CLIENT } from "../provider.ts";
import { RASTER_DEADLINE_MS, RASTER_LOAD_DEADLINE_MS, type RasterWorkerLike } from "../raster-host.ts";
import type { MediaTemplateVerdictResult } from "../session/rpc.ts";
import type { DrawMessage, FrameReply, LayerError, Reply } from "./worker.ts";

/** Each draw's deadline in the Lottie worker (the raster worker's), from the worker's `ready`. */
export const LOTTIE_DEADLINE_MS = RASTER_DEADLINE_MS;

/** A `media.templateVerdict` answer (`PreviewRpc.mediaTemplateVerdict`). */
export type TemplateVerdict = MediaTemplateVerdictResult;

export interface LottieJob {
  /** The layer's item id. */
  readonly layer: string;
  /** The template's asset id. */
  readonly asset: string;
  /** The template's verdict (absent: none known). */
  readonly verdict?: TemplateVerdict;
  /** The template file's bytes (`media.url`'s asset form); sent once per BLAKE3. */
  readonly bytes: () => Promise<Uint8Array>;
  readonly draw: DrawMessage;
}

export type LottieResult = { readonly layer: string; readonly ok: true; readonly frame: FrameReply } | { readonly layer: string; readonly ok: false; readonly error: LayerError };

export interface LottieHostOptions {
  readonly spawn: () => RasterWorkerLike;
  /** The switch (default `provider.ts` `LOTTIE_CLIENT`, `lottie/client.json`): off, no worker starts. */
  readonly enabled?: boolean;
  /** The main build, compiled once by the host (`raster-host.ts` `compileMain`) and posted to every worker it starts: a Lottie worker never fetches or compiles its own (the wasm budget's plan note). */
  readonly module: WebAssembly.Module;
  readonly deadlineMs?: number;
  readonly loadDeadlineMs?: number;
}

const isObj = (v: unknown): v is Record<string, unknown> => typeof v === "object" && v !== null;

/** `TEMPLATE_UNCHECKED {reason, asset, retryable}`: the look's skip of a template without a pass of its bytes. */
export function templateUnchecked(asset: string, v: TemplateVerdict | undefined): LayerError {
  const failed = v?.state === "fail";
  return {
    code: "TEMPLATE_UNCHECKED",
    message: failed ? `the template ${asset} failed its check (${v.code ?? "TEMPLATE_INVALID"})` : `the template ${asset} is drawn only behind a passing check of its bytes`,
    details: { reason: "noVerdict", asset, retryable: !failed, ...(failed && v.code !== undefined ? { cause: v.code } : {}) },
  };
}

/** The host was closed by its owner (`INTERNAL {where: lottieHost, reason: closed}`, as the render worker's draw on a closed provider). */
function closedError(layer: string): LayerError {
  return { code: "INTERNAL", message: `the Lottie host was closed before layer ${layer} was drawn`, details: { where: "lottieHost", reason: "closed", layer } };
}

/** A template file that could not be fetched: the fetch's own refusal, else the look's unreadable original. */
function unreadable(asset: string, e: unknown): LayerError {
  if (isObj(e) && typeof e.code === "string" && typeof e.message === "string") return { code: e.code, message: e.message, details: isObj(e.details) ? (e.details as Record<string, unknown>) : {}, ...(typeof e.fix === "string" ? { fix: e.fix } : {}) };
  return { code: "ORIGINALS_MISSING", message: `the template ${asset}'s file could not be fetched`, details: { asset, reason: "io", message: String((e as Error | undefined)?.message ?? e) } };
}

function crashed(layer: string, cause: "trap" | "timeout" | "load", detail?: string): LayerError {
  return {
    code: "LAYER_UNAVAILABLE",
    message: cause === "timeout" ? `the Lottie layer ${layer} took longer than its deadline` : `the Lottie worker of layer ${layer} ${cause === "load" ? "did not load" : "crashed"}`,
    details: { reason: "rasterWorkerCrashed", layer, cause, ...(detail === undefined ? {} : { detail }) },
  };
}

/** One player's Lottie worker: draws in order, one at a time; replaced after a crash. */
export class LottieHost {
  readonly #o: LottieHostOptions;
  #worker: RasterWorkerLike | undefined;
  #ready: Promise<boolean> | undefined;
  /** The template BLAKE3s the current worker holds. */
  #held = new Set<string>();
  #ids = 0;
  #queue: Promise<unknown> = Promise.resolve();
  #closed = false;
  /** Settles the exchange in flight, if any, as closed. */
  #cancel: (() => void) | undefined;

  constructor(o: LottieHostOptions) {
    this.#o = o;
  }

  /** Draws `job` (after every draw asked before it); never rejects for the layer's sake. */
  draw(job: LottieJob): Promise<LottieResult> {
    const run = this.#queue.then(() => this.#draw(job));
    this.#queue = run.catch(() => undefined);
    return run;
  }

  async #draw(job: LottieJob): Promise<LottieResult> {
    if (this.#closed) return { layer: job.layer, ok: false, error: closedError(job.layer) };
    // Off (T2 not yet passed): the layer is the server's raster's; nothing starts here.
    if (!(this.#o.enabled ?? LOTTIE_CLIENT)) return { layer: job.layer, ok: false, error: { code: "LAYER_UNAVAILABLE", message: "client Lottie is off (lottie/client.json)", details: { reason: "lottieUnmeasured", asset: job.asset } } };
    const v = job.verdict;
    if (v?.state !== "pass" || v.blake3 === undefined) return { layer: job.layer, ok: false, error: templateUnchecked(job.asset, v) };
    if (!(await this.#start())) return { layer: job.layer, ok: false, error: this.#closed ? closedError(job.layer) : crashed(job.layer, "load") };
    const w = this.#worker as RasterWorkerLike;
    const key = v.blake3;
    let bytes: Uint8Array | undefined;
    try {
      bytes = this.#held.has(key) ? undefined : await job.bytes();
    } catch (e) {
      return { layer: job.layer, ok: false, error: unreadable(job.asset, e) };
    }
    if (this.#closed) return { layer: job.layer, ok: false, error: closedError(job.layer) };
    const id = ++this.#ids;
    const checked = { side: v.side ?? 0, ...(v.sizeRefusal === undefined ? {} : { sizeRefusal: v.sizeRefusal }) };
    const msg = { id, template: { key, verdict: key, ...(bytes === undefined ? {} : { bytes }) }, draw: { ...job.draw, checked } };
    const answer = await this.#exchange(w, msg, this.#o.deadlineMs ?? LOTTIE_DEADLINE_MS, (d) => (isObj(d) && d.id === id ? (d as Reply) : undefined));
    if ("closed" in answer) return { layer: job.layer, ok: false, error: closedError(job.layer) };
    if ("crash" in answer) {
      this.#drop();
      return { layer: job.layer, ok: false, error: crashed(job.layer, answer.crash, answer.detail) };
    }
    if (answer.ok) {
      this.#held.add(key);
      return { layer: job.layer, ok: true, frame: answer.frame };
    }
    // The worker lost it (a template pushed out): send the bytes again once.
    if (answer.error.details.reason === "noTemplate" && bytes === undefined) {
      this.#held.delete(key);
      return this.#draw(job);
    }
    return { layer: job.layer, ok: false, error: answer.error };
  }

  #start(): Promise<boolean> {
    if (this.#ready !== undefined) return this.#ready;
    const w = this.#o.spawn();
    this.#worker = w;
    this.#held = new Set();
    const init = { init: true, module: this.#o.module };
    this.#ready = this.#exchange(w, init, this.#o.loadDeadlineMs ?? RASTER_LOAD_DEADLINE_MS, (d) => (isObj(d) && d.ready === true ? true : undefined)).then((r) => {
      if (r === true) return true;
      this.#drop();
      return false;
    });
    return this.#ready;
  }

  #exchange<T>(w: RasterWorkerLike, message: unknown, ms: number, pick: (d: unknown) => T | undefined): Promise<T | { crash: "trap" | "timeout"; detail?: string } | { closed: true }> {
    return new Promise((resolve) => {
      const timer = setTimeout(() => done({ crash: "timeout" }), ms);
      const done = (r: T | { crash: "trap" | "timeout"; detail?: string } | { closed: true }) => {
        clearTimeout(timer);
        this.#cancel = undefined;
        resolve(r);
      };
      this.#cancel = () => done({ closed: true });
      w.onmessage = (e) => {
        const got = pick(e.data);
        if (got !== undefined) done(got);
      };
      w.onerror = (e) => done({ crash: "trap", detail: String(isObj(e) && "message" in e ? e.message : e) });
      w.postMessage(message);
    });
  }

  /**
   * The owner's end (the compositor provider's unmount): the worker is ended, a draw in flight
   * settles as closed, and every later draw is refused (`INTERNAL {reason: closed}`) without
   * starting one. Idempotent.
   */
  close(): void {
    this.#closed = true;
    this.#cancel?.();
    this.#drop();
  }

  /** Ends the worker after a crash or a deadline (the next draw starts a fresh one). */
  #drop(): void {
    const w = this.#worker;
    this.#worker = undefined;
    this.#ready = undefined;
    this.#held = new Set();
    if (w === undefined) return;
    w.onmessage = null;
    w.onerror = null;
    w.terminate();
  }
}
