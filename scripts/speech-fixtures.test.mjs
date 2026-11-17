import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { archivePath, fetchFixtures } from "./speech-fixtures.mjs";
import { sha, tarGz } from "./archive-fixture.mjs";
import { fixtureRoot } from "./gate-helpers.mjs";

const CLIP = Buffer.from("fLaC fake clip");
const OTHER = Buffer.from("fLaC another clip");
const TRANS = "1089-134686-0000 HE HOPED THERE WOULD BE STEW FOR DINNER\n";
const base = "LibriSpeech/test-clean/1089/134686";

function archive() {
  return tarGz([
    { name: `${base}/1089-134686-0000.flac`, data: CLIP },
    { name: `${base}/1089-134686-0001.flac`, data: OTHER },
    { name: `${base}/1089-134686.trans.txt`, data: TRANS },
    { name: "LibriSpeech/LICENSE.TXT", data: "CC BY 4.0" },
  ]);
}

function lists(a, { archiveSha = sha(a), clipSha = sha(CLIP) } = {}) {
  const corpora = {
    corpora: [
      {
        id: "librispeech",
        licence: "CC-BY-4.0",
        archives: [{ name: "test-clean.tar.gz", url: "https://openslr.trmal.net/resources/12/test-clean.tar.gz", sha256: archiveSha, bytes: a.length }],
      },
    ],
  };
  const fixtures = {
    fixtures: [
      { id: "ls-0000", corpus: "librispeech", archive: "test-clean.tar.gz", member: `${base}/1089-134686-0000.flac`, sha256: clipSha, bytes: CLIP.length },
      { id: "ls-trans", corpus: "librispeech", archive: "test-clean.tar.gz", member: `${base}/1089-134686.trans.txt`, sha256: sha(TRANS), bytes: TRANS.length },
    ],
  };
  return { corpora, fixtures };
}

test("extracts_only_listed: the listed clips and transcript are written, every other member is not", async () => {
  const a = archive();
  const cache = join(fixtureRoot({}), "cache");
  let calls = 0;
  const fetchFn = async () => {
    calls++;
    return new Response(a);
  };
  const got = await fetchFixtures(lists(a), { cacheDir: cache, fetchFn });
  assert.equal(calls, 1, "one archive, fetched once for both files");
  assert.deepEqual(got.map((f) => f.id), ["ls-0000", "ls-trans"]);
  const files = join(cache, "files", "librispeech", base);
  assert.deepEqual(readdirSync(files).sort(), ["1089-134686-0000.flac", "1089-134686.trans.txt"]);
  assert.deepEqual(readFileSync(join(files, "1089-134686-0000.flac")), CLIP);
  assert.equal(existsSync(join(cache, "files", "librispeech", "LibriSpeech", "LICENSE.TXT")), false);
  // A second run finds the files by hash and downloads nothing.
  await fetchFixtures(lists(a), { cacheDir: cache, fetchFn: () => assert.fail("cached") });
});

test("refuses_hash_mismatch: an archive whose SHA-256 is not the pinned one is refused and deleted", async () => {
  const a = archive();
  const cache = join(fixtureRoot({}), "cache");
  const l = lists(a, { archiveSha: sha("another archive") });
  await assert.rejects(fetchFixtures(l, { cacheDir: cache, fetchFn: async () => new Response(a) }), /SHA-256 mismatch/);
  assert.equal(existsSync(join(cache, "files")), false);
  // The same for an archive already in the cache.
  const at = archivePath(cache, l.corpora.corpora[0].archives[0]);
  mkdirSync(join(cache, "archives"), { recursive: true });
  writeFileSync(at, a);
  await assert.rejects(fetchFixtures(l, { cacheDir: cache, fetchFn: () => assert.fail("cached") }), /SHA-256 mismatch/);
  assert.equal(existsSync(at), false);
});

test("a listed file with another SHA-256 inside a good archive is refused, nothing is left behind", async () => {
  const a = archive();
  const cache = join(fixtureRoot({}), "cache");
  await assert.rejects(fetchFixtures(lists(a, { clipSha: sha(OTHER) }), { cacheDir: cache, fetchFn: async () => new Response(a) }), /SHA-256 mismatch/);
  const files = join(cache, "files", "librispeech", base);
  assert.equal(existsSync(join(files, "1089-134686-0000.flac")), false);
  assert.equal(existsSync(join(files, "1089-134686.trans.txt")), false);
});

test("an archive without a pinned SHA-256 (owed) is never fetched", async () => {
  const a = archive();
  const l = lists(a);
  l.corpora.corpora[0].archives[0].sha256 = null;
  await assert.rejects(fetchFixtures(l, { cacheDir: join(fixtureRoot({}), "c"), fetchFn: () => assert.fail("no fetch") }), /no pinned SHA-256/);
});

test("a corpus id that is not a plain name is refused before anything is fetched", async () => {
  const a = archive();
  for (const id of ["../x", "a/b", "..", ""]) {
    const l = lists(a);
    l.corpora.corpora[0].id = id;
    l.fixtures.fixtures.forEach((f) => (f.corpus = id));
    await assert.rejects(fetchFixtures(l, { cacheDir: join(fixtureRoot({}), "c"), fetchFn: () => assert.fail("no fetch") }), /not a plain name/, id);
  }
});

test("an archive larger than its pinned bytes is refused", async () => {
  const a = archive();
  const l = lists(a);
  l.corpora.corpora[0].archives[0].bytes = a.length - 1;
  await assert.rejects(fetchFixtures(l, { cacheDir: join(fixtureRoot({}), "c"), fetchFn: async () => new Response(a) }), /more than the pinned/);
});

test("a fixture naming an unknown archive is refused", async () => {
  const a = archive();
  const l = lists(a);
  l.fixtures.fixtures[0].archive = "test-other.tar.gz";
  await assert.rejects(fetchFixtures(l, { cacheDir: join(fixtureRoot({}), "c"), fetchFn: () => assert.fail("no fetch") }), /test-other\.tar\.gz/);
});

test("the committed fixture list names only pinned archives and 64-hex hashes", () => {
  const read = (p) => JSON.parse(readFileSync(new URL(`../${p}`, import.meta.url), "utf8"));
  const corpora = read("testdata/speech-gate/corpora.json");
  const fixtures = read("testdata/speech-fixtures.json");
  assert.ok(fixtures.fixtures.length > 0);
  for (const f of fixtures.fixtures) {
    const c = corpora.corpora.find((x) => x.id === f.corpus);
    assert.ok(c, f.id);
    const ar = c.archives.find((x) => x.name === f.archive);
    assert.match(ar?.sha256 ?? "", /^[0-9a-f]{64}$/, `${f.id}: its archive is pinned`);
    assert.match(f.sha256, /^[0-9a-f]{64}$/, f.id);
  }
});
