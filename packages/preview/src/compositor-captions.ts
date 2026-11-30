/**
 * The compositor provider's captions (#860; `captions.ts` is the API): before each draw the
 * compositor is given that plan's caption requests (`DrawRequest.captionsJson`, the session's
 * `captionRequestsJson(planJson)`; `{}` when the draw has none, so no request of an earlier plan
 * is drawn with this one) and the pinned files of their faces.
 *
 * - **Fonts:** the requests name each face by its file's SHA-256 (`TextRequest.faces`). A file
 *   not held yet is fetched through `fonts.url` (`font-files.ts`: checked against its SHA-256,
 *   one fetch per file, a miss not asked again before `FONT_RETRY_MS`) into one `FetchedFonts`
 *   of the main build, which is set on the compositor (`setCaptionFonts`, a copy) whenever a
 *   file went in, and on a compositor opened again after a lost device. A file that cannot be
 *   had is left out: the compositor's own `CAPTIONS_UNMEASURED {reason: fontMissing, keys}`
 *   (SHA-256s) is the layer's one skip.
 * - **Waiting on a fetch:** a draw that is not playing (a paused picture, a seek, a drag) waits
 *   for its faces' fetches at most [`FONT_PAUSED_WAIT_MS`], so the picture it leaves up has its
 *   captions; a playing draw waits at most [`FONT_WAIT_MS`] for a file's first fetch and not at
 *   all on later frames, so a hanging fetch never stalls playback. Either wait ends early when
 *   the draw's `signal` aborts (the provider's: a newer draw, or its close), and `before` says
 *   so (`cut`): only such a draw is dropped, never one that waited on nothing. A draw that stopped
 *   waiting draws without the face (its `fontMissing` skip); when that fetch lands, `onLanded` is
 *   told (the provider's `ProviderContext.onChanged`: the player draws a paused picture again),
 *   and the next draw sets the file. The fetch itself is bounded (`font-files.ts`).
 * - **Requests** are set only when they differ from the last set on that compositor (most
 *   frames of a caption carry the same).
 * - **Refused requests** (`setCaptions` throws `INVALID_FORMAT` or `MEDIA_LIMIT`, the requests'
 *   own fault): one notice, and the frame is drawn with none; `before` answers true, and the
 *   provider drops its measured captions' `LAYER_UNAVAILABLE {reason: notYet}` skips, so the
 *   problem is reported once. The same requests are not offered again. Any other throw is a
 *   notice for that frame only: the requests are offered again on the next.
 */
import type { CaptionCompositorLike, CaptionFontsLike } from "./captions.ts";
import type { FontFiles } from "./font-files.ts";
import type { FinErrorLike } from "./session/rpc.ts";

/** The longest a playing draw waits on a font file's first fetch. */
export const FONT_WAIT_MS = 250;
/** The longest a draw that is not playing waits on a font file's fetch. */
export const FONT_PAUSED_WAIT_MS = 5_000;

export interface CaptionFeedOptions {
  readonly files: Pick<FontFiles, "get">;
  /** A new `FetchedFonts` of the main build (made on the first face). */
  readonly fonts: () => CaptionFontsLike;
  readonly onNotice: (n: FinErrorLike) => void;
  /** Default [`FONT_WAIT_MS`] (tests). */
  readonly waitMs?: number;
  /** Default [`FONT_PAUSED_WAIT_MS`] (tests). */
  readonly pausedWaitMs?: number;
  /** A fetch a playing draw stopped waiting for has put its file in: the next draw sets it. */
  readonly onLanded?: () => void;
}

/** The codes that are the requests' own fault: kept as refused. */
const REFUSALS = new Set(["INVALID_FORMAT", "MEDIA_LIMIT"]);

/** The SHA-256 of every face the requests (`captionRequestsJson`'s answer) name; none for anything else. */
export function faceShas(requestsJson: string): string[] {
  let r: unknown;
  try {
    r = JSON.parse(requestsJson);
  } catch {
    return [];
  }
  if (typeof r !== "object" || r === null) return [];
  const out = new Set<string>();
  for (const q of Object.values(r)) {
    const faces = (q as { faces?: unknown } | null)?.faces;
    if (!Array.isArray(faces)) continue;
    for (const f of faces) if (typeof (f as { sha256?: unknown })?.sha256 === "string") out.add((f as { sha256: string }).sha256);
  }
  return [...out];
}

const errorOf = (e: unknown): FinErrorLike =>
  typeof e === "object" && e !== null && typeof (e as FinErrorLike).code === "string" ? (e as FinErrorLike) : { code: "INTERNAL", message: String((e as Error)?.message ?? e), details: { where: "setCaptions" } };

export class CaptionFeed {
  readonly #o: CaptionFeedOptions;
  #fonts: CaptionFontsLike | undefined;
  /** The compositor the fonts were last set on, and whether a file went in since. */
  #on: object | undefined;
  #added = false;
  /** The last requests' faces (most frames carry the same requests). */
  #last: { json: string; shas: string[] } = { json: "{}", shas: [] };
  /** The requests last offered to a compositor, and whether it refused them. */
  #offered: { c: object | undefined; json: string; refused: boolean } = { c: undefined, json: "", refused: false };
  #closed = false;
  /** The font fetches not landed yet, and whether a playing draw went on without each. */
  readonly #fetching = new Map<string, Promise<void>>();
  readonly #late = new Map<string, { late: boolean }>();

