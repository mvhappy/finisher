import { test } from "node:test";
import assert from "node:assert/strict";
import { checkAges, hfLicence, httpSource } from "./check-model-age.mjs";

const C1 = "1".repeat(40);
const C2 = "2".repeat(40);
const C3 = "3".repeat(40);
const H = (c) => c.repeat(64);
const NOW = new Date("2026-11-16T12:00:00Z");
const OLD = "2026-09-23T11:31:26Z";
const at = (v) => v.join("\n");

const upstream = () => ({
  id: "silero-vad",
  source: "upstream",
  upstream: { host: "github", repo: "snakers4/silero-vad", commit: C1 },
  licenceReadAt: { commit: C1, date: "2026-11-16", licence: "MIT" },
  license: "MIT",
  commitDate: OLD,
});
const pending = () => ({
  id: "parakeet-tdt-0.6b-v2",
  source: "converted",
  upstream: { host: "huggingface", repo: "nvidia/parakeet-tdt-0.6b-v2", commit: C2 },
  licenceReadAt: { commit: C2, date: "2026-11-16", licence: "CC-BY-4.0" },
  license: "CC-BY-4.0",
  commitDate: null,
  conversion: { state: "pendingPublication", upstreamCommit: C2, published: null },
});
const published = (date = "2026-11-01T00:00:00Z") => ({
  ...pending(),
  commitDate: date,
  conversion: { state: "published", upstreamCommit: C2, published: { host: "huggingface", repo: "finisher-models/parakeet-onnx", commit: C3 } },
});

const ort = () => ({
  version: "1.31.0",
  tag: "v1.31.0",
  releaseDate: "2026-10-09T04:51:32Z",
  platforms: { "linux-x64": { archive: "onnxruntime-linux-x64-1.31.0.tgz", sha256: H("a") } },
});

/** A fake host API: `dates` and `licences` keyed by commit; the ORT release. */
function source({ dates = {}, licences = {}, release, packageDate = null } = {}) {
  return {
    async commitDate({ commit }) {
      return dates[commit] ?? null;
    },
    async licenceAt({ commit }) {
      return licences[commit] ?? null;
    },
    async release() {
      return release === undefined ? { publishedAt: "2026-10-09T04:51:32Z", assets: { "onnxruntime-linux-x64-1.31.0.tgz": H("a") } } : release;
    },
    async packageDate() {
      return packageDate;
    },
  };
}
const good = () => source({ dates: { [C1]: OLD, [C2]: "2026-06-29T19:00:21Z", [C3]: "2026-11-01T00:00:00Z" }, licences: { [C1]: "MIT", [C2]: "CC-BY-4.0", [C3]: "CC-BY-4.0" } });
const run = (models, src = good(), extra = {}) => checkAges({ locks: [{ path: "speech/models.lock.json", lock: { models } }], ort: ort(), corpora: { corpora: [] }, ...extra }, src, { now: NOW });

test("an old upstream row, an old published conversion and the ORT release pass", async () => {
  assert.deepEqual(await run([upstream(), published()]), []);
});

test("young_commit_fails: an upstream commit under 7 days old", async () => {
  const src = good();
  const young = "2026-11-12T00:00:00Z";
  const s = { ...src, commitDate: async (r) => (r.commit === C1 ? young : src.commitDate(r)) };
  const r = upstream();
  r.commitDate = young;
  assert.match(at(await run([r], s)), /MODEL_AGE_YOUNG: silero-vad: snakers4\/silero-vad@1{40}/);
});

test("missing_date_fails: no date from the host fails closed, so does a host error", async () => {
  const s = good();
  assert.match(at(await run([upstream()], { ...s, commitDate: async () => null })), /MODEL_AGE_NO_DATE: silero-vad/);
  assert.match(at(await run([upstream()], { ...s, commitDate: async () => { throw new Error("HTTP 503"); } })), /MODEL_AGE_NO_DATE: silero-vad: .*HTTP 503/);
});

