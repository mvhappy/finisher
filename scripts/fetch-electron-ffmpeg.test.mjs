import assert from "node:assert/strict";
import { lstatSync, mkdirSync, mkdtempSync, readFileSync, readlinkSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, sep } from "node:path";
import { test } from "node:test";
import { assetFor, copyDist, distOf, fetchElectronFfmpeg, libraryPath, loadedFfmpegPath, readRecords, windowsModulePaths, sha256Of, verifySha256 } from "./fetch-electron-ffmpeg.mjs";
import { NO_LINKS } from "./gate-helpers.mjs";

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
  // Joined with the host's separator: `dist` is a host path (#689).
  assert.equal(libraryPath("/d", "linux"), join("/d", "libffmpeg.so"));
  assert.equal(libraryPath("/d", "win32"), join("/d", "ffmpeg.dll"));
  assert.ok(libraryPath("/d", "darwin").endsWith(join("Electron Framework.framework", "Versions", "A", "Libraries", "libffmpeg.dylib")));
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

test("distOf: the folder of the executable, on macOS the folder holding Electron.app", () => {
  assert.equal(distOf("/d/electron", "linux"), "/d");
  assert.equal(distOf("/d/electron.exe", "win32"), "/d");
  assert.equal(distOf("/d/Electron.app/Contents/MacOS/Electron", "darwin"), "/d");
});

test("copyDist keeps relative symbolic links relative (a framework's Versions/Current)", { skip: NO_LINKS }, () => {
  const dir = mkdtempSync(join(tmpdir(), "fin-copy-"));
  try {
    const from = join(dir, "dist");
    mkdirSync(join(from, "Framework/Versions/A"), { recursive: true });
    writeFileSync(join(from, "Framework/Versions/A/lib"), "original");
    symlinkSync("A", join(from, "Framework/Versions/Current"));
    symlinkSync("Versions/Current/lib", join(from, "Framework/lib"));
    const to = join(dir, "copy");
    copyDist(from, to);
    assert.ok(lstatSync(join(to, "Framework/Versions/Current")).isSymbolicLink());
    assert.equal(readlinkSync(join(to, "Framework/Versions/Current")), "A");
    // Windows stores a link's target with its own separator (#228).
    assert.equal(readlinkSync(join(to, "Framework/lib")).replaceAll(sep, "/"), "Versions/Current/lib");
    // Replacing the library in the copy changes what the links reach, and leaves the original alone.
    writeFileSync(join(to, "Framework/Versions/A/lib"), "swapped");
    assert.equal(readFileSync(join(to, "Framework/lib"), "utf8"), "swapped");
    assert.equal(readFileSync(join(from, "Framework/lib"), "utf8"), "original");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("loadedFfmpegPath: the loaded library from the mappings (Linux) or Node's report (macOS, Windows)", () => {
  const maps = "7f00-7f01 r-xp 00000000 08:01 12 /opt/e/libffmpeg.so\n7f02-7f03 r--p 00000000 08:01 13 /usr/lib/libc.so.6\n";
  assert.equal(loadedFfmpegPath({ platform: "linux", maps }), "/opt/e/libffmpeg.so");
  const mac = ["/usr/lib/libSystem.B.dylib", "/x/Electron.app/Contents/Frameworks/Electron Framework.framework/Versions/A/Libraries/libffmpeg.dylib"];
  assert.equal(loadedFfmpegPath({ platform: "darwin", sharedObjects: mac }), mac[1]);
  // Windows lists DLLs by their full path, in any case; a library whose name only ends in ffmpeg.dll is not it.
  const win = ["C:\\e\\electron.exe", "C:\\e\\notffmpeg.dll", "C:\\e\\FFmpeg.DLL", "C:\\Windows\\System32\\ntdll.dll"];
  assert.equal(loadedFfmpegPath({ platform: "win32", sharedObjects: win }), win[2]);
  assert.equal(loadedFfmpegPath({ platform: "win32", sharedObjects: ["C:\\e\\notffmpeg.dll"] }), undefined);
  assert.equal(loadedFfmpegPath({ platform: "freebsd", sharedObjects: win }), undefined);
});

test("windowsModulePaths: the DLLs of every process running the executable (the renderer and GPU process load ffmpeg.dll)", () => {
  const calls = [];
  const spawn = (cmd, args) => {
    calls.push([cmd, ...args]);
    return { status: 0, stdout: "C:\\e\\ffmpeg.dll\r\nC:\\Windows\\System32\\ntdll.dll\r\n\r\n" };
  };
  assert.deepEqual(windowsModulePaths("C:\\e\\electron.exe", spawn), ["C:\\e\\ffmpeg.dll", "C:\\Windows\\System32\\ntdll.dll"]);
  assert.equal(calls[0][0], "powershell.exe");
  // The executable's path reaches PowerShell as data (an environment variable), never inside the command text.
  assert.ok(!calls[0].join(" ").includes("electron.exe"));
  assert.deepEqual(windowsModulePaths("C:\\e\\electron.exe", () => ({ status: 1, stdout: "" })), []);
});
