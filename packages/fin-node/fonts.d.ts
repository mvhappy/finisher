// Types of `fonts.js`: the server's font manager (crates/fin-node/src/fonts).

/**
 * The font manager of a server data folder: the content-addressed cache
 * `<serverData>/fonts/`, its fetcher and the shared measurer. Engines opened on the same
 * folder share it. Their `status()` gains `fonts { missing, fetching, failed }` and the
 * warnings `FONT_MISSING`, `FONT_FETCH_FAILED` and `FONTS_DAMAGED`; a change is a `status`
 * event. Projects' missing pins are fetched in the background on open, after a commit or
 * import, when a measurement finds bytes missing and when `fontsPlan` pins them, unless
 * `setAutoFetch(false)` or `FIN_FONTS_OFFLINE=1`.
 */
export declare class FontManager {
  private constructor();
  static open(serverData: string): FontManager;
  /** Whether background fetching is on now. */
  readonly autoFetch: boolean;
  /** `fonts.autoFetch`, at run time (`FIN_FONTS_OFFLINE=1` keeps it off). */
  setAutoFetch(on: boolean): void;
  /**
   * Replaces the enabled plugin packs' font catalogs: `[{ id, catalogs: [<catalog.json
   * text>] }]` JSON, in merge order; returns `{ rejected: [{ id, code, message, details }] }`
   * JSON. A pack whose catalogs break the built-in catalog's rules, or clash with it or an
   * earlier pack (`FONT_CATALOG_INVALID`, rule `catalogIdTaken` or `unique`), is left out
   * whole; the others merge. Pins are untouched (a pinned font keeps its cached file).
   */
  setExtraCatalogs(packsJson: string): string;
  /** The `FontCatalog` JSON: the built-in catalog and the enabled packs' entries. */
  catalog(): string;
  /** Resolves to the `FontsStatus` JSON: every file's state. */
  status(): Promise<string>;
  /**
   * Fetches now (`{ sha256?, entries?, keys?, pinned? }` JSON; `pinned`: an open project's
   * id), even with background fetching off; resolves to the `FontsStatus` JSON or rejects
   * with `FONT_FETCH_FAILED`, `FONT_NOT_IN_CATALOG`, `PROJECT_NOT_FOUND` or `FONTS_DAMAGED`.
   */
  fetch(reqJson: string): Promise<string>;
}
