/**
 * The preview session's fonts (6F Decision 18, #860): without a measurer every caption of a frame
 * plan is unmeasured (`fin-wasm` `core/session.rs`: `noMeasurer`) and the compositor reports it
 * `CAPTIONS_UNMEASURED`. The project's pinned font files are fetched through `fonts.url`
 * ([`FontFiles`]: checked against their SHA-256, held by it) into one `fin-wasm` `FetchedFonts`
 * (which checks the hash again as each file goes in), and every `Session` handle the page's
 * `PreviewSession` makes is given it (`setFonts`, a copy: set again whenever a file arrives).
 *
 * - **Pins:** the snapshot's (`project.fonts.pins`, read with each new handle), and those of every
 *   record the current handle applies that pins or repins a face (`font.pin`, `font.repin`).
 * - **A file that arrives** is set on the current handle at once, and the session is told its drawn
 *   state changed (`changed`, `PreviewSession.changed`), so a paused picture is drawn again with
 *   its captions measured.
 * - A file that cannot be had is left out (the caption's own `fontMissing` names its face) and is
 *   asked for again only after [`FONT_RETRY_MS`] (`font-files.ts`), when a pin names it again.
 */
import type { FontFiles } from "../font-files.ts";

/** What the session uses of `fin-wasm`'s `FetchedFonts`: `insert` throws for bytes that are not the file's. */
export interface FetchedFontsLike {
  insert(sha256: string, bytes: Uint8Array): void;
  has(sha256: string): boolean;
}

/** What it uses of a `Session` handle. */
export interface FontsTarget {
  setFonts(fonts: FetchedFontsLike): void;
}

export interface SessionFontsOptions {
  readonly files: Pick<FontFiles, "get">;
  /** One `FetchedFonts` for the session's life (`new glue.FetchedFonts()`). */
  readonly fonts: FetchedFontsLike;
  /** The drawn state changed: a file arrived (`PreviewSession.changed`). */
  readonly changed: () => void;
}

/** The SHA-256 of the faces a committed record (as JSON) pins or repins. */
export function recordPinShas(committedTxJson: string): string[] {
  // Most records pin nothing: no parse for them.
  if (!committedTxJson.includes('"font.')) return [];
  try {
    const ops = (JSON.parse(committedTxJson) as { tx?: { ops?: unknown } }).tx?.ops;
    if (!Array.isArray(ops)) return [];
    const out: string[] = [];
    for (const op of ops as Array<{ op?: unknown; pin?: { sha256?: unknown } }>) {
      const sha = op?.pin?.sha256;
      if ((op?.op === "font.pin" || op?.op === "font.repin") && typeof sha === "string" && !out.includes(sha)) out.push(sha);
    }
    return out;
  } catch {
    return [];
  }
}

export class SessionFonts {
  readonly #o: SessionFontsOptions;
  #current: FontsTarget | undefined;
  #pending: Promise<void> = Promise.resolve();

  constructor(o: SessionFontsOptions) {
    this.#o = o;
  }

  /** `handle` is the session's current one from now on: given the files held, then those of `shas` as they arrive. */
  attach(handle: FontsTarget, shas: readonly string[]): Promise<void> {
    this.#current = handle;
    handle.setFonts(this.#o.fonts);
    return this.want(shas);
  }

  /**
   * [`attach`]es a snapshot's new handle (the files of its project's pins) and watches what it
   * applies: a record that pins a face fetches its file. Returns `handle`.
   */
  track<H extends FontsTarget & { apply(committedTxJson: string): number }>(handle: H, shas: readonly string[] = []): H {
    const apply = handle.apply.bind(handle);
    handle.apply = (json: string): number => {
      const rev = apply(json);
      const pinned = recordPinShas(json);
      if (pinned.length > 0) void this.want(pinned);
      return rev;
    };
    void this.attach(handle, shas);
    return handle;
  }

  /** Fetches the files of `shas` not held; once any went in, sets them on the current handle and says so. */
  want(shas: readonly string[]): Promise<void> {
    const missing = shas.filter((s) => !this.#o.fonts.has(s));
    if (missing.length === 0) return this.#pending;
    const run = Promise.all(missing.map((sha) => this.#o.files.get(sha).then((bytes) => this.#insert(sha, bytes))))
      .then((got) => {
        if (!got.some(Boolean) || this.#current === undefined) return;
        this.#current.setFonts(this.#o.fonts);
        this.#o.changed();
      })
      // A handle freed under it (the session closed): nothing to measure for.
      .catch(() => undefined);
    this.#pending = this.#pending.then(() => run);
    return run;
  }

  /** Resolves once every fetch asked so far has settled (tests). */
  idle(): Promise<void> {
    return this.#pending;
  }

  #insert(sha: string, bytes: Uint8Array | undefined): boolean {
    if (bytes === undefined || this.#o.fonts.has(sha)) return false;
    try {
      this.#o.fonts.insert(sha, bytes);
      return true;
    } catch {
      return false;
    }
  }
}
