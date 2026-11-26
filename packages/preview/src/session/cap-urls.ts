/**
 * Capability URLs on the client (6F Decision 7). `media.url` mints an origin-relative
 * `/media/cap/<token>/<file>` that lives at most 10 minutes; the server keeps 64 tokens per
 * principal (the oldest dropped) and serves 8 concurrent range streams per principal. `CapUrls`
 * is the one place the engine gets URLs and bytes through, so those limits hold for all of it:
 *
 * - at most **48** live URLs, least recently used out first (the server's 64 leaves room for
 *   thumbnails and the harness; a forgotten URL is simply minted again);
 * - a URL is **re-minted once less than 60 s of its life is left**, checked when it is asked for
 *   (a stream that already started keeps its token for as long as the server lets it);
 * - a 404 (an expired, dropped or revoked token; the server answers every failure alike) mints a
 *   fresh URL **once** and retries; a second 404 is `NOT_FOUND`;
 * - at most **6** `readRange`/`readAll` streams at once (of 8), the rest waiting in order. The
 *   cap is per `CapUrls` instance while the server's 8 are per principal, so the engine keeps one
 *   instance per connection. A read whose `signal` aborts leaves the queue at once, never
 *   takes a slot and mints no URL.
 *
 * Seam for 6F Task 5 (fonts): a font file is one more [`CapTarget`] (`{projectId, fontSha256}`)
 * minted by `fonts.url`; pass `mint` to route it there. Everything else (cache, renewal, 404
 * reissue, stream cap) applies to it unchanged.
 */
import { finError, type MediaUrlResult, type PreviewRpc } from "./rpc.ts";

/** A file of a media cache entry, or the bytes of a graphic asset (`media.url`'s two forms). */
export type CapTarget = { readonly key: string; readonly file: string } | { readonly projectId: string; readonly asset: string; readonly branch?: string };

export const MAX_LIVE_URLS = 48;
export const MAX_RANGE_STREAMS = 6;
export const RENEW_BEFORE_MS = 60_000;

export interface CapUrlsOptions {
  readonly rpc: Pick<PreviewRpc, "mediaUrl">;
  /** The HTTP origin the connection reached the server on (URLs are origin-relative). */
  readonly baseUrl: string;
  /** Mints one URL; default `rpc.mediaUrl` (Task 5 adds the font form here). */
  readonly mint?: (target: CapTarget) => Promise<MediaUrlResult>;
  readonly now?: () => number;
  readonly fetch?: typeof fetch;
  readonly max?: number;
  readonly maxStreams?: number;
  readonly renewBeforeMs?: number;
}

interface Held {
  readonly url: string;
  readonly expiresAt: number;
}

export function targetId(t: CapTarget): string {
  return "key" in t ? JSON.stringify(["e", t.key, t.file]) : JSON.stringify(["a", t.projectId, t.asset, t.branch ?? null]);
}

export class CapUrls {
  readonly maxStreams: number;
  readonly #rpc: Pick<PreviewRpc, "mediaUrl">;
  readonly #base: string;
  readonly #mint: (t: CapTarget) => Promise<MediaUrlResult>;
  readonly #now: () => number;
  readonly #fetch: typeof fetch;
  readonly #max: number;
  readonly #renew: number;
  /** Insertion order is recency: the first key is the least recently used. */
  readonly #live = new Map<string, Held>();
  readonly #minting = new Map<string, Promise<Held>>();
  #active = 0;
  readonly #waiting: Array<() => void> = [];

  constructor(o: CapUrlsOptions) {
    this.#rpc = o.rpc;
    this.#base = o.baseUrl;
    this.#mint = o.mint ?? ((t) => this.#rpc.mediaUrl(t));
    this.#now = o.now ?? Date.now;
    this.#fetch = o.fetch ?? globalThis.fetch.bind(globalThis);
    this.#max = o.max ?? MAX_LIVE_URLS;
    this.maxStreams = o.maxStreams ?? MAX_RANGE_STREAMS;
    this.#renew = o.renewBeforeMs ?? RENEW_BEFORE_MS;
  }

  /** URLs held now. */
  get size(): number {
    return this.#live.size;
  }

  /** `readRange`/`readAll` streams running now. */
  get activeStreams(): number {
    return this.#active;
  }

