import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { PLATFORMS, hostPlatform, place } from "./fetch-onnxruntime.mjs";
import { sha, tarGz, zip } from "./archive-fixture.mjs";
import { fixtureRoot } from "./gate-helpers.mjs";

const LIB = Buffer.from("\x7fELF fake onnxruntime");
const LICENSE = "MIT License\n\nCopyright (c) Microsoft Corporation\n";
const NOTICES = "THIRD PARTY SOFTWARE NOTICES AND INFORMATION\n";
const dir = "onnxruntime-linux-x64-1.31.0";

function linuxArchive() {
  return tarGz([
    { name: `${dir}/`, type: "5" },
    { name: `${dir}/lib/libonnxruntime.so.1.31.0`, data: LIB },
    { name: `${dir}/lib/libonnxruntime.so`, type: "2" },
    { name: `${dir}/lib/libonnxruntime_providers_shared.so`, data: "shared" },
    { name: `${dir}/include/onnxruntime_c_api.h`, data: "/* header */" },
    { name: `${dir}/LICENSE`, data: LICENSE },
    { name: `${dir}/ThirdPartyNotices.txt`, data: NOTICES },
    { name: `${dir}/Privacy.md`, data: "privacy" },
  ]);
}

function entry(archive, { lib = `${dir}/lib/libonnxruntime.so.1.31.0`, name = `${dir}.tgz` } = {}) {
  return {
    archive: name,
    url: `https://github.com/microsoft/onnxruntime/releases/download/v1.31.0/${name}`,
    sha256: sha(archive),
    bytes: archive.length,
    lib,
    libSha256: sha(LIB),
    notices: { [`${lib.split("/")[0]}/LICENSE`]: sha(LICENSE), [`${lib.split("/")[0]}/ThirdPartyNotices.txt`]: sha(NOTICES) },
  };
}

const pin = (platforms) => ({ version: "1.31.0", apiVersion: 31, platforms });
const noFetch = () => assert.fail("no download expected: the archive is in the cache");

test("hash_mismatch_refuses: a cached archive with another SHA-256 is refused, deleted and nothing is placed", async () => {
  const good = linuxArchive();
  const root = fixtureRoot({});
  const cache = join(root, "cache");
  const out = join(root, "out");
  const evil = tarGz([{ name: `${dir}/lib/libonnxruntime.so.1.31.0`, data: "evil" }]);
  mkdirSync(cache, { recursive: true });
  writeFileSync(join(cache, `${dir}.tgz`), evil);
  await assert.rejects(place(pin({ "linux-x64": entry(good) }), "linux-x64", { cacheDir: cache, outDir: out, fetchFn: noFetch }), /SHA-256 mismatch/);
  assert.equal(existsSync(join(cache, `${dir}.tgz`)), false, "the mismatching archive is deleted");
  assert.equal(existsSync(join(out, "linux-x64")), false);
});

test("a download whose body has another SHA-256 is refused before anything is extracted", async () => {
  const good = linuxArchive();
  const root = fixtureRoot({});
  // Same length as the pinned archive, other bytes: the size check passes, the hash does not.
  const fetchFn = async () => new Response(Buffer.alloc(good.length, 7));
  await assert.rejects(place(pin({ "linux-x64": entry(good) }), "linux-x64", { cacheDir: join(root, "c"), outDir: join(root, "o"), fetchFn }), /SHA-256 mismatch/);
  assert.equal(existsSync(join(root, "o", "linux-x64")), false);
});

test("extracts_only_the_library_and_notices: headers, other libraries, symlinks and docs are never written", async () => {
  const good = linuxArchive();
  const root = fixtureRoot({});
  const out = join(root, "out");
  const fetchFn = async (url) => {
    assert.equal(url, entry(good).url);
    return new Response(good);
  };
  const placed = await place(pin({ "linux-x64": entry(good) }), "linux-x64", { cacheDir: join(root, "cache"), outDir: out, fetchFn });
  assert.deepEqual(readdirSync(join(out, "linux-x64")).sort(), ["LICENSE", "ThirdPartyNotices.txt", "libonnxruntime.so.1.31.0", "onnxruntime.json"]);
  assert.deepEqual(readFileSync(join(out, "linux-x64", "libonnxruntime.so.1.31.0")), LIB);
  assert.equal(placed.lib, join(out, "linux-x64", "libonnxruntime.so.1.31.0"));
  const meta = JSON.parse(readFileSync(join(out, "linux-x64", "onnxruntime.json"), "utf8"));
  assert.deepEqual(meta, { version: "1.31.0", apiVersion: 31, platform: "linux-x64", lib: "libonnxruntime.so.1.31.0", sha256: sha(LIB) });
});

test("the Windows zip is read through its central directory, the library only", async () => {
  const wdir = "onnxruntime-win-x64-1.31.0";
  const archive = zip([
    { name: `${wdir}/lib/onnxruntime.dll`, data: LIB },
    { name: `${wdir}/lib/onnxruntime.pdb`, data: "symbols" },
    { name: `${wdir}/lib/onnxruntime_providers_shared.dll`, data: "shared" },
    { name: `${wdir}/LICENSE`, data: LICENSE },
    { name: `${wdir}/ThirdPartyNotices.txt`, data: NOTICES },
  ]);
  const root = fixtureRoot({});
  const out = join(root, "out");
  const e = entry(archive, { lib: `${wdir}/lib/onnxruntime.dll`, name: `${wdir}.zip` });
  await place(pin({ "win32-x64": e }), "win32-x64", { cacheDir: join(root, "c"), outDir: out, fetchFn: async () => new Response(archive) });
  assert.deepEqual(readdirSync(join(out, "win32-x64")).sort(), ["LICENSE", "ThirdPartyNotices.txt", "onnxruntime.dll", "onnxruntime.json"]);
});

test("a library whose bytes differ from the pinned libSha256 is refused and removed", async () => {
  const good = linuxArchive();
  const root = fixtureRoot({});
  const out = join(root, "out");
  const e = { ...entry(good), libSha256: sha("another build") };
  await assert.rejects(place(pin({ "linux-x64": e }), "linux-x64", { cacheDir: join(root, "c"), outDir: out, fetchFn: async () => new Response(good) }), /SHA-256 mismatch/);
  assert.equal(existsSync(join(out, "linux-x64", "libonnxruntime.so.1.31.0")), false);
});

test("the four platforms and the host's name", () => {
  assert.deepEqual(PLATFORMS, ["darwin-arm64", "linux-arm64", "linux-x64", "win32-x64"]);
  assert.equal(hostPlatform("linux", "x64"), "linux-x64");
  assert.equal(hostPlatform("darwin", "x64"), undefined);
});

test("the committed pin names the four platforms with their archives", () => {
  const p = JSON.parse(readFileSync(new URL("../third_party/onnxruntime.json", import.meta.url), "utf8"));
  assert.deepEqual(Object.keys(p.platforms).sort(), PLATFORMS);
  for (const [k, v] of Object.entries(p.platforms)) {
    assert.match(v.sha256, /^[0-9a-f]{64}$/, k);
    assert.ok(v.url.startsWith(`https://github.com/microsoft/onnxruntime/releases/download/v${p.version}/`), k);
  }
});
