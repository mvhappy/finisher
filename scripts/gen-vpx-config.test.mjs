import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { OPTIONS, OUT, TARGETS, VERSION, changelogVersion, compiledSources, versionHeader } from "./gen-vpx-config.mjs";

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
