import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { PLATFORMS, backupBase, hostPlatform, place, sources } from "./fetch-onnxruntime.mjs";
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
    libBytes: LIB.length,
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
  // The backup names no host: its base comes from the environment (#791).
  assert.deepEqual(p.backups, ["${FIN_ORT_BACKUP}/onnxruntime/${version}/${archive}"]);
});

const BACKUP = "https://forge.example/api/packages/acme/generic";
const withBackup = (platforms) => ({ ...pin(platforms), backups: ["${FIN_ORT_BACKUP}/onnxruntime/${version}/${archive}"] });

test("sources: GitHub first, then each backup with its base from the environment", () => {
  const e = entry(linuxArchive());
  assert.deepEqual(sources(withBackup({}), e, BACKUP), [e.url, `${BACKUP}/onnxruntime/1.31.0/${dir}.tgz`]);
  assert.deepEqual(sources(withBackup({}), e, undefined), [e.url], "no base: the backup is left out");
  assert.deepEqual(sources(pin({}), e, BACKUP), [e.url]);
});

test("backupBase: FIN_ORT_BACKUP, else the forge's generic registry for the owner of a remote on that forge", () => {
  assert.equal(backupBase({ FIN_ORT_BACKUP: "https://m.example/x/" }, []), "https://m.example/x");
  const env = { GITEA_INSTANCE_URL: "https://forge.example/" };
  assert.equal(backupBase(env, ["https://forge.example/acme/finisher.git"]), BACKUP);
  assert.equal(backupBase(env, ["https://user:secret@forge.example/acme/finisher.git"]), BACKUP);
  assert.equal(backupBase(env, ["git@forge.example:acme/finisher.git"]), BACKUP);
  assert.equal(backupBase(env, ["ssh://git@forge.example:2222/acme/finisher.git"]), BACKUP);
  assert.equal(backupBase(env, ["https://github.com/acme/finisher.git"]), undefined);
  assert.equal(backupBase({}, ["https://forge.example/acme/finisher.git"]), undefined);
  assert.equal(backupBase(env, ["forge.example:acme/finisher.git"]), BACKUP, "scp-style without a user");
  assert.equal(backupBase(env, ["git@Forge.Example:acme/finisher.git"]), BACKUP, "host case is ignored");
  assert.equal(backupBase({ GITEA_INSTANCE_URL: "forge.example" }, ["https://forge.example/acme/x.git"]), undefined, "an unusable forge URL gives no backup");
  const sub = { GITEA_INSTANCE_URL: "https://forge.example/gitea/" };
  assert.equal(backupBase(sub, ["https://forge.example/gitea/acme/finisher.git"]), "https://forge.example/gitea/api/packages/acme/generic");
  assert.equal(backupBase(sub, ["https://forge.example/acme/finisher.git"]), undefined, "a remote outside the forge's subpath");
  assert.equal(backupBase(sub, ["git@forge.example:acme/finisher.git"]), "https://forge.example/gitea/api/packages/acme/generic", "an ssh remote carries no subpath");
  assert.equal(backupBase(sub, ["ssh://git@forge.example/acme/finisher.git"]), "https://forge.example/gitea/api/packages/acme/generic");
  assert.throws(() => backupBase({ FIN_ORT_BACKUP: "file:///x" }, []), /http\(s\)/);
  // A base carrying a secret is refused before any URL or message is made from it.
  assert.throws(() => backupBase({ FIN_ORT_BACKUP: "https://u:tok@m.example/x" }, []), /no credentials/);
  assert.throws(() => backupBase({ FIN_ORT_BACKUP: "https://m.example/x?token=t" }, []), /no credentials, query/);
});

test("sources: only the three known placeholders are filled", () => {
  const e = entry(linuxArchive());
  const p = { ...pin({}), backups: ["${FIN_ORT_BACKUP}/${constructor}/${archive}"] };
  assert.deepEqual(sources(p, e, BACKUP), [e.url]);
});