  /** The absolute URL of `target`, minted or renewed when needed. */
  async url(target: CapTarget): Promise<string> {
    return (await this.#held(target, false)).url;
  }

  /** Bytes `[from, to)` of `target` (one `Range` request), counted as one of the capped streams. */
  async readRange(target: CapTarget, from: number, to: number, signal?: AbortSignal): Promise<Uint8Array> {
    return (await this.#read(target, { from, to }, signal)).bytes;
  }

  /**
   * `readRange` and the file's whole length, from the answer's `Content-Range` (6F Task 13: a
   * proxy's head read tells the demux how long the file is). `to` may pass the end: the server
   * answers what there is.
   */
  async readRangeSized(target: CapTarget, from: number, to: number, signal?: AbortSignal): Promise<{ bytes: Uint8Array; total: number }> {
    const { bytes, total } = await this.#read(target, { from, to }, signal);
    if (total === undefined) throw finError("MEDIA_FETCH_FAILED", "the media server's range answer has no length", { target: describe(target) });
    return { bytes, total };
  }

  /** The whole file of `target` (graphic assets, `pcm48` chunks). */
  async readAll(target: CapTarget, signal?: AbortSignal): Promise<Uint8Array> {
    return (await this.#read(target, null, signal)).bytes;
  }

  async #held(target: CapTarget, force: boolean): Promise<Held> {
    const id = targetId(target);
    const hit = this.#live.get(id);
    if (!force && hit !== undefined && hit.expiresAt - this.#now() > this.#renew) {
      this.#live.delete(id);
      this.#live.set(id, hit);
      return hit;
    }
    const pending = this.#minting.get(id);
    if (pending !== undefined) return pending;
    const p = this.#mint(target).then(
      (r) => {
        this.#minting.delete(id);
        const held = { url: new URL(r.url, this.#base).href, expiresAt: r.expiresAt };
        this.#live.delete(id);
        this.#live.set(id, held);
        while (this.#live.size > this.#max) {
          const oldest = this.#live.keys().next();
          if (oldest.done === true) break;
          this.#live.delete(oldest.value);
        }
        return held;
      },
      (e: unknown) => {
        this.#minting.delete(id);
        throw e;
      },
    );
    this.#minting.set(id, p);
    return p;
  }

  async #slot(signal?: AbortSignal): Promise<void> {
    signal?.throwIfAborted();
    if (this.#active < this.maxStreams) {
      this.#active++;
      return;
    }
    // The slot is handed over by `#release` without being freed, so it cannot be stolen.
    await new Promise<void>((resolve, reject) => {
      const onAbort = (): void => {
        const i = this.#waiting.indexOf(take);
        if (i >= 0) this.#waiting.splice(i, 1);
        reject(signal?.reason);
      };
      const take = (): void => {
        signal?.removeEventListener("abort", onAbort);
        resolve();
      };
      this.#waiting.push(take);
      signal?.addEventListener("abort", onAbort, { once: true });
    });
  }

  #release(): void {
    const next = this.#waiting.shift();
    if (next === undefined) this.#active--;
    else next();
  }

  async #read(target: CapTarget, range: { from: number; to: number } | null, signal?: AbortSignal): Promise<{ bytes: Uint8Array; total: number | undefined }> {
    if (range !== null && !(Number.isInteger(range.from) && Number.isInteger(range.to) && range.from >= 0 && range.to > range.from)) {
      throw finError("INVALID_ARGUMENT", "a byte range needs 0 <= from < to", { from: range.from, to: range.to });
    }
    await this.#slot(signal);
    try {
      // An abort that came as the slot was handed over: give it back before minting anything.
      signal?.throwIfAborted();
      let held = await this.#held(target, false);
      let res = await this.#get(held.url, range, signal);
      if (res.status === 404) {
        await res.body?.cancel();
        signal?.throwIfAborted();
        // The token is gone (expired, dropped, revoked): one fresh URL, once.
        const id = targetId(target);
        if (this.#live.get(id)?.url === held.url) this.#live.delete(id);
        held = await this.#held(target, true);
        res = await this.#get(held.url, range, signal);
        if (res.status === 404) {
          await res.body?.cancel();
          this.#live.delete(targetId(target));
          throw finError("NOT_FOUND", "no such media file", { target: describe(target) }, "the file is out of reach or gone; ask for it again by its media job's key");
        }
      }
      if (res.status !== 200 && res.status !== 206) {
        await res.body?.cancel();
        throw finError("MEDIA_FETCH_FAILED", `the media server answered ${res.status}`, { status: res.status, target: describe(target) }, res.status === 503 ? "too many streams; try again in a moment" : undefined);
      }
      const bytes = new Uint8Array(await res.arrayBuffer());
      // A server that ignored the Range header sent the whole file: cut the part asked for.
      if (res.status === 200) return { bytes: range === null ? bytes : bytes.slice(range.from, range.to), total: bytes.length };
      const total = /^bytes \d+-\d+\/(\d+)$/.exec(res.headers?.get("content-range") ?? "")?.[1];
      return { bytes, total: total === undefined ? undefined : Number(total) };
    } finally {
      this.#release();
    }
  }

  #get(url: string, range: { from: number; to: number } | null, signal?: AbortSignal): Promise<Response> {
    const init: RequestInit = { headers: range === null ? {} : { Range: `bytes=${range.from}-${range.to - 1}` } };
    if (signal !== undefined) init.signal = signal;
    return this.#fetch(url, init);
  }
}

function describe(t: CapTarget): Record<string, unknown> {
  return "key" in t ? { key: t.key, file: t.file } : { projectId: t.projectId, asset: t.asset, ...(t.branch === undefined ? {} : { branch: t.branch }) };
}
