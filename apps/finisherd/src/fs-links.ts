// A path resolved the way a writer resolves it (6E Task 14 review, the dangling-link addendum):
// every existing component through `realpath`, and a **dangling link** followed to its target, so
// a link whose target does not exist yet is judged by where a write through it would land. The
// export destination's rules (`media/destination.ts`) and the chain's `outFile` reach check
// (`chain/resolve.ts`) share it, so both see the same folder.
import { readlink, realpath } from "node:fs/promises";
import { basename, dirname, join, resolve } from "node:path";

/** How many links a path may pass through while it is resolved (Linux's `MAXSYMLINKS`). */
export const MAX_LINKS = 40;

const errno = (e: unknown): unknown => (e as { code?: unknown }).code;

/**
 * `path` resolved through links: its deepest existing ancestor's real path with the rest
 * appended. A **dangling link** on the way is followed to where it points (resolved from its own
 * folder), so a link to a protected folder that does not exist yet still resolves into it; more
 * than [`MAX_LINKS`] of them, or a loop, is `ELOOP`.
 */
export async function resolveThroughLinks(path: string, hops = 0): Promise<string> {
  const rest: string[] = [];
  let cur = path;
  for (;;) {
    try {
      return join(await realpath(cur), ...rest.reverse());
    } catch (e) {
      if (errno(e) !== "ENOENT") throw e;
      const target = await readlink(cur).catch(() => undefined);
      if (target !== undefined) {
        if (hops >= MAX_LINKS) throw Object.assign(new Error(`more than ${MAX_LINKS} links resolving ${path}`), { code: "ELOOP" });
        return resolveThroughLinks(join(resolve(await realpath(dirname(cur)), target), ...rest.reverse()), hops + 1);
      }
      const parent = resolve(cur, "..");
      if (parent === cur) throw e;
      rest.push(basename(cur));
      cur = parent;
    }
  }
}

