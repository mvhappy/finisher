// One project's op log (crates/fin-node/src/engine.rs and the modules it calls; types in `engine.d.ts`).
import { call, native, sync, toFinError } from "./native.js";

const HISTORY_CALLS = ["branchCreate", "branchSet", "undo", "redo", "checkpoint", "merge", "cherryPick", "revert", "drop", "dropMany", "recover"];

export class Engine {
  #native;

  /** @internal Use `Engine.create` or `Engine.open`. */
  constructor(nativeEngine) {
    if (!(nativeEngine instanceof native.Engine)) throw new TypeError("use Engine.create or Engine.open");
    this.#native = nativeEngine;
  }

  // The branch and history writes: `(reqJson, metaJson?)`, each the native call of its name
  // (engine.d.ts documents them one by one).
  static {
    // Defined like class methods: non-enumerable, and named so stack traces show the call.
    for (const name of HISTORY_CALLS) {
      const method = function (reqJson, metaJson) {
        return call(this.#native[name](reqJson, metaJson ?? null));
      };
      Object.defineProperty(method, "name", { value: name });
      Object.defineProperty(Engine.prototype, name, { value: method, writable: true, configurable: true, enumerable: false });
    }
  }

  static async create(serverData, projectDir, name, rate, options = {}) {
    return new Engine(await call(native.Engine.create(serverData, projectDir, name, rate, options.idemKey ?? null)));
  }

  static async open(serverData, projectDir, options = {}) {
    return new Engine(await call(native.Engine.open(serverData, projectDir, options.relocate === true, options.expectId ?? null)));
  }

  get projectId() {
    return this.#native.projectId;
  }

  head(branch) {
    return call(this.#native.head(branch));
  }

  commit(txJson, generationJson, metaJson) {
    return call(this.#native.commit(txJson, generationJson ?? null, metaJson ?? null));
  }

  planCommit(txJson, generationJson, metaJson) {
    return call(this.#native.planCommit(txJson, generationJson ?? null, metaJson ?? null));
  }

  snapshot(branch) {
    return call(this.#native.snapshot(branch));
  }

  snapshotAt(branch, rev) {
    return call(this.#native.snapshotAt(branch, rev));
  }

  opsSince(branch, rev) {
    return call(this.#native.opsSince(branch, rev));
  }

  opsSinceAt(branch, rev, limit) {
    return call(this.#native.opsSinceAt(branch, rev, limit ?? null));
  }
  patchesPageAt(branch, after, limit, maxBytes) { return call(this.#native.patchesPageAt(branch, after, limit ?? null, maxBytes ?? null)); }

  status() {
    return call(this.#native.status());
  }

  statusAt() {
    return call(this.#native.statusAt());
  }

  txGet(txId) {
    return call(this.#native.txGet(txId));
  }

  log(branch, before, limit) {
    return call(this.#native.log(branch, before ?? null, limit));
  }

  logOfAsset(branch, asset, before, limit) {
    return call(this.#native.logOfAsset(branch, asset, before ?? null, limit));
  }

  acknowledgeRewind(branch, generation, metaJson) {
    return call(this.#native.acknowledgeRewind(branch, generation, metaJson));
  }

  acknowledgeSalvage(copy, metaJson) {
    return call(this.#native.acknowledgeSalvage(copy, metaJson));
  }

  branches(all) {
    return call(this.#native.branches(all === true));
  }

  resolveBranch(name) {
    return call(this.#native.resolveBranch(name));
  }

  reviewPlan(reqJson) {
    return call(this.#native.reviewPlan(reqJson));
  }

  branchSeen(branch, from, upTo, reader) {
    return call(this.#native.branchSeen(branch, from, upTo, reader));
  }

  takeover(confirm, branch) {
    return call(this.#native.takeover(confirm, branch));
  }

  verify() {
    return call(this.#native.verify());
  }

  sweepMattes(minAgeS) {
    return call(this.#native.sweepMattes(minAgeS));
  }

  placeMatte(from, assets) {
    return call(this.#native.placeMatte(from, assets));
  }

  rebuild() {
    return call(this.#native.rebuild());
  }

  compact() {
    return call(this.#native.compact());
  }

  onEvent(cb) {
    if (typeof cb !== "function") throw new TypeError("onEvent needs a function");
    // A throw here would reach the threadsafe-function trampoline and become an
    // uncaughtException; it is reported as a process warning instead.
    this.#native.onEvent((json, seq) => {
      try {
        cb(json, seq);
      } catch (e) {
        const err = e instanceof Error ? e : new Error(String(e));
        process.emitWarning(`an Engine.onEvent callback threw: ${err.message}`, {
          code: "FIN_NODE_EVENT_CALLBACK",
          detail: err.stack ?? err.message,
        });
      }
    });
  }

  evalFrame(branch, timeline, at, rev) {
    return call(this.#native.evalFrame(branch, timeline ?? null, at, rev ?? null));
  }

  evalAudio(branch, timeline, from, to, rev) {
    return call(this.#native.evalAudio(branch, timeline ?? null, from, to, rev ?? null));
  }

  fontsPlan(branch, opsJson, schemaVersion, minSchemaVersion) {
    return call(this.#native.fontsPlan(branch, opsJson, schemaVersion ?? null, minSchemaVersion ?? null));
  }

  // Arch D40: each call that reads originals takes the `Roots` JSON first (`media-jobs.d.ts`).
  prepareMediaJob(roots, branch, timeline, at, inputDir, options) {
    return call(this.#native.prepareMediaJob(roots, branch, timeline, at, inputDir, options ?? null));
  }

  prepareAssetJob(roots, branch, asset, inputDir) {
    return call(this.#native.prepareAssetJob(roots, branch, asset, inputDir));
  }

  matteSource(roots, branch, source) {
    return call(this.#native.matteSource(roots, branch, source));
  }

  prepareMatteJob(roots, branch, paramsJson, stagedDir, inputDir) {
    return call(this.#native.prepareMatteJob(roots, branch, paramsJson, stagedDir, inputDir));
  }

  prepareListenJob(roots, branch, timeline, from, to, inputDir, paramsJson, rev) {
    return call(this.#native.prepareListenJob(roots, branch, timeline, from, to, inputDir, paramsJson ?? null, rev ?? null));
  }

  renderFacts(roots, branch, timeline, from, to, options) {
    return call(this.#native.renderFacts(roots, branch, timeline, from ?? null, to ?? null, options ?? null));
  }

  prepareRenderJob(roots, branch, rev, timeline, from, to, inputDir, options) {
    return call(this.#native.prepareRenderJob(roots, branch, rev, timeline, from, to, inputDir, { fontCache: options.fontCache ?? undefined, paramsJson: options.paramsJson, capsJson: options.capsJson ?? undefined, hardware: options.hardware ?? undefined }));
  }

  /** Where the project's font assets' locations lead (`media-jobs.d.ts`). */
  setRoots(roots) {
    return call(this.#native.setRoots(roots));
  }

  setCollect(collect, metaJson) {
    return call(this.#native.setCollect(collect, metaJson));
  }

  bind(branch) {
    return call(this.#native.bind(branch));
  }

  async close() {
    await call(this.#native.close());
  }

  #hook(name) {
    if (!this.#native[name]) throw new Error("fin-node was built without the test-hooks feature");
    return this.#native[name].bind(this.#native);
  }

  /** @internal Test builds only: panics inside the native store call. */
  panicForTest() {
    return call(this.#hook("panicForTest")());
  }

  /** @internal Test builds only: the next maintenance tick panics. */
  panicNextTickForTest() {
    this.#hook("panicNextTickForTest")();
  }

  /** @internal Test builds only: the next long call keeps the store `ms` longer. */
  delayNextLongCallForTest(ms) {
    this.#hook("delayNextLongCallForTest")(ms);
  }

  /** @internal Test builds only: the next long call keeps the store until `releaseLongCallForTest` (#986). */
  holdNextLongCallForTest() {
    this.#hook("holdNextLongCallForTest")();
  }

  /** @internal Test builds only: whether a long call is held now by `holdNextLongCallForTest`. */
  longCallHeldForTest() {
    return this.#hook("longCallHeldForTest")();
  }

  /** @internal Test builds only: lets the held long call go on. */
  releaseLongCallForTest() {
    this.#hook("releaseLongCallForTest")();
  }

  /** @internal Test builds only: automatic work starts once the engine has been quiet for `ms` (30 s otherwise). */
  setAutoIdleForTest(ms) {
    this.#hook("setAutoIdleForTest")(ms);
  }

  /** @internal Test builds only: each automatic backup waits `ms` between its copy and its checks. */
  pauseAutoBackupForTest(ms) {
    this.#hook("pauseAutoBackupForTest")(ms);
  }

  /** @internal Test builds only: whether an automatic backup is running. */
  autoBackupRunningForTest() {
    return this.#hook("autoBackupRunningForTest")();
  }

  /** @internal Test builds only: each in-session seed rebuild waits `ms` once built, before its swap. */
  pauseAutoSeedRebuildForTest(ms) {
    this.#hook("pauseAutoSeedRebuildForTest")(ms);
  }

  /** @internal Test builds only: whether an in-session seed rebuild is running. */
  autoSeedRebuildRunningForTest() {
    return this.#hook("autoSeedRebuildRunningForTest")();
  }

  /** @internal Test builds only: what the last long call or close that stopped a running seed rebuild found it had done. */
  autoSeedRebuildStopForTest() {
    return this.#hook("autoSeedRebuildStopForTest")();
  }

  /** @internal Test builds only: the next in-session seed rebuild's reconnect after its swap fails (#762). */
  failNextSeedRebuildReconnectForTest() {
    this.#hook("failNextSeedRebuildReconnectForTest")();
  }

  /** @internal Test builds only: the next reap of a running automatic backup waits, holding its slot, until a long call has the store and the backup has finished. */
  holdNextBackupReapForTest() {
    this.#hook("holdNextBackupReapForTest")();
  }

  /** @internal Test builds only: the automatic backups started, and the outcomes told to the store. */
  autoBackupCountsForTest() {
    return this.#hook("autoBackupCountsForTest")();
  }

  /** @internal Test builds only: where a reap armed by `holdNextBackupReapForTest` is. */
  backupReapHoldForTest() {
    return this.#hook("backupReapHoldForTest")();
  }

  /** @internal Test builds only: emits a synthetic `rewound` event. */
  emitRewoundForTest(branch, fromRev) {
    this.#hook("emitRewoundForTest")(branch, fromRev);
  }

  /** @internal Test builds only: records a rewind of branch id `branch` from `fromRev` in the store (no event); the new generation's `n`. */
  recordRewindForTest(branch, fromRev) {
    return this.#hook("recordRewindForTest")(branch, fromRev);
  }

  /** @internal Test builds only: whether the maintenance thread runs. */
  maintenanceRunningForTest() {
    return this.#hook("maintenanceRunningForTest")();
  }

  /** @internal Test builds only: the next tick stops (`hang…`) or panics (`panic…`) in its folder I/O at a `TickPoint`. */
  hangNextTickForTest(point) {
    sync(() => this.#hook("hangNextTickForTest")(point));
  }
  panicNextTickIoForTest(point) {
    sync(() => this.#hook("panicNextTickIoForTest")(point));
  }

  /** @internal Test builds only: the grace period between compaction's phases is `ms`. */
  setCompactionGraceForTest(ms) {
    sync(() => this.#hook("setCompactionGraceForTest")(ms));
  }

  /** @internal Test builds only: whether a tick is stopped at the armed point. */
  tickHungForTest() {
    return this.#hook("tickHungForTest")();
  }

  /** @internal Test builds only: lets the stopped tick go on. */
  releaseTickForTest() {
    this.#hook("releaseTickForTest")();
  }

  /** @internal Test builds only: the next write's folder phase stops at `step` until `releaseWritePhaseForTest`. */
  holdNextWritePhaseForTest(step) {
    this.#hook("holdNextWritePhaseForTest")(step);
  }

  /** @internal Test builds only: whether the held write phase has reached its step. */
  writePhaseHeldForTest() {
    return this.#hook("writePhaseHeldForTest")();
  }

  /** @internal Test builds only: lets the held write phase go on. */
  releaseWritePhaseForTest() {
    this.#hook("releaseWritePhaseForTest")();
  }

  /** @internal Test builds only: maintenance ticks run so far. */
  ticksForTest() {
    return this.#hook("ticksForTest")();
  }

  /** @internal Test builds only: lets go of branch `branch`'s lease now. */
  releaseLeaseForTest(branch) {
    this.#hook("releaseLeaseForTest")(branch);
  }

  /** @internal Test builds only: the bindings alive on `branch` now. */
  bindingsForTest(branch) {
    return sync(() => this.#hook("bindingsForTest")(branch));
  }

  /** @internal Test builds only: forces two font status refreshes to interleave around a commit of `txJson`. */
  fontPublishRaceForTest(txJson) {
    try {
      this.#hook("fontPublishRaceForTest")(txJson);
    } catch (e) {
      throw toFinError(e);
    }
  }
}
