// The Electron open-codecs ffmpeg of the harness (6F Decision 29, Task 20): downloads the
// `ffmpeg-v<version>-<platform>-<arch>.zip` asset named in third_party/preview-tools.json from the
// Electron release, checks the archive's SHA-256 and the extracted library's SHA-256 against the
// records, and leaves the library in `<target>/electron-ffmpeg/<release>/` (never in the repository).
// `swappedElectron` then copies the installed Electron into `<target>/electron-open-codecs/` and
// puts that library in place of the shipped one, so the harness can run Electron twice (default
// build, open-codecs build) without touching `node_modules`.
//
// `<target>` is `FIN_PREVIEW_TARGET`, else `preview/` under the cache root of
// scripts/cache-root.mjs (never inside the checkout). The library, verified by its SHA-256, is
// shared there; the Electron copy (and Playwright's results, playwright.config.ts) go under
// [`checkoutTarget`], which adds the checkout's id when the cache root is shared between
// checkouts, so one checkout's rebuild never deletes the copy another's Electron runs from.
// Test tooling only.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, relative, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";
import { cacheRoot, checkoutPart } from "./cache-root.mjs";

export const repoRoot = () => resolve(dirname(fileURLToPath(import.meta.url)), "..");
export const targetRoot = (root = repoRoot(), env = process.env) => resolve(env.FIN_PREVIEW_TARGET ?? join(cacheRoot({ root, env }), "preview"));
/** This checkout's own part of the target: `FIN_PREVIEW_TARGET`, else `preview/` under the
 * cache root, with the checkout's id when that root is shared. */
export const checkoutTarget = (root = repoRoot(), env = process.env) =>
  resolve(env.FIN_PREVIEW_TARGET ?? checkoutPart("preview", { root, env }));
export const sha256Of = (bytes) => createHash("sha256").update(bytes).digest("hex");

/**
 * The ffmpeg library a running Electron has loaded: on Linux from the process's own mappings
 * (`maps`, `/proc/self/maps`), on macOS and Windows from the shared objects Node's diagnostic report
 * lists (`sharedObjects`: the images dyld loaded, the DLLs of the process). `undefined` if none.
 */
export function loadedFfmpegPath({ platform = process.platform, maps = "", sharedObjects = [] } = {}) {
  if (platform === "linux") return /\s(\/\S*libffmpeg\.so)\s*$/m.exec(maps)?.[1];
  if (platform === "darwin") return sharedObjects.find((p) => p.endsWith("/libffmpeg.dylib"));
  if (platform === "win32") return sharedObjects.find((p) => /(^|[\\/])ffmpeg\.dll$/i.test(p));
  return undefined;
}

/**
 * Windows: the DLLs loaded by every process running `exe` (Electron's main process never loads
 * ffmpeg.dll; its renderer, GPU and utility processes do). Read with PowerShell's process modules;
 * the path is passed as data in the environment. `[]` if that fails.
 */
export function windowsModulePaths(exe, spawn = spawnSync) {
  const script = "Get-Process | Where-Object { $_.Path -eq $env:FIN_MODULES_OF } | ForEach-Object { try { $_.Modules.FileName } catch {} }";
  const r = spawn("powershell.exe", ["-NoProfile", "-NonInteractive", "-Command", script], { env: { ...process.env, FIN_MODULES_OF: exe }, encoding: "utf8", timeout: 30_000, windowsHide: true });
  if (r.status !== 0 || typeof r.stdout !== "string") return [];
  return r.stdout.split(/\r?\n/).map((l) => l.trim()).filter(Boolean);
}

export function readRecords(root = repoRoot()) {
  return JSON.parse(readFileSync(join(root, "third_party/preview-tools.json"), "utf8"));
}

/** The record of the open-codecs asset for this platform: `{release, asset, archiveSha256, library, librarySha256, url}`. */
export function assetFor({ records = readRecords(), platform = process.platform, arch = process.arch } = {}) {
  const key = `${platform}-${arch}`;
  const entry = records.electronFfmpeg?.[key];
  if (entry === undefined) throw new Error(`third_party/preview-tools.json records no open-codecs ffmpeg for ${key}`);
  const release = records.electronFfmpeg.release;
  return { ...entry, release, url: `https://github.com/electron/electron/releases/download/${release}/${entry.asset}` };
}

/** Where an Electron distribution `dist` keeps its ffmpeg library. */
export function libraryPath(dist, platform = process.platform, library = platform === "win32" ? "ffmpeg.dll" : platform === "darwin" ? "libffmpeg.dylib" : "libffmpeg.so") {
  if (platform === "darwin") return join(dist, "Electron.app/Contents/Frameworks/Electron Framework.framework/Versions/A/Libraries", library);
  return join(dist, library);
}

