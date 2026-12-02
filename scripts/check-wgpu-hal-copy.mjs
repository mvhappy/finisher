// The patched `wgpu-hal` copy (7C Task 21, #876): Finisher's vendored crates.io wgpu-hal 30.0.1
// with the Metal shader archive patch (`third_party/wgpu-hal/UPSTREAM.md`, `PATCHES.md`). Every
// file outside the patched area (`src/metal/`) must be the tarball's (`Cargo.toml` with UPSTREAM.md's edits only), and the
// copy must be the wgpu-hal version Cargo.lock locks (a `wgpu` upgrade re-copies it). No network:
// the tree is compared with `MANIFEST`, per-file BLAKE3 hashes of the pinned tarball's files
// (line endings normalised to LF: git stores the copy with LF, and one tarball file,
// `src/vulkan/descriptor.rs`, has CRLF), headed by the version. Fails when
// - a file outside the patched area differs from MANIFEST or is not in it, or a MANIFEST entry is
//   missing from the tree;
// - MANIFEST lists a path in the patched area;
// - the copy's `Cargo.toml` version, MANIFEST's version and Cargo.lock's wgpu-hal differ.
// Offline, MANIFEST vouches for itself; `--verify [<file.crate>]` compares it with the tarball
// (its SHA-256 checked against UPSTREAM.md's; default: cargo's download cache, else crates.io's
// into `archive/`; CI runs it), and `--write
// [<file.crate>]` writes it from one.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { blake3 } from "./blake3.mjs";
import { report, rootArg } from "./walk.mjs";

export const COPY_DIR = "third_party/wgpu-hal";
const OWN = ["MANIFEST", "UPSTREAM.md", "PATCHES.md"];
/** The tarball files the copy leaves out (UPSTREAM.md, "Changed from the tarball"). */
const DROPPED = /^(?:examples\/|Cargo\.toml\.orig$|Cargo\.lock$|\.cargo_vcs_info\.json$|\.cargo-ok$)/;

/** Finisher's patch changes only the Metal backend freely. */
export const patched = (p) => p.startsWith("src/metal/");

/**
 * The tarball's `Cargo.toml` with the edits UPSTREAM.md lists, and nothing else: its
 * `[[example]]` tables dropped, `MTLBinaryArchive` added to `objc2-metal`'s features and `NSArray`
 * and `NSURL` to `objc2-foundation`'s. MANIFEST hashes this, so any other change to the copy's
 * `Cargo.toml` (a licence, a dependency) fails. Throws when an anchor is gone (a new upstream).
 */