test("a cached archive is verified, never fetched from any source; a bad one is deleted", async () => {
  const good = linuxArchive();
  const root = fixtureRoot({});
  const cache = join(root, "c");
  mkdirSync(cache, { recursive: true });
  writeFileSync(join(cache, `${dir}.tgz`), good);
  const p = withBackup({ "linux-x64": entry(good) });
  await place(p, "linux-x64", { cacheDir: cache, outDir: join(root, "o"), fetchFn: noFetch, backup: BACKUP });
  writeFileSync(join(cache, `${dir}.tgz`), Buffer.alloc(good.length, 1));
  await assert.rejects(place(p, "linux-x64", { cacheDir: cache, outDir: join(root, "o2"), fetchFn: noFetch, backup: BACKUP }), /SHA-256 mismatch/);
  assert.equal(existsSync(join(cache, `${dir}.tgz`)), false);
});

test("GitHub serving other bytes or an error is reported when the backup serves the pin", async () => {
  const good = linuxArchive();
  for (const github of [() => new Response(Buffer.alloc(good.length, 7)), () => new Response("", { status: 500 })]) {
    const root = fixtureRoot({});
    const warned = [];
    const fetchFn = async (url) => (url.startsWith(BACKUP) ? new Response(good) : github());
    await place(withBackup({ "linux-x64": entry(good) }), "linux-x64", { cacheDir: join(root, "c"), outDir: join(root, "o"), fetchFn, backup: BACKUP, warn: (m) => warned.push(m) });
    assert.equal(warned.length, 1);
    assert.match(warned[0], /github\.com.*(SHA-256 mismatch|HTTP 500).*later source/);
  }
});

test("no GitHub archive: the backup serves the same pinned bytes (#791)", async () => {
  const good = linuxArchive();
  const root = fixtureRoot({});
  const asked = [];
  const fetchFn = async (url) => {
    asked.push(url);
    return url.startsWith(BACKUP) ? new Response(good) : new Response("Not Found", { status: 404 });
  };
  const out = join(root, "out");
  await place(withBackup({ "linux-x64": entry(good) }), "linux-x64", { cacheDir: join(root, "c"), outDir: out, fetchFn, backup: BACKUP, warn: () => {} });
  assert.deepEqual(asked, [entry(good).url, `${BACKUP}/onnxruntime/1.31.0/${dir}.tgz`]);
  assert.deepEqual(readFileSync(join(out, "linux-x64", "libonnxruntime.so.1.31.0")), LIB);
});

test("a backup whose bytes differ from the pin is refused like GitHub's; every source's failure is reported", async () => {
  const good = linuxArchive();
  const root = fixtureRoot({});
  const fetchFn = async (url) => (url.startsWith(BACKUP) ? new Response(Buffer.alloc(good.length, 7)) : new Response("", { status: 404 }));
  const p = withBackup({ "linux-x64": entry(good) });
  await assert.rejects(place(p, "linux-x64", { cacheDir: join(root, "c"), outDir: join(root, "o"), fetchFn, backup: BACKUP, warn: () => {} }), (e) => /HTTP 404/.test(e.message) && /SHA-256 mismatch/.test(e.message));
  assert.equal(existsSync(join(root, "o", "linux-x64")), false);
  assert.equal(existsSync(join(root, "c", `${dir}.tgz`)), false);
  // No base: the error says how to give one.
  await assert.rejects(place(p, "linux-x64", { cacheDir: join(root, "c"), outDir: join(root, "o"), fetchFn }), /FIN_ORT_BACKUP/);
});

