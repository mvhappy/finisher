// A project folder's trusted root (#396, review B3): its real path and identity, taken when the
// registry opens the project. A write the server makes beneath the folder later (`agent.note`)
// starts from this real path, never from a fresh `realpath` of the registered folder, and is
// refused when the folder there now is a link or another folder (another device and inode).
import { lstat, realpath } from "node:fs/promises";
import { type FileIdentity, sameFile } from "./file-identity.ts";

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

/** Whether `root.real` is still the folder the project was opened from: no link, same identity. */
export async function stillRoot(root: TrustedRoot): Promise<boolean> {
  try {
    const st = await lstat(root.real, { bigint: true });
    return st.isDirectory() && !st.isSymbolicLink() && sameFile(st, root);
  } catch {
    return false;
  }
}
