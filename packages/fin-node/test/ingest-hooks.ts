// The remote-ingest test hooks of a `test-hooks` build (`build:test`). They live under `test/`, so
// the package neither exports nor ships them; tests import this file by relative path.
// @ts-expect-error: the loader module is internal and untyped; the hooks are optional natives.
import { native } from "../native.js";

const hooks = native as { ingestPushGateForTest?: (closed: boolean) => void };

/**
 * While `closed`, each ingest push's task waits on the pool (at most 10 s) with its reservation
 * held, before it touches its chunk. Throws unless the binary was built with `test-hooks`.
 */
export function ingestPushGateForTest(closed: boolean): void {
  if (!hooks.ingestPushGateForTest) throw new Error("fin-node was built without the test-hooks feature");
  hooks.ingestPushGateForTest(closed);
}