// NuGet's Microsoft.ML.OnnxRuntime (#228): the last source, trusted through the pinned libSha256.
const NUGET = "https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/1.31.0/microsoft.ml.onnxruntime.1.31.0.nupkg";
const NUPKG = "microsoft.ml.onnxruntime.1.31.0.nupkg";
const nugetPin = (platforms, extra = {}) => ({
  ...withBackup(platforms),
  nuget: {
    url: NUGET,
    file: NUPKG,
    maxBytes: 1 << 20,
    notices: { LICENSE: { sha256: sha(LICENSE), bytes: LICENSE.length }, "ThirdPartyNotices.txt": { sha256: sha(NOTICES), bytes: NOTICES.length } },
    libs: { "linux-x64": "runtimes/linux-x64/native/libonnxruntime.so", "win32-x64": "runtimes/win-x64/native/onnxruntime.dll" },
    refused: { "darwin-arm64": "osx-arm64 is another build (#791)" },
    ...extra,
  },
});
function nupkg({ lib = LIB, libEntry = { data: lib }, notice = { data: LICENSE }, more = [] } = {}) {
  return zip([
    { name: "_rels/.rels", data: "<rels/>" },
    { name: "runtimes/linux-x64/native/libonnxruntime.so", ...libEntry },
    { name: "runtimes/linux-x64/native/libonnxruntime_providers_shared.so", data: "shared" },
    { name: "runtimes/osx-arm64/native/libonnxruntime.dylib", data: "signed dylib" },
    // Never inflated: only the listed entries are read.
    { name: "runtimes/win-arm64/native/onnxruntime.dll", comp: Buffer.from("corrupt deflate") },
    { name: "LICENSE", ...notice },
    { name: "ThirdPartyNotices.txt", data: NOTICES },
    ...more,
  ]);
}
/** A response as `fetch` gives it, ending at `url` (after any redirects). */
const at = (url, body, init) => {
  const res = new Response(body, init);
  Object.defineProperty(res, "url", { value: url });
  return res;
};
const served = (pkg, asked = [], finalUrl = NUGET) => async (url) => {
  asked.push(url);
  return url === NUGET ? at(finalUrl, pkg) : at(url, "Not Found", { status: 404 });
};

test("sources in order: GitHub, then the forge backup, then NuGet; NuGet's verified library is placed as the archive's", async () => {
  const good = linuxArchive();
  const root = fixtureRoot({});
  const out = join(root, "out");
  const asked = [];
  const warned = [];
  const placed = await place(nugetPin({ "linux-x64": entry(good) }), "linux-x64", { cacheDir: join(root, "c"), outDir: out, fetchFn: served(nupkg(), asked), backup: BACKUP, warn: (m) => warned.push(m) });
  assert.deepEqual(asked, [entry(good).url, `${BACKUP}/onnxruntime/1.31.0/${dir}.tgz`, NUGET]);
  // The layout the archive gives: the pin's library name, its notices, onnxruntime.json.
  assert.deepEqual(readdirSync(join(out, "linux-x64")).sort(), ["LICENSE", "ThirdPartyNotices.txt", "libonnxruntime.so.1.31.0", "onnxruntime.json"]);
  assert.deepEqual(readFileSync(join(out, "linux-x64", "libonnxruntime.so.1.31.0")), LIB);
  assert.equal(placed.lib, join(out, "linux-x64", "libonnxruntime.so.1.31.0"));
  const meta = JSON.parse(readFileSync(join(out, "linux-x64", "onnxruntime.json"), "utf8"));
  assert.deepEqual(meta, { version: "1.31.0", apiVersion: 31, platform: "linux-x64", lib: "libonnxruntime.so.1.31.0", sha256: sha(LIB) });
  assert.equal(warned.length, 2, "each failed source is reported");
  assert.match(warned.join("\n"), /HTTP 404.*NuGet/s);
});

