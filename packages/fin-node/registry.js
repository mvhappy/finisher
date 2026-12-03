// The plugin store and registries class of the binding (8A Tasks 8, 9a and 9b), and the offline
// manifest check (crates/fin-node/src/registry).
import { call, native, toFinError } from "./native.js";

/** The plugin store and registries of a server. */
export class Registry {
  #native;

  constructor(nativeRegistry) {
    if (!(nativeRegistry instanceof native.Registry)) throw new TypeError("use Registry.open");
    this.#native = nativeRegistry;
  }

  static open(serverData) {
    try {
      return new Registry(native.Registry.open(serverData));
    } catch (e) {
      throw toFinError(e);
    }
  }

  plan(reqJson) {
    return call(this.#native.plan(reqJson));
  }

  commit(planId, digest, acceptJson, checksJson) {
    return call(this.#native.commit(planId, digest, acceptJson ?? null, checksJson ?? null));
  }

  stagedPlan(planId) {
    return call(this.#native.stagedPlan(planId));
  }

  discardPlan(planId) {
    return call(this.#native.discardPlan(planId));
  }

  revocations(id, installedJson) {
    return call(this.#native.revocations(id, installedJson));
  }

  removeTree(id, version, treeHash, dir, purgeData) {
    return call(this.#native.removeTree(id, version, treeHash, dir, purgeData === true));
  }

  sweep() {
    return call(this.#native.sweep());
  }

  pluginDataExists(id) {
    return call(this.#native.pluginDataExists(id));
  }

  installedDirs() {
    return call(this.#native.installedDirs());
  }

  packContent(dir) {
    return call(this.#native.packContent(dir));
  }

  packStyle(dir, name) {
    return call(this.#native.packStyle(dir, name));
  }

  packTemplates(dir) {
    return call(this.#native.packTemplates(dir));
  }

  packTemplate(dir, name) {
    return call(this.#native.packTemplate(dir, name));
  }

  uiSelection(requestJson) {
    return call(this.#native.uiSelection(requestJson));
  }

  static parseContentRef(text) {
    try {
      return native.Registry.parseContentRef(text);
    } catch (e) {
      throw toFinError(e);
    }
  }

  /** A caption style file's bytes as an installed pack's style is served (8I Task 7). */
  static canonicalStyle(bytes) {
    try {
      return native.Registry.canonicalStyle(bytes);
    } catch (e) {
      throw toFinError(e);
    }
  }

  /** A format template file's bytes as an installed pack's template is served (8I Task 7). */
  static canonicalTemplate(bytes) {
    try {
      return native.Registry.canonicalTemplate(bytes);
    } catch (e) {
      throw toFinError(e);
    }
  }

  bundledList() {
    try {
      return this.#native.bundledList();
    } catch (e) {
      throw toFinError(e);
    }
  }

  permissionDiff(oldJson, newJson) {
    try {
      return this.#native.permissionDiff(oldJson, newJson);
    } catch (e) {
      throw toFinError(e);
    }
  }

  permissionsDigest(permsJson) {
    try {
      return this.#native.permissionsDigest(permsJson);
    } catch (e) {
      throw toFinError(e);
    }
  }

  bundledExecutables() {
    try {
      return this.#native.bundledExecutables();
    } catch (e) {
      throw toFinError(e);
    }
  }

  bundledVerify(root) {
    return call(this.#native.bundledVerify(root));
  }

  setBundledForTest(listJson) {
    if (typeof this.#native.setBundledForTest !== "function") throw new Error("setBundledForTest needs a test-hooks build");
    this.#native.setBundledForTest(listJson ?? null);
  }

  registryList() {
    return call(this.#native.registryList());
  }

  registryStatus(id) {
    return call(this.#native.registryStatus(id));
  }

  registryAdd(cfgJson, rootJson) {
    return call(this.#native.registryAdd(cfgJson, rootJson));
  }

  registryRemove(id) {
    return call(this.#native.registryRemove(id));
  }

  registryForget(rootSha256) {
    return call(this.#native.registryForget(rootSha256));
  }

  registryRefresh(id, byHuman) {
    return call(this.#native.registryRefresh(id, byHuman === true));
  }

  search(queryJson) {
    return call(this.#native.search(queryJson));
  }

  info(id) {
    return call(this.#native.info(id));
  }
}

export function validateManifest(dir, source, serverData) {
  return call(native.validateManifest(dir, source ?? null, serverData ?? null));
}
