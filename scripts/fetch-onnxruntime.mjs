// The host-provided ONNX Runtime (8C Decision 12): one pinned shared library per platform,
// from Microsoft's release archives, pinned by version and SHA-256 in
// `third_party/onnxruntime.json` (Task 1).
//
//   node scripts/fetch-onnxruntime.mjs [--platform <p> | --all] [--cache <dir>] [--out <dir>]
//
// For each platform (default: the host's) it downloads the archive into the git-ignored
// `.cache/onnxruntime/`, **verifies its SHA-256 before reading it**, and extracts only the
// library and its notices (`LICENSE`, `ThirdPartyNotices.txt`), each checked against its own
// pinned SHA-256, into `resources/native/onnxruntime/<platform>/` (git-ignored), with an
// `onnxruntime.json` naming the library file, the version and the library's SHA-256 for the
// host (`PluginContext.onnx`). Headers, import libraries, debug symbols, the shared-provider
// library, symlinks and docs are never written. Network access needed for a cold cache.
import { createReadStream, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";
import { extractTarGz, extractZip, fetchPinned } from "./archive.mjs";

/** The four shipped platforms (plan Task 1: macOS arm64, Windows x64, Linux x64, Linux arm64). */
export const PLATFORMS = ["darwin-arm64", "linux-arm64", "linux-x64", "win32-x64"];

export function readPin(root) {
  return JSON.parse(readFileSync(join(root, "third_party/onnxruntime.json"), "utf8"));
}

export function hostPlatform(platform = process.platform, arch = process.arch) {
  const p = `${platform}-${arch}`;
  return PLATFORMS.includes(p) ? p : undefined;
}

/** Places one platform's library and notices under `outDir/<platform>/`. Returns
 * `{dir, lib, sha256}`; any failure leaves no file of that platform behind. */
export async function place(pin, platform, { cacheDir, outDir, fetchFn = fetch }) {
  const e = pin.platforms?.[platform];
  if (!e) throw new Error(`third_party/onnxruntime.json has no ${platform} entry`);
  const archive = join(cacheDir, e.archive);
  await fetchPinned(e.url, archive, e.sha256, { fetchFn, label: e.archive, bytes: e.bytes });
  const dir = join(outDir, platform);
  rmSync(dir, { recursive: true, force: true });
  const want = new Map([[e.lib, { dest: join(dir, basename(e.lib)), sha256: e.libSha256 }]]);
  for (const [member, sha256] of Object.entries(e.notices ?? {})) want.set(member, { dest: join(dir, basename(member)), sha256 });
  try {
    if (e.archive.endsWith(".zip")) extractZip(archive, want);
    else await extractTarGz(createReadStream(archive), want);
  } catch (err) {
    rmSync(dir, { recursive: true, force: true });
    throw new Error(`${e.archive}: ${err.message}`);
  }
  const meta = { version: pin.version, apiVersion: pin.apiVersion, platform, lib: basename(e.lib), sha256: e.libSha256 };
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, "onnxruntime.json"), JSON.stringify(meta, null, 2) + "\n");
  return { dir, lib: join(dir, basename(e.lib)), sha256: e.libSha256 };
}

function arg(argv, flag) {
  const i = argv.indexOf(flag);
  return i === -1 ? undefined : argv[i + 1];
}

export async function main(argv = process.argv.slice(2)) {
  const root = arg(argv, "--root") ?? process.cwd();
  const pin = readPin(root);
  const platforms = argv.includes("--all") ? PLATFORMS : [arg(argv, "--platform") ?? hostPlatform()];
  if (!platforms[0]) throw new Error(`no pinned ONNX Runtime for ${process.platform}-${process.arch}; pass --platform`);
  const cacheDir = arg(argv, "--cache") ?? join(root, ".cache/onnxruntime");
  const outDir = arg(argv, "--out") ?? join(root, "resources/native/onnxruntime");
  for (const p of platforms) {
    const r = await place(pin, p, { cacheDir, outDir });
    console.log(`onnxruntime ${pin.version} ${p}: ${r.lib}`);
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    console.error(`fetch-onnxruntime: ${err.message}`);
    process.exitCode = 1;
  });
}
