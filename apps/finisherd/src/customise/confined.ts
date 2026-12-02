// Folders under server data reached without a link (8I Task 7): a person's pack folders
// (`<server-data>/user/pack`, `<server-data>/server/pack`) and the folder their staged copies are
// validated in (`<server-data>/tmp/local-packs`). Every component from server data down is
// `lstat`ed: one that is a link, or not a folder, refuses the whole path, so nothing is read,
// written or deleted through a link that leads out of server data. Server data itself is the
// canonical folder the server was started with (`config.ts` `canonicalServerData`).

import { lstatSync, mkdirSync, rmSync } from "node:fs";
import { join } from "node:path";
import { firstLine } from "../agent/file-cache.ts";

/** A path's components: absent from the first missing one, refused, or each one's `dev:ino`. */
export type Chain = { readonly absent: true } | { readonly error: string } | { readonly ids: string };

/** `parts` under `root`, each component `lstat`ed: none a link, each a folder. */
export function chainOf(root: string, parts: ReadonlyArray<string>): Chain {
  const ids: string[] = [];
  for (let i = 0; i < parts.length; i++) {
    const rel = parts.slice(0, i + 1).join("/");
    try {
      const st = lstatSync(join(root, ...parts.slice(0, i + 1)));
      if (st.isSymbolicLink()) return { error: `${rel} is a link` };
      if (!st.isDirectory()) return { error: `${rel} is not a folder` };
      ids.push(`${st.dev}:${st.ino}`);
    } catch (e) {
      const code = (e as { code?: unknown }).code;
      if (code === "ENOENT" || code === "ENOTDIR") return { absent: true };
      return { error: `${rel}: ${String(code ?? firstLine(e))}` };
    }
  }
  return { ids: ids.join("/") };
}

/** Where a person's packs are staged for the validator. */
export const STAGE_PARTS: ReadonlyArray<string> = ["tmp", "local-packs"];

/**
 * The staging folder under `root`, made (private) where missing, never through a link; with
 * `clear`, what a crashed server left in it goes first. A link anywhere on the way is refused and
 * nothing is touched.
 */
export function stagingDir(root: string, clear = false): { readonly dir: string } | { readonly error: string } {
  for (let i = 1; i <= STAGE_PARTS.length; i++) {
    const parts = STAGE_PARTS.slice(0, i);
    const got = chainOf(root, parts);
    if ("error" in got) return { error: `${got.error}: the staging folder is not used` };
    const dir = join(root, ...parts);
    const last = i === STAGE_PARTS.length;
    try {
      if (last && clear && "ids" in got) rmSync(dir, { recursive: true, force: true });
      if ("absent" in got || (last && clear)) mkdirSync(dir, { mode: 0o700 });
    } catch (e) {
      const code = (e as { code?: unknown }).code;
      if (code !== "EEXIST") return { error: `${parts.join("/")}: ${String(code ?? firstLine(e))}` };
    }
  }
  // Made or found: checked once more, so a link put in meanwhile is never used.
  const now = chainOf(root, STAGE_PARTS);
  return "ids" in now ? { dir: join(root, ...STAGE_PARTS) } : { error: `${"error" in now ? now.error : "tmp/local-packs is gone"}: the staging folder is not used` };
}
