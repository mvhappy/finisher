// Types of `ingest-test-hooks.js` (`@finisher/fin-node/ingest-test-hooks`, test builds only).

/**
 * While `closed`, each ingest push's task waits on the pool (at most 10 s) with its reservation
 * held, before it touches its chunk. Throws unless the binary was built with the `test-hooks`
 * feature (`build:test`).
 */
export declare function ingestPushGateForTest(closed: boolean): void;
