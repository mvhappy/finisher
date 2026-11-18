import { test } from "node:test";
import assert from "node:assert/strict";
import { checkSymbols, checkNeeded, parseNeeded, pdbPath } from "./check-release-binaries.mjs";
import { chmodSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const NM_OK = [
  "0000000000012340 T fin_codecs::stateless::vp9::Vp9Machine::decode",
  "0000000000012350 T cros_codecs::codec::vp9::parser::Parser::parse_frame",
  "0000000000012360 T cros_codecs::codec::av1::parser::ObuParser::parse_obu",
  "0000000000012370 t core::ptr::drop_in_place<cros_codecs::codec::vp9::parser::Header>",
].join("\n");

test("a clean symbol listing passes", () => {
  assert.deepEqual(checkSymbols("fin", NM_OK, "nm"), []);
});

test("h26x_symbol_in_binary_refused: an H.264 or H.265 cros-codecs symbol anywhere fails", () => {
  for (const m of ["h264", "h265"]) {
    const nm = `${NM_OK}\n0000000000099990 T cros_codecs::codec::${m}::parser::Parser::parse_sps\n`;
    const out = checkSymbols("target/release/fin", nm, "nm");
    assert.equal(out.length, 1, out.join("\n"));
    assert.match(out[0], new RegExp(`^RELEASE_BINARY: target/release/fin holds a ${m} symbol \\(nm\\): .*cros_codecs::codec::${m}::parser`));
  }
});

test("h26x_generic_instantiation_refused: an instantiation, a trait impl or a mangled name still counts", () => {
  const cases = [
    "0000000000000010 t core::ptr::drop_in_place<cros_codecs::codec::h264::parser::Sps>",
    "0000000000000020 t <cros_codecs::codec::h265::dpb::Dpb<T> as core::fmt::Debug>::fmt",
    "0000000000000030 t alloc::vec::Vec<cros_codecs::codec::h264::parser::Pps>::push",
    // A mangled name (an `nm` without demangling support).
    "0000000000000040 T _ZN11cros_codecs5codec4h26410parser3Sps3new17h0123456789abcdefE",
    "0000000000000050 t _ZN4core3ptr115drop_in_place$LT$cros_codecs..codec..h265..parser..Sps$GT$17h0123456789abcdefE",
  ];
  for (const c of cases) assert.equal(checkSymbols("a.so", `${NM_OK}\n${c}\n`, "nm").length, 1, c);
});

test("h26x_symbol_in_pdb_publics_refused: llvm-pdbutil's public symbols over a Windows PDB", () => {
  const ok = "  100 | S_PUB32 [size = 64] `_ZN11cros_codecs5codec3vp95parser6Parser5parse17h00E`\n  200 | S_PUB32 [size = 40] `main`\n";
  assert.deepEqual(checkSymbols("fin.exe", ok, "llvm-pdbutil"), []);
  const bad = `${ok}  300 | S_PUB32 [size = 64] \`_ZN11cros_codecs5codec4h26410parser3Sps3new17h00E\`\n`;
  const out = checkSymbols("fin.exe", bad, "llvm-pdbutil");
  assert.equal(out.length, 1);
  assert.match(out[0], /RELEASE_BINARY: fin\.exe holds a h264 symbol \(llvm-pdbutil\)/);
});

test("libva_needed_refused: a Linux binary links no libva, libgbm or libdrm", () => {
  const readelf = [
    "Dynamic section at offset 0x2d000 contains 30 entries:",
    "  Tag        Type                         Name/Value",
    " 0x0000000000000001 (NEEDED)             Shared library: [libc.so.6]",
    " 0x0000000000000001 (NEEDED)             Shared library: [libva.so.2]",
    " 0x0000000000000001 (NEEDED)             Shared library: [libva-drm.so.2]",
    " 0x0000000000000001 (NEEDED)             Shared library: [libgbm.so.1]",
    " 0x0000000000000001 (NEEDED)             Shared library: [libdrm.so.2]",
    " 0x000000000000000e (SONAME)             Library soname: [libfoo.so]",
    "",
  ].join("\n");
  assert.deepEqual(parseNeeded(readelf), ["libc.so.6", "libva.so.2", "libva-drm.so.2", "libgbm.so.1", "libdrm.so.2"]);
  const out = checkNeeded("libfin_node.so", parseNeeded(readelf));
  assert.deepEqual(
    out.map((l) => l.replace(/^RELEASE_BINARY: libfin_node\.so needs /, "")),
    ["libva.so.2 (libva is never linked: Linux hardware decode is issue #18)", "libva-drm.so.2 (libva is never linked: Linux hardware decode is issue #18)", "libgbm.so.1 (libva is never linked: Linux hardware decode is issue #18)", "libdrm.so.2 (libva is never linked: Linux hardware decode is issue #18)"],
  );
  assert.deepEqual(checkNeeded("fin", ["libc.so.6", "libm.so.6", "libgcc_s.so.1", "libvpx_other.so"]), []);
});

test("a Windows artifact is read through its PDB, named by the crate's underscored name", () => {
  assert.equal(pdbPath("target/release/fin-workers.exe"), "target/release/fin_workers.pdb");
  assert.equal(pdbPath("target/release/fin_node.dll"), "target/release/fin_node.pdb");
  assert.equal(pdbPath("target/release/fin.exe"), "target/release/fin.pdb");
});

test("missing_artifact_fails: an artifact that is not there is a failure, not a skip", () => {
  const r = runGate("./check-release-binaries.mjs", ["--artifact", "/nonexistent/fin"]);
  assert.equal(r.code, 1);
  assert.match(r.out, /RELEASE_BINARY: \/nonexistent\/fin is missing/);
  // No --artifact at all is a failure too: the CI step must name what it checks.
  const none = runGate("./check-release-binaries.mjs", []);
  assert.equal(none.code, 1);
  assert.match(none.out, /RELEASE_BINARY: no --artifact given/);
});

test("empty_symbol_listing_refused: an empty, stripped or unrelated listing proves nothing and fails", () => {
  for (const listing of ["", "\n", "nm: fin: no symbols\n", "0000000000001000 T _start\n0000000000002000 t deregister_tm_clones\n", "  100 | S_PUB32 [size = 40] `memcpy`\n"]) {
    const out = checkSymbols("target/release/fin-workers", listing, "nm");
    assert.equal(out.length, 1, JSON.stringify(listing));
    assert.match(out[0], /^RELEASE_BINARY: target\/release\/fin-workers symbol listing \(nm\) has no `fin_` or `main` symbol: stripped or empty, nothing to check$/);
  }
  // Either anchor is enough: a crate's own symbol (`fin_` in a demangled or mangled name) or `main`.
  assert.deepEqual(checkSymbols("a", "0000000000001000 T main\n", "nm"), []);
  assert.deepEqual(checkSymbols("a.so", "0000000000001000 t _ZN8fin_node7exports8register17h0123456789abcdefE\n", "nm"), []);
  assert.deepEqual(checkSymbols("a.so", "0000000000001000 T fin_node::exports::register\n", "nm"), []);
  // The H.26x finding still reports on its own listing; the anchor is not a way around it.
  assert.equal(checkSymbols("a", "0000000000001000 T cros_codecs::codec::h264::parser::Parser::parse_sps\n", "nm").length, 2);
});

test("an empty listing from the CLI fails: a fake nm that prints nothing", { skip: process.platform === "win32" }, () => {
  const root = fixtureRoot({ fin: "x" });
  // A stand-in `nm` that prints nothing, named by --nm.
  const nm = join(root, "nm");
  writeFileSync(nm, "#!/bin/sh\nexit 0\n");
  chmodSync(nm, 0o755);
  const r = runGate("./check-release-binaries.mjs", ["--platform", "darwin", "--nm", nm, "--artifact", join(root, "fin")]);
  assert.equal(r.code, 1);
  assert.match(r.out, /has no `fin_` or `main` symbol/);
});