/** Refuses `bytes` whose SHA-256 is not `want` (`what` names them in the message). */
export function verifySha256(bytes, want, what) {
  const got = sha256Of(bytes);
  if (got !== want) throw new Error(`${what}: SHA-256 is ${got}, the record in third_party/preview-tools.json has ${want}`);
}

async function unzipLibrary(zipPath, libraryName, outDir, root) {
  // The extractor is Electron's own dependency; it is resolved through the package that owns it.
  const preview = createRequire(join(root, "packages/preview/package.json"));
  const electronRequire = createRequire(preview.resolve("electron/package.json"));
  const mod = electronRequire("@electron-internal/extract-zip");
  const extract = mod.default ?? mod;
  mkdirSync(outDir, { recursive: true });
  await extract(zipPath, { dir: outDir });
  const lib = join(outDir, libraryName);
  if (!existsSync(lib)) throw new Error(`${zipPath} holds no ${libraryName}`);
  return lib;
}

/** Downloads (once), verifies and extracts the library; returns its path. */
export async function fetchElectronFfmpeg({ root = repoRoot(), env = process.env, platform = process.platform, arch = process.arch, fetchImpl = fetch } = {}) {
  const asset = assetFor({ records: readRecords(root), platform, arch });
  // Per release (the library name is the same in every release), so checkouts on different
  // releases sharing the user cache never undo each other's download.
  const dir = join(targetRoot(root, env), "electron-ffmpeg", asset.release);
  const lib = join(dir, asset.library);
  if (existsSync(lib)) {
    // A cached library is trusted only while it still equals the record.
    if (sha256Of(readFileSync(lib)) === asset.librarySha256) return lib;
    rmSync(dir, { recursive: true, force: true });
  }
  mkdirSync(dir, { recursive: true });
  // A network blip is retried (twice); an HTTP error answer is not.
  let res;
  for (let attempt = 1; res === undefined; attempt++) {
    try {
      res = await fetchImpl(asset.url);
    } catch (e) {
      if (attempt === 3) throw new Error(`${asset.url}: ${e.message}${e.cause ? ` (${e.cause.message ?? e.cause})` : ""}`);
      await new Promise((r) => setTimeout(r, 2000 * attempt));
    }
  }
  if (!res.ok) throw new Error(`${asset.url}: HTTP ${res.status}`);
  const bytes = Buffer.from(await res.arrayBuffer());
  verifySha256(bytes, asset.archiveSha256, asset.asset);
  const zip = join(dir, asset.asset);
  writeFileSync(zip, bytes);
  const extracted = await unzipLibrary(zip, asset.library, dir, root);
  verifySha256(readFileSync(extracted), asset.librarySha256, `${asset.asset}:${asset.library}`);
  return extracted;
}

/**
 * The folder to copy for the Electron executable `exe`: the one holding the executable (Linux,
 * Windows), or the one holding `Electron.app` (macOS, where the executable sits in
 * `Electron.app/Contents/MacOS` and loads its frameworks from the bundle).
 */
export function distOf(exe, platform = process.platform) {
  return platform === "darwin" ? dirname(dirname(dirname(dirname(exe)))) : dirname(exe);
}

/** Copies a distribution keeping its symbolic links as they are (a framework's `Versions/Current` is relative). */
export function copyDist(from, to) {
  cpSync(from, to, { recursive: true, verbatimSymlinks: true });
}

/**
 * A copy of the Electron distribution that holds the executable `exe`, whose ffmpeg library is the
 * open-codecs one; returns the copy's executable path. The copy is rebuilt when its library no
 * longer equals the record.
 */
export async function swappedElectron({ exe, root = repoRoot(), env = process.env, platform = process.platform, arch = process.arch } = {}) {
  const asset = assetFor({ records: readRecords(root), platform, arch });
  const lib = await fetchElectronFfmpeg({ root, env, platform, arch });
  const dist = distOf(exe, platform);
  const copy = join(checkoutTarget(root, env), "electron-open-codecs");
  const target = libraryPath(copy, platform, asset.library);
  const copied = join(copy, relative(dist, exe));
  if (!existsSync(copied) || !existsSync(target) || sha256Of(readFileSync(target)) !== asset.librarySha256) {
    rmSync(copy, { recursive: true, force: true });
    copyDist(dist, copy);
    cpSync(lib, target);
  }
  return copied;
}

if (process.argv[1] !== undefined && import.meta.url === pathToFileURL(process.argv[1]).href) {
  try {
    console.log(`fetch-electron-ffmpeg: ${await fetchElectronFfmpeg()}`);
  } catch (e) {
    console.error(`fetch-electron-ffmpeg: ${e.message}`);
    process.exitCode = 1;
  }
}