test("NuGet needs no FIN_ORT_BACKUP and no forge (GitHub CI); a cached package is reused, never fetched again", async () => {
  const good = linuxArchive();
  const root = fixtureRoot({});
  const asked = [];
  const p = nugetPin({ "win32-x64": entry(good, { lib: "onnxruntime-win-x64-1.31.0/lib/onnxruntime.dll", name: "onnxruntime-win-x64-1.31.0.zip" }) });
  const pkg = zip([{ name: "runtimes/win-x64/native/onnxruntime.dll", data: LIB }, { name: "LICENSE", data: LICENSE }, { name: "ThirdPartyNotices.txt", data: NOTICES }]);
  await place(p, "win32-x64", { cacheDir: join(root, "c"), outDir: join(root, "o"), fetchFn: served(pkg, asked), warn: () => {} });
  assert.deepEqual(asked, [p.platforms["win32-x64"].url, NUGET]);
  assert.deepEqual(readdirSync(join(root, "o", "win32-x64")).sort(), ["LICENSE", "ThirdPartyNotices.txt", "onnxruntime.dll", "onnxruntime.json"]);
  const again = [];
  await place(p, "win32-x64", { cacheDir: join(root, "c"), outDir: join(root, "o2"), fetchFn: served(pkg, again), warn: () => {} });
  assert.deepEqual(again, [p.platforms["win32-x64"].url], "the cached package is read, not downloaded");
});

test("a NuGet library whose SHA-256 is not the pinned libSha256 is refused; nothing is placed and the package is deleted", async () => {
  const good = linuxArchive();
  const root = fixtureRoot({});
  const evil = Buffer.alloc(LIB.length, 9); // same size, other bytes
  await assert.rejects(
    place(nugetPin({ "linux-x64": entry(good) }), "linux-x64", { cacheDir: join(root, "c"), outDir: join(root, "o"), fetchFn: served(nupkg({ lib: evil })), warn: () => {} }),
    (e) => /HTTP 404/.test(e.message) && /NuGet.*SHA-256 mismatch/.test(e.message),
  );
  assert.equal(existsSync(join(root, "o", "linux-x64")), false);
  assert.equal(existsSync(join(root, "c", NUPKG)), false);
  // A notice that is not the pinned one is refused too.
  await assert.rejects(
    place(nugetPin({ "linux-x64": entry(good) }, { notices: { LICENSE: { sha256: sha("other"), bytes: LICENSE.length }, "ThirdPartyNotices.txt": { sha256: sha(NOTICES), bytes: NOTICES.length } } }), "linux-x64", { cacheDir: join(root, "c"), outDir: join(root, "o"), fetchFn: served(nupkg()), warn: () => {} }),
    /NuGet.*LICENSE: SHA-256 mismatch/,
  );
  assert.equal(existsSync(join(root, "o", "linux-x64")), false);
});

test("darwin-arm64 is refused from NuGet (osx-arm64 there is another build than the pin's, #791); the package is never fetched", async () => {
  const good = linuxArchive();
  const root = fixtureRoot({});
  const asked = [];
  const e = entry(good, { lib: "onnxruntime-osx-arm64-1.31.0/lib/libonnxruntime.1.31.0.dylib", name: "onnxruntime-osx-arm64-1.31.0.tgz" });
  await assert.rejects(place(nugetPin({ "darwin-arm64": e }), "darwin-arm64", { cacheDir: join(root, "c"), outDir: join(root, "o"), fetchFn: served(nupkg(), asked), warn: () => {} }), /NuGet: darwin-arm64 is refused: osx-arm64 is another build/);
  assert.deepEqual(asked, [e.url]);
  assert.equal(existsSync(join(root, "o", "darwin-arm64")), false);
  // Even a package naming it is read only through the pin: the pinned libSha256 decides.
  const named = nugetPin({ "darwin-arm64": e }, { libs: { "darwin-arm64": "runtimes/osx-arm64/native/libonnxruntime.dylib" }, refused: {} });
  await assert.rejects(place(named, "darwin-arm64", { cacheDir: join(root, "c"), outDir: join(root, "o"), fetchFn: served(nupkg()), warn: () => {} }), /SHA-256 mismatch/);
});

test("a package with a path-traversal entry is refused whole; nothing is written", async () => {
  const good = linuxArchive();
  for (const name of ["../../evil.so", "/tmp/evil.so"]) {
    const root = fixtureRoot({});
    await assert.rejects(
      place(nugetPin({ "linux-x64": entry(good) }), "linux-x64", { cacheDir: join(root, "c"), outDir: join(root, "o"), fetchFn: served(nupkg({ more: [{ name, data: "evil" }] })), warn: () => {} }),
      /NuGet.*unsafe entry name/,
      name,
    );
    assert.equal(existsSync(join(root, "o", "linux-x64")), false);
    assert.equal(existsSync(join(root, "c", NUPKG)), false);
  }
});

