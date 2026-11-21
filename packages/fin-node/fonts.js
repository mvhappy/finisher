// The server's font manager (`FontManager` in `index.d.ts`), split from `index.js`, which
// re-exports this file.
import { call, native, toFinError } from "./native.js";

/** The font manager of a server data folder (shared with the engines opened on it). */
export class FontManager {
  #native;

  constructor(nativeManager) {
    if (!(nativeManager instanceof native.FontManager)) throw new TypeError("use FontManager.open");
    this.#native = nativeManager;
  }

  static open(serverData) {
    try {
      return new FontManager(native.FontManager.open(serverData));
    } catch (e) {
      throw toFinError(e);
    }
  }

  get autoFetch() {
    return this.#native.autoFetch;
  }

  setAutoFetch(on) {
    this.#native.setAutoFetch(on === true);
  }

  /** `[{id, catalogs: [text]}]` JSON → `{rejected: [{id, code, message, details}]}` JSON. */
  setExtraCatalogs(packsJson) {
    try {
      return this.#native.setExtraCatalogs(packsJson);
    } catch (e) {
      throw toFinError(e);
    }
  }

  catalog() {
    try {
      return this.#native.catalog();
    } catch (e) {
      throw toFinError(e);
    }
  }

  status() {
    return call(this.#native.status());
  }

  fetch(reqJson) {
    let promise;
    try {
      promise = this.#native.fetch(reqJson);
    } catch (e) {
      return Promise.reject(toFinError(e));
    }
    return call(promise);
  }
}
