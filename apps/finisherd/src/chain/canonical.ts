// Canonical paths for the chain's resolvers (`resolve.ts`): a path's real path, read as bytes and
// used only when those bytes are its string's UTF-8 form.
//
// Node's string `realpath` decodes a name's bytes as UTF-8, so on Linux a raw byte reads as
// U+FFFD and the string names a sibling (`a<0xff>` and `a<U+FFFD>` are two directories). A reach
// check on that string would judge the sibling, while a reader that follows the link opens the
// raw-byte file (#543). Every resolver therefore canonicalises through `canonical`, which
// refuses such a path (`INVALID_REQUEST {field, reason: "notUtf8"}`), never uses it.
import { realpath } from "node:fs/promises";
import { basename, dirname, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../errors.ts";

/**
 * The real path of `p` (absolute and normalised). A path that does not exist (yet) is its
 * nearest existing ancestor's real path joined with the rest, so a symlinked folder above a
 * missing file is still followed (review of Task 5, M2); the rest has no symlink, as it does
 * not exist. A path no ancestor of which resolves stays as given. Lossy (string `realpath`):
 * the chain uses `canonicalPathUtf8`.
 */
export function canonicalPath(p: string): Promise<string> {
  return canonicalWith(p, (at) => realpath(at));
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
  const bytes = await realpath(p, { encoding: "buffer" });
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
      if (e instanceof PathNotUtf8) throw e;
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

/** `PathNotUtf8` as `notUtf8(field)`; anything else (none is expected) as `INTERNAL`. */
export function pathError(field: string): (e: unknown) => FinError {
  return (e) => (e instanceof PathNotUtf8 ? notUtf8(field) : finError("INTERNAL", `${field}: its real path could not be resolved`, { field }));
}

/** `canonicalPathUtf8(p)` for the chain: a path with no UTF-8 spelling is `notUtf8(field)`. */
export function canonical(p: string, field: string): Effect.Effect<string, FinError> {
  return Effect.tryPromise({ try: () => canonicalPathUtf8(p), catch: pathError(field) });
}

/**
 * `canonicalPathUtf8(p)` for a folder the server knows (a project's, a root): `undefined` when it
 * has no UTF-8 spelling, so it is no root at all (its string would name a sibling).
 */
export function canonicalKnown(p: string): Effect.Effect<string | undefined> {
  return Effect.promise(() => canonicalPathUtf8(p).catch(() => undefined));
}
