// The native test hooks (`test-hooks` builds only), split from `index.js`, which re-exports
// this file.
import { native, toFinError } from "./native.js";

/** A native test hook whose errors are `FinError`s. */
const typedHook = (f) => (...args) => {
  try {
    return f(...args);
  } catch (e) {
    throw toFinError(e);
  }
};

/** @internal Present only in binaries built with the `test-hooks` feature (`build:test`). */
export const testHooks = native.writeFixtureMp4ForTest
  ? {
      testFont: typedHook((name) => native.testFontForTest(name)),
      measure: typedHook((serverData, requestJson) => native.measureForTest(serverData, requestJson)),
      writeFixtureMp4: typedHook((path, { seconds = 2, fps = 25, audio = true, sampleRate = 48000 } = {}) => {
        native.writeFixtureMp4ForTest(path, seconds, fps, audio, sampleRate);
      }),
      writeExportFixture: typedHook((path, frames) => JSON.parse(native.writeExportFixtureForTest(path, frames))),
      writeFixture: typedHook((kind, path) => {
        native.writeFixtureForTest(kind, path);
      }),
      heldPaths: typedHook((pid) => native.heldPathsForTest(pid)),
      libraryProbeHang: (root, hang) => native.libraryProbeHangForTest(root, hang),
      libraryProbeStarted: (root) => native.libraryProbeStartedForTest(root),
      packPlugin: typedHook((src, out) => native.packPluginForTest(src, out)),
      buildRegistry: typedHook((dir, keysDir, specJson) => native.buildRegistryForTest(dir, keysDir, specJson)),
      treeHash: typedHook((dir) => native.treeHashForTest(dir)),
      commitThrottle: (bytesPerSecond) => native.commitThrottleForTest(bytesPerSecond),
      commitFail: (errno) => native.commitFailForTest(errno),
      commitAbandon: (on) => native.commitAbandonForTest(on),
      commitNoLinks: (on) => native.commitNoLinksForTest(on),
      matteSweepFloor: (seconds) => native.matteSweepFloorForTest(seconds),
      publishToRegistry: typedHook((dir, keysDir, specJson) => {
        native.publishToRegistryForTest(dir, keysDir, specJson);
      }),
    }
  : undefined;
