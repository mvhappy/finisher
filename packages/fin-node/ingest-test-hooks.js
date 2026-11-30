// The remote-ingest test hooks of a `test-hooks` build (`build:test`), at the subpath
// `@finisher/fin-node/ingest-test-hooks`: never re-exported by `index.js`, so the package root
// carries none of them. Types in `ingest-test-hooks.d.ts`; each throws in a plain build.
import { native } from "./native.js";

/** While closed, a push's task waits before it touches its chunk; see `ingest-test-hooks.d.ts`. */
export function ingestPushGateForTest(closed) {
  if (!native.ingestPushGateForTest) throw new Error("fin-node was built without the test-hooks feature");
  native.ingestPushGateForTest(closed);
}