  constructor(o: CaptionFeedOptions) {
    this.#o = o;
  }

  /**
   * Before compositor `c` draws a plan: the files of the requests' faces set, then the requests;
   * `refused`: `c` refused them; `cut`: `signal` aborted while the draw waited on a fetch (nothing
   * was set: the caller drops the draw). `playing`: the draw waits on a fetch only briefly.
   */
  async before(c: CaptionCompositorLike, requestsJson: string | undefined, playing = false, signal?: AbortSignal): Promise<{ refused: boolean; cut: boolean }> {
    const json = requestsJson ?? "{}";
    if (json !== this.#last.json) this.#last = { json, shas: faceShas(json) };
    const waits = await Promise.all(this.#last.shas.map((sha) => this.#want(sha, playing, signal)));
    if (waits.includes("aborted")) return { refused: false, cut: true };
    return { refused: this.#setOn(c, json), cut: false };
  }

  /** A fetch that lands after this signals nothing. */
  close(): void {
    this.#closed = true;
  }

  /** The fonts, then the requests, set on `c`; true when it refused them. */
  #setOn(c: CaptionCompositorLike, json: string): boolean {
    if (this.#fonts !== undefined && this.#fonts.size > 0 && (this.#added || this.#on !== c)) {
      c.setCaptionFonts(this.#fonts);
      this.#on = c;
      this.#added = false;
    }
    if (this.#offered.c === c && this.#offered.json === json) return this.#offered.refused;
    try {
      c.setCaptions(json);
      this.#offered = { c, json, refused: false };
      return false;
    } catch (e) {
      const err = errorOf(e);
      this.#o.onNotice(err);
      try {
        if (json !== "{}") c.setCaptions("{}");
      } catch {
        // Nothing more to set: this frame draws with what the compositor holds.
      }
      // Only the requests' own fault is kept: anything else is offered again next frame.
      this.#offered = REFUSALS.has(err.code) ? { c, json, refused: true } : { c: undefined, json: "", refused: false };
      return true;
    }
  }

  /**
   * File `sha` fetched into the fonts. A draw not playing waits for its fetch at most
   * `pausedWaitMs`; a playing one for a first fetch at most `waitMs`, for a later one not at all.
   */
  async #want(sha: string, playing: boolean, signal: AbortSignal | undefined): Promise<Wait> {
    if (this.#fonts?.has(sha) === true) return "landed";
    let pending = this.#fetching.get(sha);
    const first = pending === undefined;
    if (pending === undefined) {
      const fetch = { late: false };
      pending = this.#o.files
        .get(sha)
        .then(
          (bytes) => {
            if (this.#insert(sha, bytes) && fetch.late && !this.#closed) this.#o.onLanded?.();
          },
          () => undefined,
        )
        .finally(() => {
          this.#fetching.delete(sha);
          this.#late.delete(sha);
        });
      this.#fetching.set(sha, pending);
      this.#late.set(sha, fetch);
    }
    const ms = playing ? (first ? (this.#o.waitMs ?? FONT_WAIT_MS) : 0) : (this.#o.pausedWaitMs ?? FONT_PAUSED_WAIT_MS);
    const w = await landedWithin(pending, ms, signal);
    if (w !== "landed") this.#markLate(sha);
    return w;
  }

  /** A playing draw went on without file `sha`: say so when it lands. */
  #markLate(sha: string): void {
    if (this.#closed) return;
    const f = this.#late.get(sha);
    if (f !== undefined) f.late = true;
  }

  /** True when the file went in. */
  #insert(sha: string, bytes: Uint8Array | undefined): boolean {
    if (bytes === undefined) return false;
    this.#fonts ??= this.#o.fonts();
    if (this.#fonts.has(sha)) return false;
    try {
      this.#fonts.insert(sha, bytes);
      this.#added = true;
      return true;
    } catch {
      // Not the file's bytes (`FetchedFonts` checks again): left out, the layer's fontMissing.
      return false;
    }
  }
}

/** How a wait on a fetch ended: it landed, the wait ran out (or was none), or `signal` cut it. */
type Wait = "landed" | "timedOut" | "aborted";

async function landedWithin(p: Promise<void>, ms: number, signal: AbortSignal | undefined): Promise<Wait> {
  if (ms <= 0) return "timedOut";
  if (signal?.aborted === true) return "aborted";
  let timer: ReturnType<typeof setTimeout> | undefined;
  let stop: (() => void) | undefined;
  try {
    return await Promise.race([
      p.then(() => "landed" as const),
      new Promise<Wait>((r) => {
        timer = setTimeout(() => r("timedOut"), ms);
        stop = () => r("aborted");
        signal?.addEventListener("abort", stop, { once: true });
      }),
    ]);
  } finally {
    clearTimeout(timer);
    if (stop !== undefined) signal?.removeEventListener("abort", stop);
  }
}
