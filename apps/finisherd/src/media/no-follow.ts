// A no-follow open of a file the server names itself (a cached font, a staged asset or font,
// #861). `O_NOFOLLOW` refuses a link at the name where the OS has it; Windows has none, so there
// `open` follows a link (a symlink or a junction's file) to its target. After the open the name is
// looked at without following (`lstat`): a link, or any file other than the one the handle holds
// (another file renamed over the name between the two), and the handle is closed and nothing is
// read. What is read is then a file that sat at the name itself, as `O_NOFOLLOW` gives elsewhere
// (a hard link to it is that file, on every OS).
import { constants } from "node:fs";
import { type FileHandle, lstat, open } from "node:fs/promises";

/** Read-only, never through a link where the OS can refuse one, never blocking on a FIFO. */
export const OPEN_NO_FOLLOW = constants.O_RDONLY | (constants.O_NOFOLLOW ?? 0) | (constants.O_NONBLOCK ?? 0);

/** `path` opened with `OPEN_NO_FOLLOW`, or `undefined` when it cannot be opened or is a link (module docs). */
export async function openNoFollow(path: string, platform: NodeJS.Platform = process.platform): Promise<FileHandle | undefined> {
  const fh = await open(path, OPEN_NO_FOLLOW).catch(() => undefined);
  if (fh === undefined || platform !== "win32") return fh;
  try {
    const [held, named] = await Promise.all([fh.stat({ bigint: true }), lstat(path, { bigint: true })]);
    if (!named.isSymbolicLink() && named.dev === held.dev && named.ino === held.ino) return fh;
  } catch {
    // Gone between the two: not the file the name holds.
  }
  await fh.close().catch(() => undefined);
  return undefined;
}
