// The server lock and files and folders private to this user (5A Task 9), split from
// `index.js`, which re-exports this file; types in `private-fs.d.ts`.
import { native, sync } from "./native.js";

/**
 * Kernel-held exclusive lock (flock / LockFileEx) on `path`; throws `SERVER_RUNNING` if held.
 * Keep the returned `ServerLock` until shutdown, then call `release()`.
 */
export function lockExclusive(path) {
  return sync(() => native.lockExclusive(path));
}

/** Windows: owner and DACL private to this user; elsewhere `{ ok: true }`. */
export function checkPrivateDir(path) {
  const r = sync(() => native.checkPrivateDir(path));
  return { ok: r.ok, ...(r.owner == null ? {} : { owner: r.owner }), problems: r.problems };
}

/** Creates `path` private to this user (protected owner-only DACL on Windows, 0700 elsewhere). */
export function makePrivateDir(path) {
  sync(() => native.makePrivateDir(path));
}

/** A new file private to this user, checked before anything is written (5A Task 9, review M2). */
class PrivateFile {
  #native;
  constructor(n) {
    this.#native = n;
  }
  get path() {
    return this.#native.path;
  }
  commit(text) {
    sync(() => this.#native.commit(text));
  }
  discard() {
    this.#native.discard();
  }
}

/** Creates `path` new and private to this user; see `private-fs.d.ts`. */
export function createPrivateFile(path) {
  return new PrivateFile(sync(() => native.createPrivateFile(path)));
}
