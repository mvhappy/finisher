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
//
// Sources (#791): GitHub's release asset first, then each `backups` template of the pin, a copy
// of the same archives in the forge's generic package registry, checked against the same pins.
// A template's `${FIN_ORT_BACKUP}` is that registry's base URL for the owner
// (`<forge>/api/packages/<owner>/generic`): the `FIN_ORT_BACKUP` variable, else derived from
// `GITEA_INSTANCE_URL` and the owner of this checkout's remote on that forge. No host is named
// in the repository.
import { execFileSync } from "node:child_process";
import { createReadStream, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";
import { extractTarGz, extractZip, fetchPinned, verifyFile } from "./archive.mjs";

/** The four shipped platforms (plan Task 1: macOS arm64, Windows x64, Linux x64, Linux arm64). */
export const PLATFORMS = ["darwin-arm64", "linux-arm64", "linux-x64", "win32-x64"];

export function readPin(root) {
  return JSON.parse(readFileSync(join(root, "third_party/onnxruntime.json"), "utf8"));
}

export function hostPlatform(platform = process.platform, arch = process.arch) {
  const p = `${platform}-${arch}`;
  return PLATFORMS.includes(p) ? p : undefined;
}

/** The backup registry's base URL (no trailing `/`): `FIN_ORT_BACKUP`, else the generic package
 * registry on `GITEA_INSTANCE_URL` of the owner of the first `remotes` URL on that forge. */
export function backupBase(env, remotes) {
  if (env.FIN_ORT_BACKUP) return env.FIN_ORT_BACKUP.replace(/\/+$/, "");
  if (!env.GITEA_INSTANCE_URL) return undefined;
  const forge = new URL(env.GITEA_INSTANCE_URL);
  for (const r of remotes) {
    const scp = r.match(/^[^/@:]+@([^:/]+):([^/]+)\//);
    let host, owner;
    if (scp) [, host, owner] = scp;
    else {
      try {
        const u = new URL(r);
        host = u.hostname;
        owner = u.pathname.split("/")[1];
      } catch {
        continue;
      }
    }
    if (host === forge.hostname && owner) return `${forge.origin}/api/packages/${owner}/generic`;
  }
  return undefined;
}

/** The URLs one platform's archive is fetched from, in order: GitHub's, then each backup
 * template of the pin whose base is known. */
export function sources(pin, e, backup) {
  const fill = (t) => t.replace(/\$\{(\w+)\}/g, (_, k) => ({ FIN_ORT_BACKUP: backup, version: pin.version, archive: e.archive })[k] ?? `\${${k}}`);
  const backups = backup ? (pin.backups ?? []).map(fill).filter((u) => !u.includes("${")) : [];
  return [e.url, ...backups];
}

/** Places one platform's library and notices under `outDir/<platform>/`. Returns
 * `{dir, lib, sha256}`; any failure leaves no file of that platform behind. */
export async function place(pin, platform, { cacheDir, outDir, fetchFn = fetch, backup }) {
  const e = pin.platforms?.[platform];
  if (!e) throw new Error(`third_party/onnxruntime.json has no ${platform} entry`);
  const archive = join(cacheDir, e.archive);
  if (existsSync(archive)) await verifyFile(archive, e.sha256, e.archive);
  else {
    const failed = [];
    for (const url of sources(pin, e, backup)) {
      try {
        await fetchPinned(url, archive, e.sha256, { fetchFn, label: url, bytes: e.bytes });
        break;
      } catch (err) {
        failed.push(err.message);
      }
    }
    if (!existsSync(archive)) {
      if (!backup && pin.backups?.length) failed.push("no backup: set FIN_ORT_BACKUP (or GITEA_INSTANCE_URL with a remote on that forge)");
      throw new Error(`${e.archive}: ${failed.join("; ")}`);
    }
  }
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

function remoteUrls(root) {
  try {
    const out = execFileSync("git", ["-C", root, "remote", "-v"], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] });
    return [...new Set(out.split("\n").map((l) => l.split(/\s+/)[1]).filter(Boolean))];
  } catch {
    return [];
  }
}

export async function main(argv = process.argv.slice(2)) {
  const root = arg(argv, "--root") ?? process.cwd();
  const pin = readPin(root);
  const platforms = argv.includes("--all") ? PLATFORMS : [arg(argv, "--platform") ?? hostPlatform()];
  if (!platforms[0]) throw new Error(`no pinned ONNX Runtime for ${process.platform}-${process.arch}; pass --platform`);
  const cacheDir = arg(argv, "--cache") ?? join(root, ".cache/onnxruntime");
  const outDir = arg(argv, "--out") ?? join(root, "resources/native/onnxruntime");
  const backup = backupBase(process.env, remoteUrls(root));
  for (const p of platforms) {
    const r = await place(pin, p, { cacheDir, outDir, backup });
    console.log(`onnxruntime ${pin.version} ${p}: ${r.lib}`);
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  main().catch((err) => {
    console.error(`fetch-onnxruntime: ${err.message}`);
    process.exitCode = 1;
  });
}
