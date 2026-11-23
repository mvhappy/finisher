// One helper for the codex-o probe files' links (Windows PC runs at b38127f5 and 6f646852): a file
// symlink this host may not make (Windows without the symlink privilege, `EPERM`) skips the running
// test with a visible note, before the guard is asked; a directory link is a junction on Windows,
// which needs no privilege. Importing this module registers the `beforeEach` that tracks the test.
import { mkdirSync, symlinkSync } from "node:fs";
import { dirname } from "node:path";
import { beforeEach, type TestContext } from "vitest";

let current: TestContext | undefined;
beforeEach((ctx) => {
  current = ctx;
});

/** The note a skipped case carries (`--reporter=verbose` shows it). */
export const NO_SYMLINK_PRIVILEGE = "no file symlink privilege on this host (EPERM); the guard was not asked";
/** The general note: the case needs a file symlink this host may not make. */
export const NO_FILE_SYMLINK = "no file symlink privilege on this host (EPERM)";

/** The `symlinkSync` type of a directory link: a junction on Windows, which needs no privilege (the target must be absolute). */
export const DIR_LINK = process.platform === "win32" ? "junction" : "dir";

/** Links `at` to `target` (a junction for a Windows directory link), or skips the test where the host may not. */
export function linkOrSkip(target: string, at: string, dir = false): void {
  mkdirSync(dirname(at), { recursive: true });
  symlinkOrSkip(target, at, dir, NO_SYMLINK_PRIVILEGE);
}

/** As `linkOrSkip` without creating the parent, and with the skip note the caller chooses. */
export function symlinkOrSkip(target: string, at: string, dir: boolean, note: string = NO_FILE_SYMLINK): void {
  try {
    symlinkSync(target, at, dir ? (process.platform === "win32" ? "junction" : "dir") : "file");
  } catch (e) {
    if (process.platform === "win32" && !dir && (e as NodeJS.ErrnoException).code === "EPERM" && current !== undefined) current.skip(note);
    throw e;
  }
}

/** A file symlink at `at`, or `false` where the host may not make one (Windows without the privilege, `EPERM`): for a case that checks more than the link. */
export function tryFileLink(target: string, at: string): boolean {
  try {
    symlinkSync(target, at, "file");
    return true;
  } catch (e) {
    if (process.platform === "win32" && (e as NodeJS.ErrnoException).code === "EPERM") return false;
    throw e;
  }
}
