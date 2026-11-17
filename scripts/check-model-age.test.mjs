import { test } from "node:test";
import assert from "node:assert/strict";
import { checkAges, hfLicence } from "./check-model-age.mjs";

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
function source({ dates = {}, licences = {}, release } = {}) {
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

test("own_file_published_under_7_days_fails: our converted file's published commit is the clock", async () => {
  const young = "2026-11-14T00:00:00Z";
  const s = good();
  const src = { ...s, commitDate: async (r) => (r.commit === C3 ? young : s.commitDate(r)) };
  assert.match(at(await run([published(young)], src)), /MODEL_AGE_YOUNG: parakeet-tdt-0.6b-v2: finisher-models\/parakeet-onnx@3{40}/);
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
