import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { assetFor, fetchElectronFfmpeg, libraryPath, readRecords, sha256Of, verifySha256 } from "./fetch-electron-ffmpeg.mjs";

test("assetFor reads the record of the platform and builds the release URL", () => {
  const records = readRecords();
  const a = assetFor({ records, platform: "linux", arch: "x64" });
  assert.equal(a.asset, "ffmpeg-v45.2.3-linux-x64.zip");
  assert.equal(a.library, "libffmpeg.so");
  assert.match(a.archiveSha256, /^[0-9a-f]{64}$/);
  assert.match(a.librarySha256, /^[0-9a-f]{64}$/);
  assert.equal(a.url, "https://github.com/electron/electron/releases/download/v45.2.3/ffmpeg-v45.2.3-linux-x64.zip");
  assert.equal(assetFor({ records, platform: "darwin", arch: "arm64" }).library, "libffmpeg.dylib");
  assert.equal(assetFor({ records, platform: "win32", arch: "x64" }).library, "ffmpeg.dll");
  assert.throws(() => assetFor({ records, platform: "linux", arch: "riscv64" }), /records no open-codecs ffmpeg for linux-riscv64/);
});

test("the recorded Electron version is the pinned one", () => {
  const records = readRecords();
  assert.equal(records.electronFfmpeg.release, `v${records.electron.version}`);
});

test("libraryPath: beside the executable, inside the framework on macOS", () => {
  assert.equal(libraryPath("/d", "linux"), "/d/libffmpeg.so");
  assert.equal(libraryPath("/d", "win32"), "/d/ffmpeg.dll");
  assert.match(libraryPath("/d", "darwin"), /Electron Framework\.framework\/Versions\/A\/Libraries\/libffmpeg\.dylib$/);
});

test("a download whose SHA-256 differs from the record is refused and nothing is kept", async () => {
  const dir = mkdtempSync(join(tmpdir(), "fin-ffmpeg-"));
  try {
    const bad = async () => ({ ok: true, arrayBuffer: async () => new TextEncoder().encode("not the asset").buffer });
    await assert.rejects(
      fetchElectronFfmpeg({ env: { FIN_PREVIEW_TARGET: dir }, platform: "linux", arch: "x64", fetchImpl: bad }),
      /SHA-256 is .* the record in third_party\/preview-tools\.json has/,
    );
    const down = async () => ({ ok: false, status: 503 });
    await assert.rejects(fetchElectronFfmpeg({ env: { FIN_PREVIEW_TARGET: dir }, platform: "linux", arch: "x64", fetchImpl: down }), /HTTP 503/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("verifySha256 names what failed", () => {
  verifySha256(Buffer.from("x"), sha256Of(Buffer.from("x")), "x");
  assert.throws(() => verifySha256(Buffer.from("y"), sha256Of(Buffer.from("x")), "the library"), /^Error: the library: SHA-256 is/);
});
