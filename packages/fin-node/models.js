// The model store (8C Task 13) over crates/fin-node/src/models: downloads, the hash and the
// identity checks run on native threads; statuses cross as JSON and are parsed here, except a
// `ready` status's `verified` identities, which stay text (their integers can exceed 2^53).
import { call, native, sync } from "./native.js";

const json = async (p) => JSON.parse(await call(p));

export class ModelStore {
  #native;

  /** @internal Use `ModelStore.open`. */
  constructor(nativeStore) {
    if (!(nativeStore instanceof native.ModelStore)) throw new TypeError("use ModelStore.open");
    this.#native = nativeStore;
  }

  static open(root, options) {
    return new ModelStore(sync(() => native.ModelStore.open(root, options === undefined ? null : JSON.stringify(options))));
  }

  /** A manifest `ModelRef` of `plugin` from `source` as the spec the other calls take. */
  static specOf(modelRef, plugin, source) {
    return JSON.parse(sync(() => native.ModelStore.specOf(JSON.stringify(modelRef), plugin, source)));
  }

  onEvent(callback) {
    this.#native.onEvent((text) => callback(JSON.parse(text)));
  }

  fetch(spec) {
    return json(this.#native.fetch(JSON.stringify(spec)));
  }

  reverify(spec, verified) {
    return json(this.#native.reverify(JSON.stringify(spec), verified ?? null));
  }

  afterJob(spec, verified) {
    sync(() => this.#native.afterJob(JSON.stringify(spec), verified));
  }

  partialBytes(sha256) {
    return sync(() => this.#native.partialBytes(sha256));
  }

  cancel(sha256) {
    return sync(() => this.#native.cancel(sha256));
  }

  remove(sha256) {
    sync(() => this.#native.remove(sha256));
  }

  status() {
    return JSON.parse(sync(() => this.#native.status()));
  }

  grants(shas) {
    return JSON.parse(sync(() => this.#native.grants([...shas])));
  }

  paths(spec) {
    return JSON.parse(sync(() => this.#native.paths(JSON.stringify(spec))));
  }

  modelJson(sha256) {
    const text = sync(() => this.#native.modelJson(sha256));
    return text == null ? null : JSON.parse(text);
  }
}
