// The diagnostics journal and its helpers (`journal.d.ts`), split from `index.js`, which
// re-exports this file.
import { call, native, sync } from "./native.js";

// Declared in `journal.d.ts` beside the journal; their wrappers live in `events.js`.
export { kindNames, kindVersion, validatePrivacy } from "./events.js";

/** The diagnostics journal of a server data folder (the engines opened on it record into it). */
export class Journal {
  #native;

  /** @internal Use `Journal.open`. */
  constructor(nativeJournal) {
    if (!(nativeJournal instanceof native.Journal)) throw new TypeError("use Journal.open");
    this.#native = nativeJournal;
  }

  static open(serverData, privacyJson, hostname, testOptions) {
    const test = testOptions === undefined ? null : JSON.stringify(testOptions);
    return new Journal(sync(() => native.Journal.open(serverData, privacyJson ?? null, hostname, test)));
  }

  /** The agent-trace store of the folder (`<serverData>/agent-traces`); open `Journal.open` first. */
  static openTraces(serverData, privacyJson, hostname, testOptions) {
    const test = testOptions === undefined ? null : JSON.stringify(testOptions);
    return new Journal(sync(() => native.Journal.openTraces(serverData, privacyJson ?? null, hostname, test)));
  }

  get openWarning() {
    return this.#native.openWarning ?? undefined;
  }

  get training() {
    return this.#native.training;
  }

  recordsProject(projectId) {
    return sync(() => this.#native.recordsProject(projectId));
  }

  attachBlob(bytes, mediaType) {
    const body = sync(() => this.#native.attachBlob(Buffer.from(bytes.buffer, bytes.byteOffset, bytes.byteLength), mediaType));
    return body === null || body === undefined ? undefined : JSON.parse(body);
  }

  get session() {
    return this.#native.session ?? undefined;
  }

  get enabled() {
    return this.#native.enabled;
  }

  applySettings(privacyJson) {
    return sync(() => this.#native.applySettings(privacyJson ?? null)) ?? undefined;
  }

  consent() {
    return sync(() => this.#native.consent());
  }

  startSession(startJson, timeoutMs = 100) {
    return sync(() => this.#native.startSession(startJson, timeoutMs));
  }

  async endSession(uptimeS) {
    return JSON.parse(await call(sync(() => this.#native.endSession(uptimeS))));
  }

  record(kind, kv, ctxJson, payloadJson, source, session) {
    sync(() => this.#native.record(kind, kv, ctxJson ?? null, payloadJson, source, session ?? null));
  }

  recordSync(kind, kv, ctxJson, payloadJson, source, timeoutMs) {
    return sync(() => this.#native.recordSync(kind, kv, ctxJson ?? null, payloadJson, source, timeoutMs));
  }

  recordPlugin(kind, kv, pluginId, payloadJson, exitCause) { sync(() => this.#native.recordPlugin(kind, kv, pluginId, payloadJson, exitCause)); }

  recordAnalysis(kind, kv, pluginId, payloadJson) { sync(() => this.#native.recordAnalysis(kind, kv, pluginId, payloadJson)); }

  observe(metric, key, micros, code) {
    this.#native.observe(metric, key, micros, code ?? null);
  }

  async status() {
    return call(sync(() => this.#native.status()));
  }

  statusNow() {
    return sync(() => this.#native.statusNow());
  }

  async export(filterJson, cursor, limit, asUpload, redact) {
    return call(sync(() => this.#native.export(filterJson, cursor ?? null, limit, asUpload ?? null, redact === true)));
  }

  async purge(selectorJson) {
    return call(sync(() => this.#native.purge(selectorJson)));
  }

  setProjectPolicy(projectId, policy) {
    sync(() => this.#native.setProjectPolicy(projectId, policy ?? null));
  }

  projectPolicies() {
    return sync(() => this.#native.projectPolicies());
  }

  async close() {
    await call(this.#native.close());
  }

  #hook(name) {
    if (!this.#native[name]) throw new Error("fin-node was built without the test-hooks feature");
    return this.#native[name].bind(this.#native);
  }

  /** @internal Test builds only. */
  panicOnThreadForTest(thread) {
    return this.#hook("panicOnThreadForTest")(thread);
  }

  /** @internal Test builds only. */
  panicWriterForTest() {
    this.#hook("panicWriterForTest")();
  }

  /** @internal Test builds only. */
  idRefForTest(raw) {
    return this.#hook("idRefForTest")(raw) ?? undefined;
  }

  /** @internal Test builds only. */
  pauseWriterForTest() {
    return this.#hook("pauseWriterForTest")();
  }

  /** @internal Test builds only. */
  resumeWriterForTest() {
    this.#hook("resumeWriterForTest")();
  }

  /** @internal Test builds only. */
  internalErrorForTest(call, error) {
    this.#hook("internalErrorForTest")(call, error);
  }

  /** @internal Test builds only. */
  previousHookCallsForTest() {
    return this.#hook("previousHookCallsForTest")();
  }
}

/** fin-core's `RPC_METHODS`: the keys `rpc.stats` accepts (`other` for the rest). */
export function rpcMethods() {
  return native.rpcMethods();
}

/** The BLAKE3 of `data`, 64 lower-case hex digits (the `blake3` crate). */
export function blake3Hex(data) {
  return native.blake3Hex(data);
}

/** The BLAKE3 of `data` keyed with a 32-byte `key`, 64 lower-case hex digits. */
export function blake3KeyedHex(key, data) {
  return sync(() => native.blake3KeyedHex(key, data));
}
