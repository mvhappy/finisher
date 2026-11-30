/**
 * A project's pinned font files in the client (6F Decision 18): each fetched once through
 * `fonts.url {projectId, sha256}` and its capability URL, checked against its SHA-256, and held by
 * it. A file that cannot be had (a refused mint, a failed fetch, bytes that are not the pin's) is
 * not asked for again before [`FONT_RETRY_MS`]; nor can one that takes longer than
 * [`FONT_FETCH_MS`] (the mint and the fetch together; the fetch is aborted). Concurrent asks for one file share its fetch.
 * The compositor provider's Lottie text slots (the Lottie worker's measurer) and the page's
 * session (`session/fonts.ts`, the captions' measurer) read files through it.
 */
import { fetchBytes as fetchOrigin, hex } from "./compositor-util.ts";

/** How long a font file that could not be fetched (or was not the pin's bytes) is not asked for again. */
export const FONT_RETRY_MS = 30_000;
/** The longest a font file's mint and fetch may take together. */
export const FONT_FETCH_MS = 20_000;

export interface FontFilesOptions {
  readonly rpc: { fontsUrl?(p: { projectId: string; sha256: string; branch: string }): Promise<{ readonly url: string }> };
  readonly projectId: string;
  readonly branch: string;
  /** Reads a capability URL's bytes (default `fetch` against this realm's origin). */
  readonly fetchBytes?: (url: string, signal?: AbortSignal) => Promise<Uint8Array>;
  /** Default [`FONT_FETCH_MS`] (tests). */
  readonly fetchMs?: number;
  /** The clock the retry window is measured on (ms; default `Date.now`). */
  readonly now?: () => number;
}

/** A pin as `project.fonts.pins` holds it (the fields read here). */
export interface PinLike {
  readonly family?: string;
  readonly sha256?: string;
}

/** The pins of `fonts` (`project.fonts`, or its JSON); none for anything else. */
export function pinsOf(fonts: unknown): PinLike[] {
  let f = fonts;
  if (typeof f === "string") {
    try {
      f = JSON.parse(f) as unknown;
    } catch {
      return [];
    }
  }
  const pins = typeof f === "object" && f !== null ? (f as { pins?: unknown }).pins : undefined;
  return typeof pins === "object" && pins !== null ? (Object.values(pins) as PinLike[]).filter((p) => typeof p === "object" && p !== null) : [];
}

/** The distinct SHA-256 of every pin of `fonts` (`project.fonts`, or its JSON). */
export function pinShas(fonts: unknown): string[] {
  return [...new Set(pinsOf(fonts).flatMap((p) => (typeof p.sha256 === "string" ? [p.sha256] : [])))];
}

export class FontFiles {
  readonly #o: FontFilesOptions;
  readonly #bytes = new Map<string, Uint8Array>();
  readonly #retryAt = new Map<string, number>();
  readonly #inFlight = new Map<string, Promise<Uint8Array | undefined>>();

  constructor(o: FontFilesOptions) {
    this.#o = o;
  }

  /** The file `sha256`'s checked bytes; undefined when it cannot be had now. */
  get(sha256: string): Promise<Uint8Array | undefined> {
    const held = this.#bytes.get(sha256);
    if (held !== undefined) return Promise.resolve(held);
    const going = this.#inFlight.get(sha256);
    if (going !== undefined) return going;
    if ((this.#retryAt.get(sha256) ?? 0) > this.#now()) return Promise.resolve(undefined);
    const run = this.#fetch(sha256).finally(() => this.#inFlight.delete(sha256));
    this.#inFlight.set(sha256, run);
    return run;
  }

  async #fetch(sha256: string): Promise<Uint8Array | undefined> {
    const ac = new AbortController();
    let timer: ReturnType<typeof setTimeout> | undefined;
    const timedOut = new Promise<never>((_, reject) => {
      timer = setTimeout(() => {
        ac.abort();
        reject(new Error("the font fetch timed out"));
      }, this.#o.fetchMs ?? FONT_FETCH_MS);
    });
    timedOut.catch(() => undefined);
    try {
      const { url } = await Promise.race([this.#o.rpc.fontsUrl!({ projectId: this.#o.projectId, sha256, branch: this.#o.branch }), timedOut]);
      const bytes = await Promise.race([(this.#o.fetchBytes ?? fetchOrigin)(url, ac.signal), timedOut]);
      if (hex(await crypto.subtle.digest("SHA-256", bytes as BufferSource)) !== sha256) throw new Error("the bytes are not the pin's");
      this.#bytes.set(sha256, bytes);
      this.#retryAt.delete(sha256);
      return bytes;
    } catch {
      // Left out (the measurer's own refusal names the face), and not asked again before FONT_RETRY_MS.
      this.#retryAt.set(sha256, this.#now() + FONT_RETRY_MS);
      return undefined;
    } finally {
      clearTimeout(timer);
    }
  }

  #now(): number {
    return (this.#o.now ?? Date.now)();
  }
}
