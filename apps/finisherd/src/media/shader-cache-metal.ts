// The macOS half of the GPU shader cache (7C Task 21, #876; spec 7 §25.4): Finisher's own Metal
// shader archive, one file that is both a Metal library of the compositor's stage functions and
// a binary archive of its pipelines (`fin_compositor::metal_archive`). The `media.shaderCache`
// warm job records it into its `out/` (`FIN_METAL_ARCHIVE_OUT`); `finisherd` checks it (one
// regular file, never a link, Metal's archive header, size capped) and publishes it read-only
// like Mesa's databases. A media worker gets its path in `FIN_METAL_ARCHIVE` and a read grant on
// that file alone, so it needs none of the user's own Metal shader caches. Apple ships the Metal
// driver with the OS, and wgpu reports no driver strings for it, so the key also holds the
// macOS build: an archive warmed on another build is not handed out and is warmed again.
import { constants, readFileSync } from "node:fs";
import { lstat, open, readdir } from "node:fs/promises";
import { join } from "node:path";

/** The archive's name in the warm job's `out/cache/` and in a generation. */
export const METAL_ARCHIVE = "metal.archive";
/** The worker's variables: the archive it uses, and the one the warm job records. */
export const METAL_ARCHIVE_ENV = "FIN_METAL_ARCHIVE";
export const METAL_ARCHIVE_OUT_ENV = "FIN_METAL_ARCHIVE_OUT";
/** An archive's size cap (the compositor's ~50 pipelines make under 1 MiB on an M4). */
export const METAL_ARCHIVE_CAP = 64 << 20;
/** The first four bytes Metal writes to a serialised binary archive (macOS 27). */
const HEADER = Buffer.from([0xcb, 0xfe, 0xba, 0xbe]);

/** `ProductBuildVersion` of `/System/Library/CoreServices/SystemVersion.plist` (as `fin_media::frames::gpu::os_build`), `undefined` when it cannot be read. */
export function macosBuild(plist = "/System/Library/CoreServices/SystemVersion.plist"): string | undefined {
  try {
    const m = /<key>ProductBuildVersion<\/key>\s*<string>([^<]{1,32})<\/string>/.exec(readFileSync(plist, "utf8").slice(0, 64 << 10));
    return m?.[1];
  } catch {
    return undefined;
  }
}

/**
 * The archive the warm job left in `dir` (its `out/cache`): its path, `undefined` when there is
 * no `dir` or nothing in it, or `refuse`'s error for anything else (a link, another entry, a
 * file without Metal's header, over the cap).
 */
export async function foundMetalArchive(dir: string, refuse: (why: string, path: string) => unknown): Promise<string | undefined> {
  const top = await lstat(dir).catch(() => undefined);
  if (top === undefined) return undefined;
  if (!top.isDirectory()) throw refuse("not a directory", dir);
  const entries = await readdir(dir);
  if (entries.length === 0) return undefined;
  const other = entries.find((e) => e !== METAL_ARCHIVE);
  if (other !== undefined) throw refuse("an entry that is not the archive", join(dir, other));
  const path = join(dir, METAL_ARCHIVE);
  const h = await open(path, constants.O_RDONLY | constants.O_NOFOLLOW).catch(() => undefined);
  if (h === undefined) throw refuse("a link or a special file", path);
  try {
    const st = await h.stat();
    if (!st.isFile()) throw refuse("a link or a special file", path);
    if (st.size > METAL_ARCHIVE_CAP) throw refuse("over the size cap", path);
    const b = Buffer.alloc(HEADER.length);
    const { bytesRead } = await h.read(b, 0, b.length, 0);
    if (bytesRead !== HEADER.length || !b.equals(HEADER)) throw refuse("not a Metal archive", path);
  } finally {
    await h.close();
  }
  return path;
}