test("a recorded commitDate that is not the host's date is refused", async () => {
  const r = upstream();
  r.commitDate = "2026-09-01T00:00:00Z";
  assert.match(at(await run([r])), /MODEL_AGE_DATE: silero-vad/);
});

test("own_republish_young_passes: our conversion's published commit has no age rule (owner, 2026-11-28); its upstream pin keeps it", async () => {
  const young = "2026-11-14T00:00:00Z";
  const s = good();
  const src = { ...s, commitDate: async (r) => (r.commit === C3 ? young : s.commitDate(r)) };
  assert.deepEqual(await run([published(young)], src), []);
  // The recorded commitDate must still be the host's.
  assert.match(at(await run([published("2026-09-01T00:00:00Z")], src)), /MODEL_AGE_DATE: parakeet-tdt-0.6b-v2/);
  // The upstream source pin stays under the 7-day rule.
  const upYoung = { ...s, commitDate: async (r) => (r.commit === C3 ? young : young) };
  assert.match(at(await run([published(young)], upYoung)), /MODEL_AGE_YOUNG: parakeet-tdt-0.6b-v2: (?!finisher-models)/);
});

test("pending_publication_fails: a converted model not yet published can never pass the age gate", async () => {
  assert.match(at(await run([pending()])), /MODEL_AGE_UNPUBLISHED: parakeet-tdt-0.6b-v2/);
});

test("licence_changed_at_commit_fails: the host's licence at the pinned commit differs from the one read", async () => {
  const s = good();
  const src = { ...s, licenceAt: async (r) => (r.commit === C2 ? "other:nvidia-open-model-license" : s.licenceAt(r)) };
  assert.match(at(await run([published()], src)), /MODEL_AGE_LICENCE: parakeet-tdt-0.6b-v2: .*nvidia-open-model-license/);
  assert.match(at(await run([upstream()], { ...s, licenceAt: async () => null })), /MODEL_AGE_LICENCE: silero-vad/);
  // The published repository's card must carry the upstream licence too.
  const pub = { ...s, licenceAt: async (r) => (r.commit === C3 ? "MIT" : s.licenceAt(r)) };
  assert.match(at(await run([published()], pub)), /MODEL_AGE_LICENCE: parakeet-tdt-0.6b-v2: finisher-models/);
});

test("the ORT release: too young, a missing release, or an asset digest that differs", async () => {
  const g = good();
  const withRelease = (release) => ({ ...g, release: async () => release });
  assert.match(at(await run([], withRelease({ publishedAt: "2026-11-13T09:36:22Z", assets: { "onnxruntime-linux-x64-1.31.0.tgz": H("a") } }))), /ORT_AGE/);
  assert.match(at(await run([], withRelease(null))), /ORT_AGE: .*no release/);
  assert.match(at(await run([], withRelease({ publishedAt: "2026-10-09T04:51:32Z", assets: { "onnxruntime-linux-x64-1.31.0.tgz": H("b") } }))), /ORT_ASSET: linux-x64/);
  assert.match(at(await run([], withRelease({ publishedAt: "2026-10-09T04:51:32Z", assets: {} }))), /ORT_ASSET: linux-x64/);
});

test("corpora: a release date under 7 days old or missing fails", async () => {
  const corpora = { corpora: [{ id: "cv", releaseDate: "2026-11-15" }, { id: "x" }, { id: "ls", releaseDate: "2015-04-19" }] };
  const out = at(await run([], good(), { corpora }));
  assert.match(out, /CORPUS_AGE: cv/);
  assert.match(out, /CORPUS_AGE: x/);
  assert.doesNotMatch(out, /CORPUS_AGE: ls/);
});

test("hfLicence reads the card's YAML licence tag; `other` keeps its name", () => {
  assert.equal(hfLicence("---\nlanguage:\n- en\nlicense: cc-by-4.0\n---\n# x"), "CC-BY-4.0");
  assert.equal(hfLicence("---\nlicense: mit\n---\n"), "MIT");
  assert.equal(hfLicence("---\nlicense: apache-2.0\n---\n"), "Apache-2.0");
  assert.equal(hfLicence("---\nlicense: other\nlicense_name: nvidia-open-model-license\n---\n"), "other:nvidia-open-model-license");
  assert.equal(hfLicence("# no front matter\nlicense: mit\n"), null);
});

