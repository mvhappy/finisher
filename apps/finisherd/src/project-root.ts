// A project folder's trusted root (#396, review B3): its real path and identity, taken when the
// registry opens the project. A write the server makes beneath the folder later (`agent.note`)
// starts from this real path, never from a fresh `realpath` of the registered folder, and hands
// the identity to the native call, which refuses it when the folder its root handle holds is a
// link or another folder (another device and inode; #620, compared on the handle, not by path).
import { lstat, realpath } from "node:fs/promises";
import type { FileIdentity } from "./file-identity.ts";

export interface TrustedRoot extends FileIdentity {
  /** The folder's real path when the project was opened. */
  readonly real: string;
}

/** `dir`'s real path and identity now; `undefined` when it is no folder (any more). */
export async function trustRoot(dir: string): Promise<TrustedRoot | undefined> {
  try {
    const real = await realpath(dir);
    const st = await lstat(real, { bigint: true });
    return st.isDirectory() ? { real, dev: st.dev, ino: st.ino } : undefined;
  } catch {
    return undefined;
  }
}

