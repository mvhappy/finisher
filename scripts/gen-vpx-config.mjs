// Writes libvpx's generated configuration for `crates/fin-vpx-sys` (6B-2 plan Task 9), per
// shipped Linux target, from the pinned submodule `third_party/libvpx`:
//   node scripts/gen-vpx-config.mjs [--target <rust triple>]...
// A developer tool, run when the submodule moves (never by the build). For each target it runs
// libvpx's own `configure` in `archive/vpx-config/<triple>/` (git-ignored) with OPTIONS below,
// then its `make` rules for the generated headers and the source list, and copies into
// `crates/fin-vpx-sys/config/<triple>/`:
//   vpx_config.h, vpx_config.c (the configure line, for `vpx_codec_build_config`),
//   vpx_config.asm (x86_64: nasm's view of vpx_config.h), vpx_dsp_rtcd.h,
//   vp9_rtcd.h, vpx_scale_rtcd.h, and `sources.txt` (`make libvpx_srcs.txt`: the C, nasm and
//   `.S` files of the configured library, one a line, sorted; headers and make files left out),
// and the shared `crates/fin-vpx-sys/config/vpx_version.h` (from the tag, as version.sh does);
// last `crates/fin-vpx-sys/config/SHA256SUMS`, every generated file's SHA-256 (`sha256sum`'s
// format; a run for some targets rehashes only the files it wrote), which `gen-vpx-config.test.mjs` checks the committed files against, so a hand edit to
// a generated header shows (#404).
// `build.rs` compiles exactly `sources.txt`, so the source lists are libvpx's own for the
// pinned release; `build.rs` refuses any other release until this script is re-run and the
// result reviewed.
//
// `configure` checks the toolchain it targets, so each target is configured with that target's
// own GCC: the host's on a Linux host of its architecture, else the cross compiler named by
// `CROSS` (`aarch64-linux-gnu-gcc` for aarch64, `x86_64-linux-gnu-gcc` for x86_64, with its
// sysroot); without one the run fails. (Up to #376 aarch64 was configured with the host's gcc
// as a stand-in.) A run checks that the result has its target's SIMD (`simd` below), as
// configure turns an extension off without failing when the compiler rejects its flag.
// aarch64's optional Arm extensions (Neon dot product, i8mm, SVE, SVE2) are disabled: Neon only,
// which every aarch64 Linux target has.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
export const SUBMODULE = "third_party/libvpx";
export const OUT = "crates/fin-vpx-sys/config";
/** The libvpx release the submodule is pinned to (its CHANGELOG's first entry). */
export const VERSION = "1.17.0";

/** VP9 decoder only, static, position-independent; 8- to 12-bit (profile 2 needs high bit
 * depth); no post-processing, no WebM reader or libyuv (the tools' only users); 16384 × 16384
 * at most (the decoder refuses larger frames before allocating, as dav1d's limit). */
export const OPTIONS = [
  "--disable-vp8",
  "--disable-vp9-encoder",
  "--enable-vp9-decoder",
  "--enable-vp9-highbitdepth",
  "--disable-examples",
  "--disable-tools",
  "--disable-docs",
  "--disable-unit-tests",
  "--disable-postproc",
  "--disable-vp9-postproc",
  "--disable-webm-io",
  "--disable-libyuv",
  "--disable-install-bins",
  "--disable-install-docs",
  "--enable-pic",
  "--enable-multithread",
  "--size-limit=16384x16384",
];

/** Rust target triple → libvpx `--target`, with the target's own options. */
export const TARGETS = {
  "x86_64-unknown-linux-gnu": {
    vpx: "x86_64-linux-gcc",
    extra: ["--enable-runtime-cpu-detect"],
    arch: "x64",
    cross: "x86_64-linux-gnu-",
    simd: ["HAVE_SSE2", "HAVE_SSE3", "HAVE_SSSE3", "HAVE_SSE4_1", "HAVE_AVX", "HAVE_AVX2", "HAVE_AVX512"],
  },
  "aarch64-unknown-linux-gnu": {
    vpx: "arm64-linux-gcc",
    extra: [
      "--enable-runtime-cpu-detect",
      "--disable-neon-dotprod",
      "--disable-neon-i8mm",
      "--disable-sve",
      "--disable-sve2",
    ],
    arch: "arm64",
    cross: "aarch64-linux-gnu-",
    simd: ["HAVE_NEON"],
  },
};