test("no GitHub release page: the ORT age comes from the package registries' publish date (#791)", async () => {
  const g = good();
  const gone = (packageDate) => ({ ...g, release: async () => null, packageDate: async () => packageDate });
  assert.deepEqual(await run([], gone({ publishedAt: "2026-10-09T04:38:14.1Z", from: "NuGet" })), []);
  assert.match(at(await run([], gone({ publishedAt: "2026-11-13T09:36:22Z", from: "NuGet" }))), /ORT_AGE: 1\.31\.0: published 2026-11-13T09:36:22Z on NuGet, need >= 7 days/);
  assert.match(at(await run([], gone(null))), /ORT_AGE: 1\.31\.0: no release on GitHub, and neither NuGet nor PyPI gives a publish date/);
  const broken = { ...g, release: async () => null, packageDate: async () => { throw new Error("pypi.org: HTTP 503"); } };
  assert.match(at(await run([], broken)), /ORT_AGE: 1\.31\.0: .*HTTP 503/);
  // A GitHub error that is not a missing page still fails closed, without asking the registries.
  const down = { ...g, release: async () => { throw new Error("api.github.com: HTTP 502"); }, packageDate: async () => assert.fail("not asked") };
  assert.match(at(await run([], down)), /ORT_AGE: 1\.31\.0: api\.github\.com: HTTP 502/);
});

/** A fetch over a fixed URL → [status, JSON body] table; any other URL is a 404. */
const table = (rows) => async (url) => {
  const r = rows[url];
  return r ? new Response(JSON.stringify(r[1]), { status: r[0] }) : new Response("{}", { status: 404 });
};
const NUGET = "https://api.nuget.org/v3/registration5-semver1/microsoft.ml.onnxruntime/1.31.0.json";
const PYPI = "https://pypi.org/pypi/onnxruntime/1.31.0/json";

test("packageDate: NuGet's listed version first, else PyPI's earliest unyanked upload", async () => {
  const pypi = [200, { info: { yanked: false }, urls: [{ upload_time_iso_8601: "2026-10-09T04:20:00Z" }, { upload_time_iso_8601: "2026-10-09T04:18:03.504315Z" }] }];
  const date = (rows) => httpSource(table(rows), {}).packageDate("1.31.0");
  assert.deepEqual(await date({ [NUGET]: [200, { published: "2026-10-09T04:38:14.1+00:00", listed: true }], [PYPI]: pypi }), { publishedAt: "2026-10-09T04:38:14.1+00:00", from: "NuGet" });
  assert.deepEqual(await date({ [PYPI]: pypi }), { publishedAt: "2026-10-09T04:18:03.504315Z", from: "PyPI" });
  assert.deepEqual(await date({ [NUGET]: [200, { published: "2026-10-09T04:38:14Z", listed: false }], [PYPI]: pypi }), { publishedAt: "2026-10-09T04:18:03.504315Z", from: "PyPI" });
  assert.equal(await date({ [PYPI]: [200, { info: { yanked: true }, urls: pypi[1].urls }] }), null);
  assert.equal(await date({}), null);
  await assert.rejects(date({ [NUGET]: [503, {}] }), /api\.nuget\.org.*HTTP 503/);
  await assert.rejects(date({ [PYPI]: [503, {}] }), /pypi\.org.*HTTP 503/);
  assert.deepEqual(await date({ [NUGET]: [200, { listed: true }], [PYPI]: pypi }), { publishedAt: "2026-10-09T04:18:03.504315Z", from: "PyPI" }, "no NuGet date: PyPI's");
});

