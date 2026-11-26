// A path resolved the way a writer resolves it (6E Task 14 review, the dangling-link addendum):
// every existing component through `realpath`, and a **dangling link** followed to its target, so
// a link whose target does not exist yet is judged by where a write through it would land. The
// export destination's rules (`media/destination.ts`) and the chain's `outFile` reach check
// (`chain/resolve.ts`) share it, so both see the same folder.
import { readlink } from "node:fs/promises";
import { basename, dirname, join, resolve } from "node:path";
import { PathNotUtf8, realPathUtf8 } from "./chain/canonical.ts";
import { isBusy, ORIGINAL_FS } from "./media/original-fs.ts";

/** How many links a path may pass through while it is resolved (Linux's `MAXSYMLINKS`). */
export const MAX_LINKS = 40;

const errno = (e: unknown): unknown => (e as { code?: unknown }).code;

/**
 * `path` resolved through links: its deepest existing ancestor's real path with the rest
 * appended. A **dangling link** on the way is followed to where it points (resolved from its own
 * folder), so a link to a protected folder that does not exist yet still resolves into it; more
 * than [`MAX_LINKS`] of them, or a loop, is `ELOOP`. `utf8` (the chain's reach check, #543): every
 * real path and link target is read as bytes, and one with no UTF-8 spelling is `PathNotUtf8`
 * (its string would name a sibling). Every call runs under the shared limiter for originals (#218):
 * a stalled volume throws `MEDIA_BUSY`, never taken for a missing component.
 */
export async function resolveThroughLinks(path: string, hops = 0, utf8 = false): Promise<string> {
  const real = utf8 ? realPathUtf8 : (p: string) => ORIGINAL_FS.realpath(p);
  const rest: string[] = [];
  let cur = path;
  for (;;) {
    try {
      return join(await real(cur), ...rest.reverse());
    } catch (e) {
      if (errno(e) !== "ENOENT") throw e;
      const target = await linkTarget(cur, utf8).catch((l: unknown) => {
        if (l instanceof PathNotUtf8 || isBusy(l)) throw l;
        return undefined;
      });
      if (target !== undefined) {
        if (hops >= MAX_LINKS) throw Object.assign(new Error(`more than ${MAX_LINKS} links resolving ${path}`), { code: "ELOOP" });
        return resolveThroughLinks(join(resolve(await real(dirname(cur)), target), ...rest.reverse()), hops + 1, utf8);
      }
      const parent = resolve(cur, "..");
      if (parent === cur) throw e;
      rest.push(basename(cur));
      cur = parent;
    }
  }
}

/** `readlink(p)`; with `utf8`, read as bytes and `PathNotUtf8` when they are not its string's UTF-8 form. */
async function linkTarget(p: string, utf8: boolean): Promise<string> {
  if (!utf8) return ORIGINAL_FS.call(p, () => readlink(p));
  const bytes = await ORIGINAL_FS.call(p, () => readlink(p, { encoding: "buffer" }));
  const target = bytes.toString("utf8");
  if (!Buffer.from(target, "utf8").equals(bytes)) throw new PathNotUtf8();
  return target;
}
