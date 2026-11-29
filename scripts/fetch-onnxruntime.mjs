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
//
// Last (#228), with no forge needed (GitHub CI cannot reach it): the pin's `nuget` package,
// NuGet's official `Microsoft.ML.OnnxRuntime`, a zip with the library at
// `runtimes/<rid>/native/` under an unversioned name. Its own bytes are not pinned (nuget.org
// may re-sign a package), so it is read only up to `maxBytes`, only from `https://api.nuget.org`
// (a redirect elsewhere is refused), and refused whole if any entry names a path outside it.
// Only the platform's library (the same `libSha256` and `libBytes` as the archive's) and the
// notices (each pinned by SHA-256 and bytes) are inflated, none past its pinned size, and placed
// under the archive's names, so the folder is the same. A platform the pin lists in
// `nuget.refused` never uses it: NuGet's osx-arm64 dylib is the archive's size with another
// SHA-256 (likely its code signature, #791), so darwin-arm64 keeps the archive or the backup.
import { execFileSync } from "node:child_process";
import { createReadStream, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";
import { extractTarGz, extractZip, fetchBounded, fetchPinned, verifyFile } from "./archive.mjs";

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
 * registry on `GITEA_INSTANCE_URL` of the owner of the first `remotes` URL on that forge
 * (https, ssh:// or scp-style; a forge under a subpath keeps it, which only https remotes carry). A `FIN_ORT_BACKUP` with
 * credentials or a query is refused, so no secret reaches a URL or a log line; an unusable
 * `GITEA_INSTANCE_URL` gives no backup. */
export function backupBase(env, remotes) {
  if (env.FIN_ORT_BACKUP) {
    let u;
    try {
      u = new URL(env.FIN_ORT_BACKUP);
    } catch {
      throw new Error("FIN_ORT_BACKUP is not a URL");
    }
    if (!/^https?:$/.test(u.protocol)) throw new Error("FIN_ORT_BACKUP must be an http(s) URL");
    if (u.username || u.password || u.search || u.hash) throw new Error("FIN_ORT_BACKUP must carry no credentials, query or fragment (the registry is read anonymously)");
    return `${u.origin}${u.pathname}`.replace(/\/+$/, "");
  }
  let forge;
  try {
    forge = new URL(env.GITEA_INSTANCE_URL ?? "");
  } catch {
    return undefined;
  }
  const prefix = forge.pathname.replace(/\/+$/, "");
  for (const r of remotes) {
    // scp-style `[user@]host:owner/repo` has no `://`; anything else is read as a URL.
    const scp = r.includes("://") ? null : r.match(/^(?:[^/@:]+@)?([^:/]+):(.*)$/);
    // Only an http(s) remote carries the forge's subpath; an ssh one starts at the owner.
    let host, path, web = false;
    if (scp) [, host, path] = scp;
    else {
      try {
        const u = new URL(r);
        host = u.hostname;
        path = u.pathname;
        web = /^https?:$/.test(u.protocol);
      } catch {
        continue;
      }
    }
    const under = web ? prefix : "";
    path = `/${path.replace(/^\/+/, "")}`;
    if (host.toLowerCase() !== forge.hostname || !path.startsWith(`${under}/`)) continue;
    const owner = path.slice(under.length + 1).split("/")[0];
    if (owner) return `${forge.origin}${prefix}/api/packages/${owner}/generic`;
  }
  return undefined;
}

/** `url` without userinfo or query, for messages. */
const shown = (url) => {
  try {
    const u = new URL(url);
    return `${u.origin}${u.pathname}`;
  } catch {
    return "<unparsable url>";
  }
};

const FIELDS = ["FIN_ORT_BACKUP", "version", "archive"];

/** The URLs one platform's archive is fetched from, in order: GitHub's, then each backup
 * template of the pin whose base is known. */
export function sources(pin, e, backup) {
  const vals = { FIN_ORT_BACKUP: backup, version: pin.version, archive: e.archive };
  const fill = (t) => t.replace(/\$\{(\w+)\}/g, (m, k) => (FIELDS.includes(k) && vals[k] ? vals[k] : m));
  const backups = backup ? (pin.backups ?? []).map(fill).filter((u) => !u.includes("${")) : [];
  return [e.url, ...backups];
}

/** Places one platform's library and notices under `outDir/<platform>/`. Returns
 * `{dir, lib, sha256}`; any failure leaves no file of that platform behind. Sources, in order:
 * the cached archive, GitHub's, each backup, then NuGet's package; a source that failed before a
 * later one served is reported through `warn`. */
export async function place(pin, platform, { cacheDir, outDir, fetchFn = fetch, backup, warn = console.error }) {
  const e = pin.platforms?.[platform];
  if (!e) throw new Error(`third_party/onnxruntime.json has no ${platform} entry`);
  const dir = join(outDir, platform);
  const archive = join(cacheDir, e.archive);
  if (existsSync(archive)) await verifyFile(archive, e.sha256, e.archive);
  else {
    const failed = [];
    let ok = false;
    for (const url of sources(pin, e, backup)) {
      try {
        await fetchPinned(url, archive, e.sha256, { fetchFn, label: shown(url), bytes: e.bytes });
        ok = true;
        break;
      } catch (err) {
        failed.push(err.message);
      }
    }
    if (!ok) {
      try {
        await fromNuget(pin, platform, e, { cacheDir, dir, fetchFn });
      } catch (err) {
        if (!backup && pin.backups?.length) failed.push("no backup: set FIN_ORT_BACKUP (or GITEA_INSTANCE_URL with a remote on that forge)");
        failed.push(err.message);
        throw new Error(`${e.archive}: ${failed.join("; ")}`);
      }
      for (const f of failed) warn(`fetch-onnxruntime: ${e.archive}: ${f}; served by NuGet's package, same libSha256`);
      return describe(pin, platform, e, dir);
    }
    for (const f of failed) warn(`fetch-onnxruntime: ${e.archive}: ${f}; served by a later source, same pin`);
  }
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
  return describe(pin, platform, e, dir);
}

/** The hosts NuGet's package may be served from: nuget.org's flat container answers itself (no
 * redirect, checked 2026-11-29), so a redirect anywhere else is refused. */
const NUGET_HOSTS = ["api.nuget.org"];

/** The library and notices from NuGet's package (#228) into `dir`, under the archive's names;
 * anything that does not verify removes `dir` and the cached package. */
async function fromNuget(pin, platform, e, { cacheDir, dir, fetchFn }) {
  const n = pin.nuget;
  if (!n) throw new Error("NuGet: the pin names no package");
  if (n.refused?.[platform]) throw new Error(`NuGet: ${platform} is refused: ${n.refused[platform]}`);
  const member = n.libs?.[platform];
  if (!member) throw new Error(`NuGet: the pin names no ${platform} library`);
  if (!(e.libBytes > 0)) throw new Error(`NuGet: ${platform} has no pinned libBytes`);
  const pkg = join(cacheDir, basename(n.file));
  rmSync(dir, { recursive: true, force: true });
  try {
    await fetchBounded(n.url, pkg, { fetchFn, label: shown(n.url), maxBytes: n.maxBytes, hosts: NUGET_HOSTS });
    // Every member is inflated no further than its pinned bytes, then checked by its SHA-256.
    const want = new Map([[member, { dest: join(dir, basename(e.lib)), sha256: e.libSha256, bytes: e.libBytes }]]);
    for (const [name, pinned] of Object.entries(n.notices ?? {})) {
      if (!(pinned?.bytes > 0)) throw new Error(`${name}: no pinned bytes`);
      want.set(name, { dest: join(dir, basename(name)), sha256: pinned.sha256, bytes: pinned.bytes });
    }
    extractZip(pkg, want, { refuseUnsafe: true });
  } catch (err) {
    rmSync(dir, { recursive: true, force: true });
    rmSync(pkg, { force: true });
    throw new Error(`NuGet ${n.file}: ${err.message.replaceAll(pkg, n.file)}`);
  }
}

/** Writes `onnxruntime.json` into `dir` and returns what `place` returns. */
function describe(pin, platform, e, dir) {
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
