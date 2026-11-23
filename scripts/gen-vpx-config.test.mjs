import { test } from "node:test";
import assert from "node:assert/strict";
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { OPTIONS, OUT, SUMS, TARGETS, VERSION, changelogVersion, compiledSources, crossEnv, expectedFiles, generatedFiles, parseSums, sums, updateSums, versionHeader } from "./gen-vpx-config.mjs";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");

test("the source list keeps C, nasm and .S files, sorted, and drops headers and make files", () => {
  const text = "vp9/vp9_dx_iface.c\nCHANGELOG\nlibs.mk\nvpx/vpx_decoder.h\nvpx_dsp/x86/intrapred_sse2.asm\nvpx_dsp/arm/x.S\nvpx_config.c\n";
  assert.deepEqual(compiledSources(text), ["vp9/vp9_dx_iface.c", "vpx_config.c", "vpx_dsp/arm/x.S", "vpx_dsp/x86/intrapred_sse2.asm"]);
});

test("the version header is what version.sh writes for the clean tag", () => {
  const h = versionHeader("1.17.0");
  assert.match(h, /#define VERSION_MAJOR  1\n#define VERSION_MINOR  17\n#define VERSION_PATCH  0\n/);
  assert.match(h, /#define VERSION_STRING      " v1\.17\.0"/);
  assert.equal(changelogVersion('2026-08-07 v1.17.0 "Yellowbilled Duck"\n  This release'), "1.17.0");
  assert.equal(changelogVersion("nothing here"), null);
});

test("the configuration is the VP9 decoder only, for the shipped Linux targets", () => {
  for (const o of ["--disable-vp8", "--disable-vp9-encoder", "--enable-vp9-highbitdepth", "--size-limit=16384x16384", "--enable-pic"]) assert.ok(OPTIONS.includes(o), o);
  assert.deepEqual(Object.keys(TARGETS).sort(), ["aarch64-unknown-linux-gnu", "x86_64-unknown-linux-gnu"]);
  assert.equal(VERSION, "1.17.0");
});

test("the committed configuration matches the script: every target's files, its configure line, the version header", () => {
  const out = join(ROOT, OUT);
  assert.equal(readFileSync(join(out, "vpx_version.h"), "utf8"), versionHeader(VERSION));
  for (const [triple, t] of Object.entries(TARGETS)) {
    const dir = join(out, triple);
    for (const f of ["vpx_config.h", "vpx_config.c", "vpx_dsp_rtcd.h", "vp9_rtcd.h", "vpx_scale_rtcd.h", "sources.txt"]) assert.ok(existsSync(join(dir, f)), `${triple}/${f}`);
    assert.equal(existsSync(join(dir, "vpx_config.asm")), triple.startsWith("x86_64"), `${triple}/vpx_config.asm`);
    const line = readFileSync(join(dir, "vpx_config.c"), "utf8");
    assert.ok(line.includes(`"--target=${t.vpx} ${[...OPTIONS, ...t.extra].join(" ")}"`), `${triple}: ${line}`);
    const sources = readFileSync(join(dir, "sources.txt"), "utf8").trim().split("\n");
    assert.deepEqual(sources, compiledSources(sources.join("\n")), triple);
    // No absolute path or host name leaks from the generation.
    for (const f of ["vpx_config.h", "vpx_config.c", "sources.txt"]) assert.doesNotMatch(readFileSync(join(dir, f), "utf8"), /\/home\/|\/tmp\/|\/Users\//, `${triple}/${f}`);
  }
});

test("configure runs with the target's own compiler: a cross prefix off its architecture, none on it, and no stand-in", () => {
  const all = () => true;
  const none = () => false;
  assert.deepEqual(crossEnv("aarch64-unknown-linux-gnu", "x64", all), { CROSS: "aarch64-linux-gnu-" });
  assert.deepEqual(crossEnv("aarch64-unknown-linux-gnu", "arm64", none), { CROSS: "" });
  assert.deepEqual(crossEnv("x86_64-unknown-linux-gnu", "x64", none), { CROSS: "" });
  assert.deepEqual(crossEnv("x86_64-unknown-linux-gnu", "arm64", all), { CROSS: "x86_64-linux-gnu-" });
  // No cross compiler: refused, never configured with the host's compiler (which drops Neon).
  assert.throws(() => crossEnv("aarch64-unknown-linux-gnu", "x64", none), /aarch64-linux-gnu-gcc/);
  const seen = [];
  crossEnv("aarch64-unknown-linux-gnu", "x64", (tool) => (seen.push(tool), true));
  assert.deepEqual(seen, ["aarch64-linux-gnu-gcc"]);
});

test("each committed configuration has its target's SIMD: Neon on aarch64, SSE2 to AVX-512 on x86_64", () => {
  for (const [triple, t] of Object.entries(TARGETS)) {
    const h = readFileSync(join(ROOT, OUT, triple, "vpx_config.h"), "utf8");
    assert.ok(t.simd.length > 0, triple);
    for (const d of t.simd) assert.match(h, new RegExp(`^#define ${d} 1$`, "m"), `${triple}: ${d}`);
    const sources = readFileSync(join(ROOT, OUT, triple, "sources.txt"), "utf8");
    assert.match(sources, triple.startsWith("aarch64") ? /_neon\.c$/m : /_sse2\.c$/m, triple);
  }
});

test("every committed generated file has the SHA-256 the generator recorded (#404)", () => {
  const out = join(ROOT, OUT);
  // Exactly the files the generator writes are there and listed, each with the hash of its
  // committed bytes.
  const recorded = readFileSync(join(out, SUMS), "utf8");
  assert.deepEqual([...parseSums(recorded).keys()], expectedFiles());
  assert.deepEqual(generatedFiles(out), expectedFiles());
  assert.equal(recorded, sums(out));
});

test("a run for one target rehashes only what it wrote", () => {
  const tmp = mkdtempSync(join(tmpdir(), "vpx-config-"));
  try {
    cpSync(join(ROOT, OUT), tmp, { recursive: true });
    const recorded = readFileSync(join(tmp, SUMS), "utf8");
    // A hand edit to x86_64's header, then an aarch64-only run: x86_64's entry keeps the old
    // hash, so the edit still shows.
    const x86 = join(tmp, "x86_64-unknown-linux-gnu", "vpx_dsp_rtcd.h");
    writeFileSync(x86, readFileSync(x86, "utf8").replace("_sse2", "_c"));
    const arm = expectedFiles().filter((f) => f.startsWith("aarch64-") || f === "vpx_version.h");
    const after = updateSums(recorded, tmp, arm);
    assert.equal(after, recorded);
    assert.notEqual(after, sums(tmp));
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});

test("a hand edit to a generated header changes its recorded hash", () => {
  const tmp = mkdtempSync(join(tmpdir(), "vpx-config-"));
  try {
    cpSync(join(ROOT, OUT), tmp, { recursive: true });
    const recorded = readFileSync(join(tmp, SUMS), "utf8");
    assert.equal(sums(tmp), recorded);
    const h = join(tmp, "x86_64-unknown-linux-gnu", "vpx_dsp_rtcd.h");
    writeFileSync(h, readFileSync(h, "utf8").replace("_sse2", "_c"));
    assert.notEqual(sums(tmp), recorded);
    writeFileSync(join(tmp, "extra.h"), "");
    assert.match(sums(tmp), /  extra\.h\n/);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
});
