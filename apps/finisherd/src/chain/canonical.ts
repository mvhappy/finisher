// Canonical paths for the chain's resolvers (`resolve.ts`): a path's real path, read as bytes and
// used only when those bytes are its string's UTF-8 form.
//
// Node's string `realpath` decodes a name's bytes as UTF-8, so on Linux a raw byte reads as
// U+FFFD and the string names a sibling (`a<0xff>` and `a<U+FFFD>` are two directories). A reach
// check on that string would judge the sibling, while a reader that follows the link opens the
// raw-byte file (#543). Every resolver therefore canonicalises through `canonicalKnown`; a path
// with no UTF-8 spelling is checked as `unspellable` (inside no root) and refused
// (`INVALID_REQUEST {field, reason: "notUtf8"}`) once the call is otherwise in reach.
//
// A request's paths name users' files (originals, a NAS, a share): each `realpath` runs under the
// shared limiter for originals (#218, `media/original-fs.ts`), and a stalled volume is never taken
// for a missing component (`MEDIA_BUSY`, which `canonicalOrBusy` hands the chain).
import { realpath } from "node:fs/promises";
import { basename, dirname, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";
import { forClient, isBusy, ORIGINAL_FS } from "../media/original-fs.ts";

/**
 * The real path of `p` (absolute and normalised). A path that does not exist (yet) is its
 * nearest existing ancestor's real path joined with the rest, so a symlinked folder above a
 * missing file is still followed (review of Task 5, M2); the rest has no symlink, as it does
 * not exist. A path no ancestor of which resolves stays as given. Lossy (string `realpath`):
 * the chain uses `canonicalPathUtf8`.
 */
export function canonicalPath(p: string): Promise<string> {
  return canonicalWith(p, (at) => ORIGINAL_FS.realpath(at));
}

/**
 * A real path with no UTF-8 spelling: a name's raw bytes that are not UTF-8 (Linux), an
 * unpaired surrogate (Windows, or sent). Its string form names another file (each such byte
 * reads as U+FFFD) or none, so it is refused, never used (second review of arch-schema9 batch 2).
 */
export class PathNotUtf8 extends Error {
  constructor() {
    super("the path has no UTF-8 spelling");
  }
}

/**
 * `realpath(p)` read as bytes, answered only when those bytes are its string's UTF-8 form, else
 * `PathNotUtf8`; strict (a path that does not exist fails, as `realpath`). `p` itself must be
 * well formed: an unpaired surrogate reaches the filesystem as U+FFFD.
 */
export async function realPathUtf8(p: string): Promise<string> {
  if (!p.isWellFormed()) throw new PathNotUtf8();
  const bytes = await ORIGINAL_FS.call(p, () => realpath(p, { encoding: "buffer" }));
  const real = bytes.toString("utf8");
  if (!Buffer.from(real, "utf8").equals(bytes)) throw new PathNotUtf8();
  return real;
}

/** `canonicalPath` whose real part is read by `realPathUtf8`: `PathNotUtf8` when it has no UTF-8 spelling. */
export function canonicalPathUtf8(p: string): Promise<string> {
  if (!p.isWellFormed()) return Promise.reject(new PathNotUtf8());
  return canonicalWith(p, realPathUtf8);
}

async function canonicalWith(p: string, real: (at: string) => Promise<string>): Promise<string> {
  const rest: string[] = [];
  let at = p;
  for (;;) {
    try {
      const r = await real(at);
      return rest.length === 0 ? r : join(r, ...rest.reverse());
    } catch (e) {
      if (e instanceof PathNotUtf8 || isBusy(e)) throw e;
      const up = dirname(at);
      if (up === at) return p;
      rest.push(basename(at));
      at = up;
    }
  }
}

/** The refusal of a path (the payload's `field`) whose real path has no UTF-8 spelling. */
export function notUtf8(field: string): FinError {
  return finError("INVALID_REQUEST", `${field}: its real path has no UTF-8 spelling`, { field, reason: "notUtf8" }, "Rename the folder so that its path is valid UTF-8.");
}

/**
 * What a resolver checks in place of a path with no UTF-8 spelling (#543): the path as sent
 * behind a NUL, which no real path and no root holds, so it is inside no root and a handler
 * given it opens nothing.
 */
export function unspellable(sent: string): string {
  return `\0${sent}`;
}

/** Whether `p` is an `unspellable` placeholder. */
export function isUnspellable(p: string): boolean {
  return p.startsWith("\0");
}

/**
 * `canonicalPathUtf8(p)`, `undefined` when it has no UTF-8 spelling (its string would name a
 * sibling), or `{busy}` when a volume on the way does not answer (#218: the limiter's refusal, for
 * a client, naming no path).
 */
export function canonicalOrBusy(p: string): Effect.Effect<string | { readonly busy: FinError } | undefined> {
  return Effect.promise(() => canonicalPathUtf8(p).catch((e: unknown) => (isBusy(e) ? { busy: forClient(e) as FinError } : undefined)));
}

/** `canonicalPathUtf8(p)`, `undefined` when it has no UTF-8 spelling (its string would name a sibling) or cannot be read now. */
export function canonicalKnown(p: string): Effect.Effect<string | undefined> {
  return Effect.promise(() => canonicalPathUtf8(p).catch(() => undefined));
}
