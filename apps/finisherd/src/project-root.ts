// A project folder's trusted root (#396, review B3): its real path and identity, taken when the
// registry opens the project. A write the server makes beneath the folder later (`agent.note`)
// starts from this real path, never from a fresh `realpath` of the registered folder, and hands
// the identity to the native call, which refuses it when the folder its root handle holds is a
// link or another folder (another device and inode; #620, compared on the handle, not by path).
//
// The engine opens the folder by path and exposes no handle of it, so the root is the folder's
// identity taken before the engine opens it and again after (#626): a folder replaced in between
// (or gone) fails the open once its engine has closed (a retry opens after it, not beside it),
// and no root is recorded that the engine did not open. Not covered: a folder swapped
// out and back within the open (A, B, A) passes with A's root while the engine may hold B's
// files (a note still goes to A, the folder at the path at both looks). A create may make the
// folder: one that did not exist before is trusted as it is after.
import { lstat, realpath } from "node:fs/promises";
import { finError } from "./errors.ts";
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

interface Opened {
  readonly projectId: string;
  close(): Promise<unknown>;
}

const same = (a: TrustedRoot | undefined, b: TrustedRoot | undefined): boolean =>
  a !== undefined && b !== undefined && a.real === b.real && sameFile(a, b);

/** The folder holds another project than the one checked (a swap between check and open). */
export const changed = (dir: string, projectId: string) =>
  finError("PROJECT_NOT_FOUND", `the folder ${dir} no longer holds project ${projectId}`, { dir, projectId, reason: "changed" }, "open the project by its folder again");

/** The folder was replaced (or removed) while its project opened. */
const replacedWhileOpening = (dir: string, projectId: string) =>
  finError("PROJECT_NOT_FOUND", `the folder ${dir} was replaced while project ${projectId} opened`, { dir, projectId, reason: "changed" }, "open the project by its folder again");

/**
 * `open()`'s engine and the root it opened at `dir` (see the header). `made`: `open` may create
 * the folder. `opened`: tests only, runs between the open and the second look.
 */
export async function openTrusted<E extends Opened>(
  dir: string,
  open: () => Promise<E>,
  made: boolean,
  opened?: (dir: string) => Promise<void>,
): Promise<{ engine: E; root: TrustedRoot }> {
  const before = await trustRoot(dir);
  const engine = await open();
  try {
    await opened?.(dir);
    const after = await trustRoot(dir);
    if (after !== undefined && (same(before, after) || (made && before === undefined))) return { engine, root: after };
  } catch (e) {
    await engine.close().catch(() => undefined);
    throw e;
  }
  await engine.close().catch(() => undefined);
  throw replacedWhileOpening(dir, engine.projectId);
}