test("the committed pin's NuGet fallback: the three verified platforms, darwin-arm64 refused, the notices NuGet ships", () => {
  const p = JSON.parse(readFileSync(new URL("../third_party/onnxruntime.json", import.meta.url), "utf8"));
  assert.equal(p.nuget.url, `https://api.nuget.org/v3-flatcontainer/microsoft.ml.onnxruntime/${p.version}/microsoft.ml.onnxruntime.${p.version}.nupkg`);
  assert.deepEqual(Object.keys(p.nuget.libs).sort(), ["linux-arm64", "linux-x64", "win32-x64"]);
  assert.match(p.nuget.refused["darwin-arm64"], /#791/);
  // NuGet's LICENSE and ThirdPartyNotices.txt are the Windows archive's (CRLF).
  const w = p.platforms["win32-x64"].notices;
  assert.deepEqual(p.nuget.notices, { LICENSE: { sha256: w["onnxruntime-win-x64-1.31.0/LICENSE"], bytes: 1094 }, "ThirdPartyNotices.txt": { sha256: w["onnxruntime-win-x64-1.31.0/ThirdPartyNotices.txt"], bytes: 344457 } });
});

/** place() through NuGet only (GitHub 404, no backup); resolves to the error or undefined. */
async function viaNuget(fetchFn, extra) {
  const root = fixtureRoot({});
  const err = await place(nugetPin({ "linux-x64": entry(linuxArchive()) }, extra), "linux-x64", { cacheDir: join(root, "c"), outDir: join(root, "o"), fetchFn, warn: () => {} }).then(
    () => undefined,
    (e) => e,
  );
  return { err, root, placed: existsSync(join(root, "o", "linux-x64")), cached: existsSync(join(root, "c", NUPKG)) };
}

test("NuGet: a library listed twice, declaring more than libBytes, or inflating past them (a deflate bomb) is refused", async () => {
  const big = Buffer.alloc(8 << 20); // compresses to a few kB
  const cases = [
    [{ more: [{ name: "runtimes/linux-x64/native/libonnxruntime.so", data: LIB }] }, /appears twice/],
    [{ libEntry: { data: Buffer.concat([LIB, Buffer.from("x")]) } }, /more than the pinned \d+ bytes/],
    [{ libEntry: { data: big, size: LIB.length } }, /more than the pinned \d+ bytes/],
  ];
  for (const [pkg, why] of cases) {
    const r = await viaNuget(served(nupkg(pkg)));
    assert.match(r.err?.message ?? "accepted", why);
    assert.match(r.err.message, /NuGet/);
    assert.equal(r.placed, false);
    assert.equal(r.cached, false);
  }
});

test("NuGet: a notice past its pinned bytes, declared or inflated, is refused before its hash", async () => {
  const big = Buffer.alloc(8 << 20);
  for (const notice of [{ data: LICENSE + "x" }, { data: big, size: LICENSE.length }]) {
    const r = await viaNuget(served(nupkg({ notice })));
    assert.match(r.err?.message ?? "accepted", /LICENSE: more than the pinned \d+ bytes/);
    assert.equal(r.placed, false);
  }
});

test("NuGet: a download that ends anywhere but https://api.nuget.org is refused; nothing is kept", async () => {
  for (const final of ["http://api.nuget.org/x.nupkg", "https://evil.example/x.nupkg", "https://api.nuget.org.evil.example/x.nupkg"]) {
    const r = await viaNuget(served(nupkg(), [], final));
    assert.match(r.err?.message ?? "accepted", /NuGet.*redirected to/, final);
    assert.equal(r.placed, false, final);
    assert.equal(r.cached, false, final);
  }
});
