// Fonts for eval tasks (plan 7H Task 12, `caption-too-long`). A caption is measured only with its
// pinned font's bytes, and the eval server never fetches a font (`FIN_FONTS_OFFLINE=1`), so a task
// that needs its captions measured names font catalog entries (`fonts` in `task.json`). Their
// files are pinned by the built-in font catalog `crates/fin-fonts/catalog/catalog.json` (SHA-256,
// size, upstream URLs at pinned commits, a licence from its own permissive allow-list), fetched
// into the fixture cache at `<cache>/fonts/<sha256>` by `node scripts/fixture-cache.mjs font
// <entry>`, and copied by the runner into the eval server's font cache before the server starts.
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

/** The built-in font catalog: the one `finisherd` of this checkout is built with. */
export const CATALOG = fileURLToPath(new URL("../crates/fin-fonts/catalog/catalog.json", import.meta.url));

/** The built-in catalog, parsed. */
export const readCatalog = (path = CATALOG) => JSON.parse(readFileSync(path, "utf8"));

/** Where the font file `sha256` sits in the fixture cache `cacheDir`. */
export const fontPath = (cacheDir, sha256) => join(cacheDir, "fonts", sha256);

/**
 * The distinct files of `entry`'s styles in `catalog`, in style order: `{sha256, size, urls}`
 * (a variable font serving several styles is one file). An unknown entry is refused.
 */
export function catalogFiles(catalog, entry) {
  const e = catalog.entries?.find((x) => x.id === entry);
  if (!e) throw new Error(`no font catalog entry ${entry} (the catalog's: ${(catalog.entries ?? []).map((x) => x.id).join(", ")})`);
  const out = new Map();
  for (const s of e.styles) {
    if (!/^[0-9a-f]{64}$/.test(s.file?.sha256 ?? "") || !(Number.isSafeInteger(s.file.size) && s.file.size > 0)) throw new Error(`font ${entry}/${s.id}: no pinned SHA-256 and size`);
    if (!out.has(s.file.sha256)) out.set(s.file.sha256, { sha256: s.file.sha256, size: s.file.size, urls: s.sources.map((x) => x.url) });
  }
  return [...out.values()];
}