const HEADERS = ["vpx_config.h", "vpx_dsp_rtcd.h", "vp9_rtcd.h", "vpx_scale_rtcd.h"];

/** The files of `make libvpx_srcs.txt` that are compiled: C, nasm and GNU assembly. */
export function compiledSources(text) {
  return text
    .split(/\r?\n/)
    .map((l) => l.trim())
    .filter((l) => /\.(c|asm|S)$/.test(l))
    .sort();
}

/** `vpx_version.h` for `version` (what `build/make/version.sh` writes for a clean tag). */
export function versionHeader(version) {
  const [major, minor, patch] = version.split(".").map(Number);
  return [
    "// This file is generated. Do not edit.",
    `#define VERSION_MAJOR  ${major}`,
    `#define VERSION_MINOR  ${minor}`,
    `#define VERSION_PATCH  ${patch}`,
    "#define VERSION_EXTRA  \"\"",
    "#define VERSION_PACKED ((VERSION_MAJOR << 16) | (VERSION_MINOR << 8) | (VERSION_PATCH))",
    `#define VERSION_STRING_NOSP "v${version}"`,
    `#define VERSION_STRING      " v${version}"`,
    "",
  ].join("\n");
}

/** The release the submodule's CHANGELOG names first (`2026-08-07 v1.17.0 "…"`). */
export function changelogVersion(text) {
  const m = /^\S+\s+v(\d+\.\d+\.\d+)\s/.exec(text);
  return m ? m[1] : null;
}

/** The file under `OUT` that holds every generated file's SHA-256. */
export const SUMS = "SHA256SUMS";

/** Every file under `dir` but `SUMS`, as `/`-separated paths relative to it, sorted. */
export function generatedFiles(dir) {
  const out = [];
  const walk = (rel) => {
    for (const name of readdirSync(join(dir, rel)).sort()) {
      const path = rel ? `${rel}/${name}` : name;
      if (statSync(join(dir, path)).isDirectory()) walk(path);
      else if (path !== SUMS) out.push(path);
    }
  };
  walk("");
  return out.sort();
}

/** The files the generator writes under `OUT`, as `/`-separated paths, sorted. */
export function expectedFiles() {
  const out = ["vpx_version.h"];
  for (const triple of Object.keys(TARGETS)) {
    const asm = triple.startsWith("x86_64") ? ["vpx_config.asm"] : [];
    for (const f of [...HEADERS, ...asm, "vpx_config.c", "sources.txt"]) out.push(`${triple}/${f}`);
  }
  return out.sort();
}