// Decision 25: a model we train ourselves; the published commit is its clock and licence source.
const C4 = "4".repeat(40);
const trainedPending = () => ({
  id: "boundary-start-v1",
  source: "trained",
  license: "MIT",
  training: { state: "pendingPublication", data: ["librispeech"], tools: { xgboost: "3.1.1" } },
});
const FILE_URL = `https://huggingface.co/finisher-editor/boundary-v1/resolve/${C4}/boundary-start-v1.bin`;
const trainedPublished = (date = OLD) => ({
  ...trainedPending(),
  commitDate: date,
  files: [{ name: "boundary-start-v1.bin", sha256: H("b"), bytes: 417476, url: FILE_URL }],
  training: { ...trainedPending().training, state: "published", published: { host: "huggingface", repo: "finisher-editor/boundary-v1", commit: C4 } },
});
/** The published file as the host reports it: the row's by default. */
const trainedSrc = (date = OLD, licence = "MIT", file = { sha256: H("b"), size: 417476 }) => {
  const s = good();
  return {
    ...s,
    commitDate: async (r) => (r.commit === C4 ? date : s.commitDate(r)),
    licenceAt: async (r) => (r.commit === C4 ? licence : s.licenceAt(r)),
    fileAt: async (r) => (r.commit === C4 && r.repo === "finisher-editor/boundary-v1" && r.path === "boundary-start-v1.bin" ? file : null),
  };
};

test("trained_pending_fails: a trained model not yet published can never pass the age gate", async () => {
  assert.match(at(await run([trainedPending()], trainedSrc())), /MODEL_AGE_UNPUBLISHED: boundary-start-v1: the trained model is not published yet \(training pendingPublication\)/);
  assert.match(at(await run([{ ...trainedPending(), training: undefined }], trainedSrc())), /MODEL_AGE_UNPUBLISHED: boundary-start-v1: .*training missing/);
});

test("trained_published_young_passes: our own trained model has no age rule (owner, 2026-11-28)", async () => {
  const young = "2026-11-14T00:00:00Z";
  assert.deepEqual(await run([trainedPublished(young)], trainedSrc(young)), []);
  // The recorded commitDate must be the host's.
  assert.match(at(await run([trainedPublished("2026-09-01T00:00:00Z")], trainedSrc())), /MODEL_AGE_DATE: boundary-start-v1/);
});

test("trained_published_old_passes: an old published commit whose card carries the row's licence", async () => {
  const asked = [];
  const s = trainedSrc();
  const src = { ...s, commitDate: async (r) => (asked.push(r.commit), s.commitDate(r)) };
  assert.deepEqual(await run([trainedPublished()], src), []);
  assert.deepEqual(asked, [C4], "no upstream commit is asked for");
});

test("trained_licence_changed_fails: the published card's licence is not the row's", async () => {
  assert.match(at(await run([trainedPublished()], trainedSrc(OLD, "Apache-2.0"))), /MODEL_AGE_LICENCE: boundary-start-v1: finisher-editor\/boundary-v1@4{40} is licensed Apache-2.0/);
  assert.match(at(await run([trainedPublished()], trainedSrc(OLD, null))), /MODEL_AGE_LICENCE: boundary-start-v1/);
});

test("trained_published_file_matches: the published commit holds the row's file", async () => {
  const asked = [];
  const s = trainedSrc();
  const src = { ...s, fileAt: async (r) => (asked.push(r), s.fileAt(r)) };
  assert.deepEqual(await run([trainedPublished()], src), []);
  assert.deepEqual(asked, [{ host: "huggingface", repo: "finisher-editor/boundary-v1", commit: C4, path: "boundary-start-v1.bin" }]);
});

test("trained_published_file_mismatch_fails: another file at the published commit", async () => {
  // The repro: an unrelated repository whose commit has the right date and licence.
  const elsewhere = trainedPublished();
  elsewhere.training = { ...elsewhere.training, published: { host: "huggingface", repo: "someone-else/unrelated", commit: C4 } };
  elsewhere.files = [{ ...elsewhere.files[0], url: `https://huggingface.co/someone-else/unrelated/resolve/${C4}/boundary-start-v1.bin` }];
  assert.match(at(await run([elsewhere], trainedSrc())), /MODEL_AGE_FILE: boundary-start-v1: someone-else\/unrelated@4{40} has no boundary-start-v1.bin/);
  assert.match(at(await run([trainedPublished()], trainedSrc(OLD, "MIT", { sha256: H("c"), size: 417476 }))), /MODEL_AGE_FILE: boundary-start-v1: .*SHA-256 c{64}; the lock pins 417476 bytes, b{64}/);
});