export function scriptedCargoToml(upstream) {
  let s = upstream.replace(/\n\[\[example\]\]\n(?:[^[\n].*\n)*/g, "\n");
  const add = (anchor, text) => {
    if (s.split(anchor).length !== 2) throw new Error(`Cargo.toml: the anchor ${JSON.stringify(anchor)} is not there once`);
    s = s.replace(anchor, text);
  };
  add('    "MTLAllocation",\n', '    "MTLAllocation",\n    "MTLBinaryArchive",\n');
  add('    "NSError",\n    "NSProcessInfo",\n    "NSRange",\n    "NSString",\n]', '    "NSArray",\n    "NSError",\n    "NSProcessInfo",\n    "NSRange",\n    "NSString",\n    "NSURL",\n]');
  return s;
}

const lf = (b) => Buffer.from(b.toString("latin1").replaceAll("\r\n", "\n"), "latin1");

/** `{ version, hashes: Map<path, blake3> }` of a tarball tree, the dropped and patched files left out. */
export function manifestOf(tree, version) {
  const hashes = new Map();
  for (const [p, b] of tree) {
    if (DROPPED.test(p) || patched(p)) continue;
    hashes.set(p, blake3(lf(p === "Cargo.toml" ? Buffer.from(scriptedCargoToml(lf(b).toString("utf8"))) : b)));
  }
  return { version, hashes };
}

export function formatManifest({ version, hashes }) {
  const lines = [...hashes].sort(([a], [b]) => (a < b ? -1 : 1)).map(([p, h]) => `${h}  ${p}\n`);
  return `# wgpu-hal ${version}\n${lines.join("")}`;
}

export function parseManifest(text) {
  const version = text.match(/^# wgpu-hal (\S+)$/m)?.[1];
  const hashes = new Map();
  for (const l of text.split("\n")) {
    const x = l.match(/^([0-9a-f]{64})  (.+)$/);
    if (x) hashes.set(x[2], x[1]);
  }
  return { version, hashes };
}

/** The `version` of `[package]` in a Cargo.toml. */
export const cargoVersion = (toml) => toml.match(/\[package\][^[]*?\nversion\s*=\s*"([^"]+)"/)?.[1];
/** Every version Cargo.lock locks for wgpu-hal. */
export const lockedVersions = (lock) => [...lock.matchAll(/\[\[package\]\]\nname = "wgpu-hal"\nversion = "([^"]+)"/g)].map((m) => m[1]);

/** `tree`: `Map<path, Buffer>` of the copy; `manifest`: `parseManifest`'s; `copyVersion`, `locked`: the copy's and Cargo.lock's versions. */
export function check({ tree, manifest, copyVersion, locked }) {
  const out = [];
  for (const [p, bytes] of tree) {
    if (OWN.includes(p) || patched(p)) continue;
    if (!manifest.hashes.has(p)) out.push(`WGPU_HAL_COPY: ${p} is not in the 30.0.1 tarball's MANIFEST (only src/metal/ carries Finisher's patch; Cargo.toml only UPSTREAM.md's edits)`);
    else if (manifest.hashes.get(p) !== blake3(lf(bytes))) out.push(`WGPU_HAL_COPY: ${p} differs from the tarball (only src/metal/ carries Finisher's patch; Cargo.toml only UPSTREAM.md's edits)`);
  }
  for (const p of manifest.hashes.keys()) {
    if (patched(p)) out.push(`WGPU_HAL_COPY: MANIFEST lists ${p}, which is in the patched area`);
    else if (!tree.has(p)) out.push(`WGPU_HAL_COPY: ${p} is in MANIFEST but missing from the copy`);
  }
  if (manifest.version === undefined) out.push("WGPU_HAL_COPY: MANIFEST has no `# wgpu-hal <version>` line");
  if (copyVersion !== manifest.version) out.push(`WGPU_HAL_COPY: the copy's Cargo.toml is ${copyVersion}, MANIFEST is ${manifest.version}`);
  if (locked.length !== 1 || locked[0] !== copyVersion) out.push(`WGPU_HAL_COPY: Cargo.lock locks wgpu-hal ${locked.join(", ") || "nowhere"}, the copy is ${copyVersion} (re-copy it for the locked version and re-apply PATCHES.md)`);
  return out;
}

export function readTree(dir, base = dir, tree = new Map()) {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const full = join(dir, e.name);
    if (e.isDirectory()) readTree(full, base, tree);
    else tree.set(full.slice(base.length + 1).split("\\").join("/"), readFileSync(full));
  }
  return tree;
}

/** The tarball's tree (its top `wgpu-hal-<v>/` stripped) after checking its SHA-256 against UPSTREAM.md's. */
function tarball(file, upstreamMd) {
  const want = upstreamMd.match(/Tarball SHA-256 \| `([0-9a-f]{64})`/)?.[1];
  const got = createHash("sha256").update(readFileSync(file)).digest("hex");
  if (want !== got) throw new Error(`${file}: SHA-256 ${got}, UPSTREAM.md pins ${want}`);
  const tmp = mkdtempSync(join(tmpdir(), "wgpu-hal-"));
  try {
    execFileSync("tar", ["-xzf", file, "-C", tmp]);
    const [top] = readdirSync(tmp);
    return readTree(join(tmp, top));
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
}

/** cargo's cached `wgpu-hal-<v>.crate`, else crates.io's, downloaded into `archive/` (git-ignored); its SHA-256 is checked by `tarball`. */
async function crateFile(root, version) {
  const cache = join(process.env.CARGO_HOME ?? join(homedir(), ".cargo"), "registry", "cache");
  for (const d of existsSync(cache) ? readdirSync(cache) : []) {
    const f = join(cache, d, `wgpu-hal-${version}.crate`);
    if (existsSync(f)) return f;
  }
  const f = join(root, "archive", `wgpu-hal-${version}.crate`);
  if (!existsSync(f)) {
    const res = await fetch(`https://crates.io/api/v1/crates/wgpu-hal/${version}/download`, { headers: { "user-agent": "finisher-gates" } });
    if (!res.ok) throw new Error(`download wgpu-hal ${version}: HTTP ${res.status}`);
    mkdirSync(join(root, "archive"), { recursive: true });
    writeFileSync(f, Buffer.from(await res.arrayBuffer()));
  }
  return f;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const root = rootArg();
  const dir = join(root, COPY_DIR);
  const read = (n) => readFileSync(join(dir, n), "utf8");
  const copyVersion = cargoVersion(read("Cargo.toml"));
  const mode = ["--write", "--verify"].find((m) => process.argv.includes(m));
  if (mode !== undefined) {
    const arg = process.argv[process.argv.indexOf(mode) + 1];
    const file = arg !== undefined && !arg.startsWith("--") ? arg : await crateFile(root, copyVersion);
    const want = formatManifest(manifestOf(tarball(file, read("UPSTREAM.md")), copyVersion));
    if (mode === "--write") writeFileSync(join(dir, "MANIFEST"), want);
    else report(want === read("MANIFEST") ? [] : [`WGPU_HAL_COPY: MANIFEST is not the hashes of ${file}`]);
  } else {
    report(
      existsSync(join(dir, "MANIFEST"))
        ? check({ tree: readTree(dir), manifest: parseManifest(read("MANIFEST")), copyVersion, locked: lockedVersions(readFileSync(join(root, "Cargo.lock"), "utf8")) })
        : [`WGPU_HAL_COPY: ${COPY_DIR}/MANIFEST is missing (node scripts/check-wgpu-hal-copy.mjs --write writes it from the tarball)`],
    );
  }
}