function sha256(path) {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

/** `SUMS`' entries: path → SHA-256. */
export function parseSums(text) {
  const out = new Map();
  for (const line of text.split("\n").filter(Boolean)) {
    const m = /^([0-9a-f]{64})  (.+)$/.exec(line);
    if (!m) throw new Error(`${SUMS}: not a sha256sum line: ${line}`);
    out.set(m[2], m[1]);
  }
  return out;
}

/** `SUMS`' text: `<sha256>  <path>` a line, sorted by path. */
export function formatSums(entries) {
  return [...entries.keys()].sort().map((f) => `${entries.get(f)}  ${f}\n`).join("");
}

/** `SUMS`' text for every file under `dir` (what a full run writes). */
export function sums(dir) {
  return formatSums(new Map(generatedFiles(dir).map((f) => [f, sha256(join(dir, f))])));
}

/** `previous` with the entries of `written` (paths under `dir`) hashed again: a run for one
 * target leaves the other targets' recorded hashes as they were, so a hand edit there still
 * shows. */
export function updateSums(previous, dir, written) {
  const entries = parseSums(previous);
  for (const f of written) entries.set(f, sha256(join(dir, f)));
  return formatSums(entries);
}

/** `configure`'s `CROSS` for `triple` on a Linux host of Node's `hostArch`: none on the target's
 * own architecture, else the target's cross prefix, whose `gcc` `onPath` must find. */
export function crossEnv(triple, hostArch, onPath) {
  const t = TARGETS[triple];
  if (hostArch === t.arch) return { CROSS: "" };
  const gcc = `${t.cross}gcc`;
  if (!onPath(gcc)) {
    throw new Error(
      `${triple}: configuring it on a ${hostArch} host needs the cross compiler ${gcc} on PATH ` +
        `(Debian/Ubuntu: apt install gcc-${t.cross.slice(0, -1).replace(/_/g, "-")} g++-${t.cross.slice(0, -1).replace(/_/g, "-")})`,
    );
  }
  return { CROSS: t.cross };
}

function onPath(tool) {
  return spawnSync("sh", ["-c", `command -v ${tool}`], { stdio: "ignore" }).status === 0;
}

function run(cmd, args, opts) {
  const r = spawnSync(cmd, args, { stdio: ["ignore", "pipe", "pipe"], encoding: "utf8", ...opts });
  if (r.status !== 0) {
    throw new Error(`${cmd} ${args.join(" ")} failed (${r.status}):\n${r.stdout}\n${r.stderr}`);
  }
  return r.stdout;
}

function generate(triple) {
  const t = TARGETS[triple];
  if (!t) throw new Error(`unknown target ${triple}: one of ${Object.keys(TARGETS).join(", ")}`);
  const build = join(ROOT, "archive/vpx-config", triple);
  rmSync(build, { recursive: true, force: true });
  mkdirSync(build, { recursive: true });
  const src = relative(build, join(ROOT, SUBMODULE));
  if (process.platform !== "linux") throw new Error("libvpx's Linux configurations are generated on a Linux host");
  const env = { ...process.env, LC_ALL: "C", ...crossEnv(triple, process.arch, onPath) };
  // configure takes CC and the rest from the environment over `CROSS`.
  for (const v of ["CC", "CXX", "AR", "LD", "AS", "STRIP", "NM"]) delete env[v];
  run(join(src, "configure"), [`--target=${t.vpx}`, ...OPTIONS, ...t.extra], { cwd: build, env });
  const config = readFileSync(join(build, "vpx_config.h"), "utf8");
  for (const d of t.simd) {
    if (!new RegExp(`^#define ${d} 1$`, "m").test(config)) {
      throw new Error(`${triple}: configure turned ${d} off (see ${join(build, "config.log")})`);
    }
  }
  const asm = triple.startsWith("x86_64") ? ["vpx_config.asm"] : [];
  run("make", [...HEADERS.slice(1), ...asm, "libvpx_srcs.txt"], { cwd: build, env });
  const out = join(ROOT, OUT, triple);
  mkdirSync(out, { recursive: true });
  for (const h of [...HEADERS, ...asm, "vpx_config.c"]) copyFileSync(join(build, h), join(out, h));
  const sources = compiledSources(readFileSync(join(build, "libvpx_srcs.txt"), "utf8"));
  writeFileSync(join(out, "sources.txt"), `${sources.join("\n")}\n`);
  console.log(`${triple}: ${sources.length} sources`);
  return [...HEADERS, ...asm, "vpx_config.c", "sources.txt"].map((f) => `${triple}/${f}`);
}

function main(argv) {
  const changelog = join(ROOT, SUBMODULE, "CHANGELOG");
  if (!existsSync(changelog)) throw new Error(`${SUBMODULE} is missing: git submodule update --init --depth 1 ${SUBMODULE}`);
  const found = changelogVersion(readFileSync(changelog, "utf8"));
  if (found !== VERSION) throw new Error(`${SUBMODULE} is libvpx ${found}, not ${VERSION}: review the release, then update VERSION`);
  const targets = [];
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--target") targets.push(argv[++i]);
    else throw new Error(`unknown argument ${argv[i]}`);
  }
  const written = ["vpx_version.h"];
  for (const t of targets.length ? targets : Object.keys(TARGETS)) written.push(...generate(t));
  mkdirSync(join(ROOT, OUT), { recursive: true });
  writeFileSync(join(ROOT, OUT, "vpx_version.h"), versionHeader(VERSION));
  const sumsPath = join(ROOT, OUT, SUMS);
  const previous = existsSync(sumsPath) ? readFileSync(sumsPath, "utf8") : "";
  writeFileSync(sumsPath, updateSums(previous, join(ROOT, OUT), written));
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main(process.argv.slice(2));
