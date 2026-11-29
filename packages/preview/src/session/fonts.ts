/**
 * The preview session's fonts (6F Decision 18, #860): without a measurer every caption of a frame
 * plan is unmeasured (`fin-wasm` `core/session.rs`: `noMeasurer`) and the compositor reports it
 * `CAPTIONS_UNMEASURED`. The project's pinned font files are fetched through `fonts.url`
 * ([`FontFiles`]: checked against their SHA-256, held by it) into one `fin-wasm` `FetchedFonts`
 * (which checks the hash again as each file goes in), and every `Session` handle the page's
 * `PreviewSession` makes is given it (`setFonts`, a copy: set again whenever a file arrives).
 *
 * - **Pins:** the snapshot's (`project.fonts.pins`, read with each new handle), and those of every
 *   record the current handle applies that pins or repins a face (`font.pin`, `font.repin`), or
 *   moves pins to a font asset's new file (`asset.update` whose diff records a `font` change:
 *   the op's `font.sha256`, and an inverse's `pins`; an undo or a revert through it the same).
 * - **A file that arrives** is set on the current handle at once, and the session is told its drawn
 *   state changed (`changed`, `PreviewSession.changed`), so a paused picture is drawn again with
 *   its captions measured.
 * - A file that cannot be had is left out (the caption's own `fontMissing` names its face) and is
 *   asked for again after [`FONT_RETRY_MS`] (`font-files.ts`' own window), until it is had or the
 *   session closes ([`SessionFonts.close`]).
 */
import { FONT_RETRY_MS, type FontFiles } from "../font-files.ts";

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

type OpLike = { op?: unknown; pin?: { sha256?: unknown }; font?: { sha256?: unknown }; pins?: Record<string, { sha256?: unknown }> };

/** The SHA-256 of the faces a committed record (as JSON) pins, repins or moves pins to. */
export function recordPinShas(committedTxJson: string): string[] {
  // Most records pin nothing: no parse for them.
  if (!committedTxJson.includes('"font.') && !committedTxJson.includes('"asset.update"')) return [];
  try {
    const r = JSON.parse(committedTxJson) as { tx?: { ops?: unknown }; diff?: { changes?: unknown } };
    const ops = r.tx?.ops;
    if (!Array.isArray(ops)) return [];
    // `asset.update` moves pins only where its diff records a `font/<key>` change (`asset_update.rs`).
    const moved = Array.isArray(r.diff?.changes) && r.diff.changes.some((c) => (c as { kind?: unknown })?.kind === "font");
    const out: string[] = [];
    const add = (sha: unknown) => void (typeof sha === "string" && !out.includes(sha) && out.push(sha));
    for (const op of ops as OpLike[]) {
      if (op?.op === "font.pin" || op?.op === "font.repin") add(op.pin?.sha256);
      else if (op?.op === "asset.update" && moved) {
        add(op.font?.sha256);
        for (const pin of Object.values(op.pins ?? {})) add(pin?.sha256);
      }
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
  /** The files a fetch missed, asked for again by [`#retry`]'s timer. */
  readonly #missed = new Set<string>();
  #retry: ReturnType<typeof setTimeout> | undefined;
  #closed = false;

  constructor(o: SessionFontsOptions) {
    this.#o = o;
  }

  /** `handle` is the session's current one from now on: given the files held, then those of `shas` as they arrive. */
  attach(handle: FontsTarget, shas: readonly string[]): Promise<void> {
    // A snapshot reload that lands after close attaches nothing (its handle may already be freed).
    if (this.#closed) return Promise.resolve();
    this.#current = handle;
    // The new handle's pins are all the files wanted now: earlier misses are asked again only through them.
    this.#missed.clear();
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
    if (missing.length === 0 || this.#closed) return this.#pending;
    const run = Promise.all(missing.map((sha) => this.#o.files.get(sha).then((bytes) => this.#insert(sha, bytes))))
      .then((got) => {
        for (const [i, sha] of missing.entries()) if (!got[i] && !this.#o.fonts.has(sha)) this.#missed.add(sha);
        this.#schedule();
        if (!got.some(Boolean) || this.#current === undefined) return;
        this.#current.setFonts(this.#o.fonts);
        this.#o.changed();
      })
      // A handle freed under it (the session closed): nothing to measure for.
      .catch(() => undefined);
    this.#pending = this.#pending.then(() => run);
    return run;
  }

  /** No fetch is tried again from now on, and one still running sets nothing (the session closed, its handle freed). */
  close(): void {
    this.#closed = true;
    this.#current = undefined;
    if (this.#retry !== undefined) clearTimeout(this.#retry);
    this.#retry = undefined;
    this.#missed.clear();
  }

  /** The missed files asked for again after [`FONT_RETRY_MS`], once (each miss schedules the next). */
  #schedule(): void {
    if (this.#closed || this.#retry !== undefined || this.#missed.size === 0) return;
    this.#retry = setTimeout(() => {
      this.#retry = undefined;
      const again = [...this.#missed];
      this.#missed.clear();
      void this.want(again);
    }, FONT_RETRY_MS);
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
