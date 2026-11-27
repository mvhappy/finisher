// The labelling tool's server (8C Task 23a): loopback only, a per-run token, saves through the
// label schema, and nothing it serves carries a time (no model output, no alignment).
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { request } from "node:http";
import { join } from "node:path";
import { startServer } from "./speech-label/serve.mjs";
import { fixtureRoot } from "./gate-helpers.mjs";

const AUDIO = Buffer.from("fLaC not really audio");

function doc() {
  const clip = (id, speaker, half, text) => ({
    id,
    corpus: "librispeech",
    archive: "test-clean.tar.gz",
    file: `LibriSpeech/test-clean/${speaker}/1/${id}.flac`,
    sha256: "0".repeat(64),
    bytes: AUDIO.length,
    speaker,
    durationMs: 9876,
    words: text.split(" ").length,
    text,
    half,
    role: "draw",
    order: 0,
  });
  return {
    seed: "test-seed",
    languages: {
      en: { clips: [clip("c1", "11", "select", "one two three"), clip("c2", "22", "gate", "four five"), { ...clip("c3", "33", "gate", "six seven"), role: "reserve", order: 2 }] },
    },
  };
}

async function start(t) {
  const root = fixtureRoot({});
  const audio = join(root, "c1.flac");
  writeFileSync(audio, AUDIO);
  const s = await startServer({ root, lang: "en", doc: doc(), files: new Map([["c1", audio], ["c2", audio]]), toolVersion: "test" });
  t.after(() => s.close());
  return { ...s, root };
}

/** A raw request, so the Host and Origin headers can be set at will. */
function call(s, path, { method = "GET", headers = {}, body } = {}) {
  return new Promise((resolve, reject) => {
    const req = request({ host: "127.0.0.1", port: s.port, path, method, headers: { host: `127.0.0.1:${s.port}`, ...headers } }, (res) => {
      const chunks = [];
      res.on("data", (c) => chunks.push(c));
      res.on("end", () => resolve({ status: res.statusCode, headers: res.headers, body: Buffer.concat(chunks) }));
    });
    req.on("error", reject);
    req.end(body);
  });
}

const tok = (s, path) => `${path}${path.includes("?") ? "&" : "?"}token=${s.token}`;
const post = (s, id, words, headers = {}) =>
  call(s, tok(s, `/api/label/${id}`), {
    method: "POST",
    headers: { "content-type": "application/json", origin: `http://127.0.0.1:${s.port}`, ...headers },
    body: JSON.stringify({ words }),
  });

test("serves_loopback_only_with_token", async (t) => {
  const s = await start(t);
  assert.equal(s.address, "127.0.0.1", "bound to the loopback address only");
  assert.match(s.token, /^[0-9a-f]{64}$/, "a 32-byte random token per run");
  const other = await start(t);
  assert.notEqual(other.token, s.token);
  assert.equal(s.url, `http://127.0.0.1:${s.port}/?token=${s.token}`);
  for (const path of ["/", "/label.js", "/api/clips", "/api/clip/c1", "/api/audio/c1"]) {
    assert.equal((await call(s, path)).status, 403, `${path} without the token`);
    assert.equal((await call(s, `${path}?token=${"f".repeat(64)}`)).status, 403, `${path} with a wrong token`);
    assert.equal((await call(s, tok(s, path))).status, 200, `${path} with the token`);
  }
  assert.equal((await call(s, "/api/clips", { headers: { "x-label-token": s.token } })).status, 200, "the token as a header");
  // A page on another origin that reaches the port by DNS rebinding sends its own Host.
  assert.equal((await call(s, tok(s, "/api/clips"), { headers: { host: `evil.example:${s.port}` } })).status, 403);
  // A save from another origin, or not as JSON, is refused even with the token.
  const words = [{ text: "one", startMs: 0, endMs: 10 }, { text: "two", startMs: 10, endMs: 20 }, { text: "three", startMs: 20, endMs: 30 }];
  assert.equal((await post(s, "c1", words, { origin: "http://evil.example" })).status, 403);
  assert.equal((await post(s, "c1", words, { "content-type": "text/plain" })).status, 415);
  assert.equal(existsSync(join(s.root, "testdata/speech-gate/labels/en/c1.json")), false);
  const page = await call(s, tok(s, "/"));
  assert.match(page.headers["content-security-policy"], /default-src 'self'/);
  assert.equal(page.headers["referrer-policy"], "no-referrer");
  assert.equal(page.headers["cache-control"], "no-store");
  assert.equal(page.headers["x-content-type-options"], "nosniff");
  const huge = await call(s, tok(s, "/api/label/c1"), { method: "POST", headers: { "content-type": "application/json", origin: `http://127.0.0.1:${s.port}` }, body: "x".repeat(300 * 1024) });
  assert.equal(huge.status, 413);
});

