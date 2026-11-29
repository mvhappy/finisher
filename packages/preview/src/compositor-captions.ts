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
 * - **Refused requests** (`setCaptions` throws `INVALID_FORMAT`): a notice, and the frame is
 *   drawn with none (its measured captions `LAYER_UNAVAILABLE {reason: notYet}`).
 */
import type { CaptionCompositorLike, CaptionFontsLike } from "./captions.ts";
import type { FontFiles } from "./font-files.ts";
import type { FinErrorLike } from "./session/rpc.ts";

export interface CaptionFeedOptions {
  readonly files: Pick<FontFiles, "get">;
  /** A new `FetchedFonts` of the main build (made on the first face). */
  readonly fonts: () => CaptionFontsLike;
  readonly onNotice: (n: FinErrorLike) => void;
}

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

  constructor(o: CaptionFeedOptions) {
    this.#o = o;
  }

  /** Before compositor `c` draws a plan: the files of the requests' faces set, then the requests. */
  async before(c: CaptionCompositorLike, requestsJson: string | undefined): Promise<void> {
    const json = requestsJson ?? "{}";
    if (json !== this.#last.json) this.#last = { json, shas: faceShas(json) };
    for (const sha of this.#last.shas) await this.#want(sha);
    if (this.#fonts !== undefined && this.#fonts.size > 0 && (this.#added || this.#on !== c)) {
      c.setCaptionFonts(this.#fonts);
      this.#on = c;
      this.#added = false;
    }
    try {
      c.setCaptions(json);
    } catch (e) {
      this.#o.onNotice(errorOf(e));
      if (json !== "{}") c.setCaptions("{}");
    }
  }

  async #want(sha: string): Promise<void> {
    if (this.#fonts?.has(sha) === true) return;
    const bytes = await this.#o.files.get(sha);
    if (bytes === undefined) return;
    this.#fonts ??= this.#o.fonts();
    if (this.#fonts.has(sha)) return;
    try {
      this.#fonts.insert(sha, bytes);
      this.#added = true;
    } catch {
      // Not the file's bytes (`FetchedFonts` checks again): left out, the layer's fontMissing.
    }
  }
}