test("trained_published_file_missing_fails: no such file at the published commit", async () => {
  assert.match(at(await run([trainedPublished()], trainedSrc(OLD, "MIT", null))), /MODEL_AGE_FILE: boundary-start-v1: finisher-editor\/boundary-v1@4{40} has no boundary-start-v1.bin/);
  // A row with no file, or a url that names no file at the commit, fails too.
  assert.match(at(await run([{ ...trainedPublished(), files: [] }], trainedSrc())), /MODEL_AGE_FILE: boundary-start-v1: the row names no file/);
  const odd = trainedPublished();
  odd.files = [{ ...odd.files[0], url: "https://huggingface.co/finisher-editor/boundary-v1/resolve/main/boundary-start-v1.bin" }];
  assert.match(at(await run([odd], trainedSrc())), /MODEL_AGE_FILE: boundary-start-v1: boundary-start-v1.bin: its url is not a file at/);
});

test("trained_published_file_wrong_size_fails: same hash claimed, other size", async () => {
  assert.match(at(await run([trainedPublished()], trainedSrc(OLD, "MIT", { sha256: H("b"), size: 417475 }))), /MODEL_AGE_FILE: boundary-start-v1: .* is 417475 bytes/);
});

test("trained_published_file_unreadable_fails_closed: a host error is a failure", async () => {
  const s = { ...trainedSrc(), fileAt: async () => { throw new Error("huggingface.co: HTTP 503"); } };
  assert.match(at(await run([trainedPublished()], s)), /MODEL_AGE_FILE: boundary-start-v1: finisher-editor\/boundary-v1@4{40}: boundary-start-v1.bin: huggingface.co: HTTP 503/);
});

test("fileAt: Hugging Face's LFS entry, else the file downloaded and hashed; missing is null", async () => {
  const tree = `https://huggingface.co/api/models/o/r/tree/${C4}`;
  const lfs = [200, [{ type: "file", path: "m.bin", size: 133, oid: "gitsha", lfs: { oid: H("d"), size: 9 } }, { type: "file", path: "README.md", size: 5, oid: "x" }]];
  const src = httpSource(table({ [tree]: lfs }), {});
  assert.deepEqual(await src.fileAt({ host: "huggingface", repo: "o/r", commit: C4, path: "m.bin" }), { sha256: H("d"), size: 9 });
  assert.equal(await src.fileAt({ host: "huggingface", repo: "o/r", commit: C4, path: "other.bin" }), null);
  // Not in LFS: downloaded and hashed.
  const body = Buffer.from("hello\n");
  const fetchFn = async (url) => (url === tree ? new Response(JSON.stringify(lfs[1]), { status: 200 }) : url === `https://huggingface.co/o/r/resolve/${C4}/README.md` ? new Response(body, { status: 200 }) : new Response("", { status: 404 }));
  assert.deepEqual(await httpSource(fetchFn, {}).fileAt({ host: "huggingface", repo: "o/r", commit: C4, path: "README.md" }), {
    sha256: "5891b5b522d5df086d0ff0b110fbd9d21bb4fc7163af34d08286a2e846f6be03",
    size: 6,
  });
  // A repository or commit the host does not have: null (a failure for the gate).
  assert.equal(await httpSource(table({}), {}).fileAt({ host: "huggingface", repo: "o/r", commit: C4, path: "m.bin" }), null);
  const down = async () => new Response("", { status: 502 });
  await assert.rejects(httpSource(down, {}).fileAt({ host: "huggingface", repo: "o/r", commit: C4, path: "m.bin" }), /HTTP 502/);
});