test("save_refuses_overlap", async (t) => {
  const s = await start(t);
  const out = join(s.root, "testdata/speech-gate/labels/en/c1.json");
  const overlap = [{ text: "one", startMs: 0, endMs: 120 }, { text: "two", startMs: 100, endMs: 200 }, { text: "three", startMs: 200, endMs: 300 }];
  const r = await post(s, "c1", overlap);
  assert.equal(r.status, 400);
  assert.match(r.body.toString(), /overlap/);
  assert.equal(existsSync(out), false);
  const reversed = [{ text: "one", startMs: 50, endMs: 40 }, { text: "two", startMs: 100, endMs: 200 }, { text: "three", startMs: 200, endMs: 300 }];
  assert.equal((await post(s, "c1", reversed)).status, 400);
  const wrongText = [{ text: "one", startMs: 0, endMs: 10 }, { text: "TOO", startMs: 10, endMs: 20 }, { text: "three", startMs: 20, endMs: 30 }];
  assert.equal((await post(s, "c1", wrongText)).status, 400);
  const good = [{ text: "one", startMs: 0, endMs: 100 }, { text: "two", skip: true, reason: "noise" }, { text: "three", startMs: 200, endMs: 300 }];
  assert.equal((await post(s, "c1", good)).status, 200);
  const saved = JSON.parse(readFileSync(out, "utf8"));
  assert.deepEqual(saved.words, good);
  assert.equal(saved.clip, "c1");
  assert.equal(saved.labeller, "owner");
  assert.equal(saved.tool, "scripts/speech-label");
  assert.equal(saved.toolVersion, "test");
  assert.match(saved.date, /^\d{4}-\d{2}-\d{2}$/);
});

test("save_refuses_unknown_clip", async (t) => {
  const s = await start(t);
  const words = [{ text: "x", startMs: 0, endMs: 10 }];
  // A reserve clip that no exclusion has called up yet cannot be labelled (no cherry-picking).
  const reserve = await post(s, "c3", [{ text: "six", startMs: 0, endMs: 10 }, { text: "seven", startMs: 10, endMs: 20 }]);
  assert.equal(reserve.status, 409);
  assert.match(reserve.body.toString(), /not called up/);
  for (const id of ["nope", "..%2F..%2Fescape", "c1.json"]) {
    const r = await post(s, id, words);
    assert.equal(r.status, 404, id);
  }
  assert.equal(existsSync(join(s.root, "testdata/speech-gate/labels")), false);
  assert.equal((await call(s, tok(s, "/api/audio/nope"))).status, 404);
});

test("page_shows_no_times_before_labelling", async (t) => {
  const s = await start(t);
  const timing = /ms$|time|start|end|offset|duration|align|model|asr|score/i;
  const keys = (v, out = []) => {
    if (Array.isArray(v)) v.forEach((x) => keys(x, out));
    else if (v && typeof v === "object") for (const [k, x] of Object.entries(v)) out.push(k), keys(x, out);
    return out;
  };
  const list = JSON.parse((await call(s, tok(s, "/api/clips"))).body.toString());
  assert.deepEqual(list.clips.map((c) => c.id).sort(), ["c1", "c2"], "reserves not called up are not listed");
  for (const path of ["/api/clips", "/api/clip/c1", "/api/clip/c2"]) {
    const r = await call(s, tok(s, path));
    assert.equal(r.status, 200);
    const data = JSON.parse(r.body.toString());
    const bad = keys(data).filter((k) => timing.test(k));
    assert.deepEqual(bad, [], `${path} carries no timing field`);
    assert.doesNotMatch(r.body.toString(), /9876/, `${path} does not carry the clip's duration`);
  }
  const clip = JSON.parse((await call(s, tok(s, "/api/clip/c1"))).body.toString());
  assert.deepEqual(clip.words, ["one", "two", "three"], "only the reference words, in order");
  assert.equal(clip.half, undefined, "the half is not shown to the labeller");
  for (const path of ["/", "/label.js"]) {
    const r = await call(s, tok(s, path));
    assert.doesNotMatch(r.body.toString(), /durationMs|9876|"startMs"\s*:\s*\d/, path);
  }
});

test("resave_cannot_uncall_a_labelled_replacement", async (t) => {
  // Five drawn clips (limit floor(0.2 × 5) = 1) and one reserve in the gate half.
  const words = "a b c d e f g h i j";
  const clip = (id, role, order) => ({ id, corpus: "librispeech", archive: "a", file: `f/${id}.flac`, sha256: "0".repeat(64), bytes: 1, speaker: id, durationMs: 9000, words: 10, text: words, half: "gate", role, order });
  const d = { seed: "s", languages: { en: { clips: [...["d1", "d2", "d3", "d4", "d5"].map((id, i) => clip(id, "draw", i)), clip("r1", "reserve", 5)] } } };
  const root = fixtureRoot({});
  const audio = join(root, "a.flac");
  writeFileSync(audio, AUDIO);
  mkdirSync(join(root, "testdata/speech-gate/labels/en"), { recursive: true });
  writeFileSync(join(root, "testdata/speech-gate/labels/.DS_Store"), "x"); // a stray file never stops the tool
  const s = await startServer({ root, lang: "en", doc: d, files: new Map(d.languages.en.clips.map((c) => [c.id, audio])), toolVersion: "t" });
  t.after(() => s.close());
  const timed = words.split(" ").map((w, i) => ({ text: w, startMs: i * 100, endMs: i * 100 + 50 }));
  const skips = timed.map((w, i) => (i < 2 ? { text: w.text, skip: true, reason: "noise" } : w));
  assert.equal((await post(s, "r1", timed)).status, 409, "not called up yet");
  assert.equal((await post(s, "d1", skips)).status, 200, "d1 excluded (2 of 10 skipped)");
  assert.equal((await post(s, "r1", timed)).status, 200, "r1 called up and labelled");
  const r = await post(s, "d1", timed);
  assert.equal(r.status, 409, "re-saving d1 without skips would drop r1");
  assert.match(r.body.toString(), /would drop r1/);
  assert.equal((await post(s, "d1", skips)).status, 200, "the same judgement may be saved again");
  assert.equal((await call(s, tok(s, "/api/clips"))).status, 200);
});
