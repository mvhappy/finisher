// The labelling tool's server (8C Task 23a): loopback only, a token (per run, or kept in a token
// file across restarts), an optional public origin that a TLS proxy in front of it answers on,
// several languages in one process, saves through the label schema, and nothing it serves
// carries a time but the owner's own saved ones and, for a clip not saved yet, a committed MFA
// seed (owner decision 2026-11-28), marked as such.
import { test } from "node:test";
import assert from "node:assert/strict";
import { chmodSync, existsSync, mkdirSync, readFileSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { request } from "node:http";
import { join } from "node:path";
import { runInNewContext } from "node:vm";
import { loadToken, options, startServer } from "./speech-label/serve.mjs";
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
      de: { clips: [clip("g1", "44", "select", "eins zwei"), clip("g2", "55", "gate", "drei")] },
    },
  };
}

async function start(t, opts = {}) {
  const root = opts.root ?? fixtureRoot({});
  const audio = join(root, "c1.flac");
  writeFileSync(audio, AUDIO);
  const files = new Map(["c1", "c2", "g1", "g2"].map((id) => [id, audio]));
  const s = await startServer({ root, lang: "en", doc: doc(), files, toolVersion: "test", ...opts });
  t.after(() => s.close());
  return { ...s, root };
}

/** A raw request, so the Host and Origin headers can be set at will. Each on a connection of its
 * own (`agent: false`): a restart reuses the port, and a keep-alive socket pooled from the first
 * server whose FIN had not reached this side yet would carry the next request to a dead peer
 * (ECONNRESET, #985). */
function call(s, path, { method = "GET", headers = {}, body } = {}) {
  return new Promise((resolve, reject) => {
    const req = request({ host: "127.0.0.1", port: s.port, path, method, agent: false, headers: { host: `127.0.0.1:${s.port}`, ...headers } }, (res) => {
      const chunks = [];
      res.on("data", (c) => chunks.push(c));
      res.on("end", () => resolve({ status: res.statusCode, headers: res.headers, body: Buffer.concat(chunks) }));
    });
    req.on("error", reject);
    req.end(body);
  });
}

const tok = (s, path) => `${path}${path.includes("?") ? "&" : "?"}token=${s.token}`;
const post = (s, id, words, headers = {}, extra = {}) =>
  call(s, tok(s, `/api/label/${id}`), {
    method: "POST",
    headers: { "content-type": "application/json", origin: `http://127.0.0.1:${s.port}`, ...headers },
    body: JSON.stringify({ words, ...extra }),
  });

test("serves_loopback_only_with_token", async (t) => {
  const s = await start(t);
  assert.equal(s.address, "127.0.0.1", "bound to the loopback address only");
  assert.match(s.token, /^[0-9a-f]{64}$/, "a 32-byte random token per run");
  const other = await start(t);
  assert.notEqual(other.token, s.token);
  assert.equal(s.url, `http://127.0.0.1:${s.port}/?token=${s.token}`);
  for (const path of ["/", "/label.js", "/play.js", "/sound.js", "/api/clips", "/api/clip/c1", "/api/audio/c1"]) {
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
  for (const path of ["/", "/label.js", "/play.js", "/sound.js"]) {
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

const PUBLIC = "https://labels.example.ts.net";
const json = (r) => JSON.parse(r.body.toString());

test("token_file_created_once_and_reused", { skip: process.platform === "win32" && "POSIX modes and links" }, async (t) => {
  const root = fixtureRoot({});
  const file = join(root, "state/sub/token");
  const token = loadToken(file);
  assert.match(token, /^[0-9a-f]{64}$/);
  assert.equal(statSync(file).mode & 0o777, 0o600, "the token file is the owner's alone");
  assert.equal(statSync(join(root, "state/sub")).mode & 0o777, 0o700, "and so is its directory");
  assert.equal(loadToken(file), token, "a restart reuses the token, so the link stays valid");
  assert.equal(readFileSync(file, "utf8").trim(), token);
  const s = await start(t, { token });
  assert.equal(s.token, token);
  assert.equal((await call(s, tok(s, "/api/clips"))).status, 200);
  const link = join(root, "state/link");
  symlinkSync(file, link);
  assert.throws(() => loadToken(link), /not a regular file/, "a symlink is refused, not followed");
  chmodSync(file, 0o644);
  assert.throws(() => loadToken(file), /readable by others/, "a token others can read is refused");
  chmodSync(file, 0o600);
  writeFileSync(file, "short\n");
  assert.throws(() => loadToken(file), /not a token/);
});

test("public_origin_accepted_others_refused", async (t) => {
  for (const bad of ["http://labels.example.ts.net", "https://labels.example.ts.net/path", "https://u:p@labels.example.ts.net", "https://labels.example.ts.net/?q=1", "labels.example.ts.net"]) {
    await assert.rejects(startServer({ root: fixtureRoot({}), lang: "en", doc: doc(), files: new Map(), publicOrigin: bad }), /public origin/, bad);
  }
  const s = await start(t, { publicOrigin: `${PUBLIC}/` });
  assert.equal(s.address, "127.0.0.1", "still bound to the loopback address only");
  assert.equal(s.publicUrl, `${PUBLIC}/?token=${s.token}`);
  const host = { host: "labels.example.ts.net" };
  assert.equal((await call(s, tok(s, "/"), { headers: host })).status, 200, "the public Host");
  assert.equal((await call(s, tok(s, "/api/clips"), { headers: { host: "LABELS.example.ts.net" } })).status, 200, "a Host is case-insensitive");
  assert.equal((await call(s, tok(s, "/"))).status, 200, "the loopback Host still works");
  assert.equal((await call(s, "/api/clips", { headers: host })).status, 403, "the public Host without the token");
  assert.equal((await call(s, `/api/clips?token=${"0".repeat(64)}`, { headers: host })).status, 403, "with a wrong token");
  for (const other of ["labels.example.ts.net:8443", "evil.example", "other.example.ts.net", "labels.example.ts.net.evil.example", "labels.example.ts.net.", `localhost:${s.port}`, "127.0.0.1"]) {
    assert.equal((await call(s, tok(s, "/api/clips"), { headers: { host: other } })).status, 403, `Host ${other}`);
  }
  const words = [{ text: "one", startMs: 0, endMs: 10 }, { text: "two", startMs: 10, endMs: 20 }, { text: "three", startMs: 20, endMs: 30 }];
  const out = join(s.root, "testdata/speech-gate/labels/en/c1.json");
  for (const origin of ["https://evil.example", `http://labels.example.ts.net`, `${PUBLIC}:8443`, "null"]) {
    assert.equal((await post(s, "c1", words, { ...host, origin })).status, 403, `Origin ${origin}`);
  }
  assert.equal((await post(s, "c1", words, { ...host, origin: `http://127.0.0.1:${s.port}` })).status, 403, "the Origin must be the Host's own");
  assert.equal((await post(s, "c1", words, { origin: PUBLIC })).status, 403, "and the other way round");
  assert.equal(existsSync(out), false);
  assert.equal((await post(s, "c1", words, { ...host, origin: PUBLIC })).status, 200, "a save through the public origin");
  assert.equal(JSON.parse(readFileSync(out, "utf8")).clip, "c1");
  const dflt = await start(t, { publicOrigin: "https://Labels.Example.ts.net:443" });
  assert.equal(dflt.publicUrl, `${PUBLIC}/?token=${dflt.token}`, "the default port and case are normalised");
  assert.equal((await post(dflt, "c2", [{ text: "four", startMs: 0, endMs: 10 }, { text: "five", startMs: 10, endMs: 20 }], { ...host, origin: PUBLIC })).status, 200);
  const plain = await start(t);
  assert.equal((await call(plain, tok(plain, "/api/clips"), { headers: host })).status, 403, "no public origin: its Host is refused");
});

test("serves_several_languages", async (t) => {
  const s = await start(t, { lang: undefined, langs: ["en", "de"] });
  const en = json(await call(s, tok(s, "/api/clips")));
  assert.equal(en.lang, "en", "the first language by default");
  assert.deepEqual(en.langs, ["en", "de"]);
  assert.deepEqual(en.clips.map((c) => c.id).sort(), ["c1", "c2"]);
  const de = json(await call(s, tok(s, "/api/clips?lang=de")));
  assert.equal(de.lang, "de");
  assert.deepEqual(de.clips.map((c) => c.id).sort(), ["g1", "g2"]);
  assert.equal((await call(s, tok(s, "/api/clips?lang=fr"))).status, 404, "a language not served");
  assert.deepEqual(json(await call(s, tok(s, "/api/clip/g1?lang=de"))).words, ["eins", "zwei"]);
  assert.equal((await call(s, tok(s, "/api/audio/g1?lang=de"))).status, 200);
  for (const path of ["/api/clip/g1", "/api/clip/g1?lang=en", "/api/audio/g1?lang=en", "/api/clip/c1?lang=de"]) {
    assert.equal((await call(s, tok(s, path))).status, 404, `${path}: a clip of another language`);
  }
  const g1 = [{ text: "eins", startMs: 0, endMs: 10 }, { text: "zwei", startMs: 10, endMs: 20 }];
  const origin = { origin: `http://127.0.0.1:${s.port}` };
  for (const path of [`/api/label/g1`, `/api/label/g1?lang=en`]) {
    const r = await call(s, tok(s, path), { method: "POST", headers: { "content-type": "application/json", ...origin }, body: JSON.stringify({ words: g1 }) });
    assert.equal(r.status, 404, `${path}: a de clip saved as en is refused`);
  }
  assert.equal(existsSync(join(s.root, "testdata/speech-gate/labels")), false);
  const r = await call(s, tok(s, "/api/label/g1?lang=de"), { method: "POST", headers: { "content-type": "application/json", ...origin }, body: JSON.stringify({ words: g1 }) });
  assert.equal(r.status, 200);
  assert.deepEqual(JSON.parse(readFileSync(join(s.root, "testdata/speech-gate/labels/de/g1.json"), "utf8")).words, g1);
  assert.equal(existsSync(join(s.root, "testdata/speech-gate/labels/en")), false);
  assert.equal(json(await call(s, tok(s, "/api/clips?lang=de"))).clips.find((c) => c.id === "g1").state, "saved");
  assert.equal(json(await call(s, tok(s, "/api/clips?lang=en"))).progress.labelled, 0, "progress is per language");
  // The page has a language switch, and every call the page makes names the language.
  const page = (await call(s, tok(s, "/"))).body.toString();
  assert.match(page, /<select id="langsel"/);
  const js = (await call(s, tok(s, "/label.js"))).body.toString();
  assert.match(js, /lang=\$\{encodeURIComponent\(lang\)\}/);
  await assert.rejects(start(t, { lang: undefined, langs: ["en", "uk"] }), /no clips for uk/);
});

test("saves_and_draft_survive_restart", async (t) => {
  const root = fixtureRoot({});
  const tokenFile = join(root, "state/token");
  const first = await start(t, { root, publicOrigin: PUBLIC, token: loadToken(tokenFile) });
  const words = [{ text: "one", startMs: 0, endMs: 10 }, { text: "two", startMs: 10, endMs: 20 }, { text: "three", startMs: 20, endMs: 30 }];
  assert.equal((await post(first, "c1", words)).status, 200);
  const page = (await call(first, tok(first, "/"))).body.toString();
  const { port, token } = first;
  await first.close();
  const again = await start(t, { root, port, publicOrigin: PUBLIC, token: loadToken(tokenFile) });
  assert.equal(again.token, token, "the same token after a restart");
  assert.equal(again.publicUrl, first.publicUrl, "so the same link");
  assert.equal((await call(again, tok(first, "/"))).body.toString(), page, "the old link loads the same page");
  assert.deepEqual(json(await call(again, tok(first, "/api/clip/c1"), { headers: { host: "labels.example.ts.net" } })).saved, words, "the server's save survives");
  assert.equal(json(await call(again, tok(first, "/api/clips"))).clips.find((c) => c.id === "c1").state, "saved");
  // The draft lives in the page's own storage, keyed by language and clip only (never the token
  // or port), so the same origin finds it again after a restart.
  const js = (await call(again, tok(again, "/label.js"))).body.toString();
  const key = js.match(/const draftKey = \(id\) => `([^`]*)`/);
  assert.ok(key, "label.js names its draft key");
  assert.equal(key[1], "speech-label:${lang}:${id}");
  assert.doesNotMatch(js, /localStorage[^\n]*TOKEN|TOKEN[^\n]*localStorage/);
});

test("options_from_argv", () => {
  assert.deepEqual(options(["--lang", "en"], {}).langs, ["en"]);
  const o = options(["--langs", "en,de, es ,fr", "--token-file", "/x/t", "--public-origin", PUBLIC, "--port", "8737"], { FIN_SPEECH_FIXTURES: "/c" });
  assert.deepEqual(o.langs, ["en", "de", "es", "fr"]);
  assert.equal(o.tokenFile, "/x/t");
  assert.equal(o.publicOrigin, PUBLIC);
  assert.equal(o.port, 8737);
  assert.equal(o.cacheDir, "/c");
  assert.throws(() => options([], {}), /usage/);
  assert.throws(() => options(["--lang", "en", "--langs", "de"], {}), /not both/);
  assert.throws(() => options(["--langs", "en,en"], {}), /twice/);
  assert.throws(() => options(["--langs", "en,../x"], {}), /language/);
  assert.throws(() => options(["--langs", "en", "--token-file"], {}), /--token-file needs a value/, "a flag with no value is not ignored");
  assert.throws(() => options(["--langs", "en", "--token-file", "--port", "8737"], {}), /--token-file needs a value/, "nor does it eat the next flag");
});

/** play.js, run as the page runs it (a classic script that sets one global). */
function playJs() {
  const box = {};
  box.globalThis = box;
  runInNewContext(readFileSync(new URL("./speech-label/play.js", import.meta.url), "utf8"), box);
  return box.SpeechLabelPlay;
}

test("play_span_is_an_exact_pcm_wav", () => {
  const { wav } = playJs();
  const rate = 16000;
  const samples = Float32Array.from({ length: rate * 2 }, (_, i) => (i === 8000 ? 1 : i === 8001 ? -1 : i === 8002 ? 0.5 : i === 8003 ? 2 : 0));
  const out = wav(samples, rate, 500, 1500);
  const v = new DataView(out.buffer);
  const tag = (at) => String.fromCharCode(...out.slice(at, at + 4));
  assert.deepEqual([tag(0), tag(8), tag(12), tag(36)], ["RIFF", "WAVE", "fmt ", "data"]);
  assert.equal(v.getUint32(4, true), out.length - 8);
  assert.deepEqual([v.getUint16(20, true), v.getUint16(22, true), v.getUint32(24, true), v.getUint32(28, true), v.getUint16(32, true), v.getUint16(34, true)], [1, 1, rate, rate * 2, 2, 16], "16-bit mono PCM at the given rate");
  assert.equal(v.getUint32(40, true), 2 * rate, "500–1500 ms is exactly 16000 samples");
  assert.equal(out.length, 44 + 2 * rate);
  // Sample 8000 (500 ms) is the span's first: full scale both ways, a half, a clipped overshoot.
  assert.deepEqual([0, 1, 2, 3, 4].map((k) => v.getInt16(44 + 2 * k, true)), [32767, -32768, 16384, 32767, 0]);
  assert.equal(wav(samples, rate, 1500, 9000).length, 44 + 2 * 8000, "clamped to the clip's end");
  assert.equal(wav(samples, rate, -100, 0).length, 44, "nothing before the clip");
  assert.equal(wav(samples, rate, 900, 800).length, 44, "a reversed span is empty, not an error");
});

test("space_plays_a_word_or_from_where_an_unmarked_one_starts", () => {
  const play = playJs();
  const spaceSpan = (...a) => [...play.spaceSpan(...a)]; // out of the script's realm
  assert.deepEqual(spaceSpan({ startMs: 120, endMs: 480 }, [0, 9000]), [120, 480], "a marked word is played itself");
  assert.deepEqual(spaceSpan({}, [480, 9000]), [480, 3480], "an unmarked word: 3 s from the end of the previous marked word");
  assert.deepEqual(spaceSpan({}, [480, 1200]), [480, 1200], "never into the next marked word");
  assert.deepEqual(spaceSpan({ skip: true, reason: "noise" }, [480, 1200]), [480, 1200], "a skipped word is unmarked here");
});

test("sound_line_says_what_the_player_does", () => {
  const { soundText } = playJs();
  assert.equal(soundText({ loaded: false }), "sound: no clip loaded");
  assert.match(soundText({ loaded: true, playing: false, durMs: 9876, audio: "running" }), /^sound: ready \(9\.9 s\) · audio running · ▶ clip, or Space/);
  assert.equal(soundText({ loaded: true, playing: true, durMs: 9876, audio: "running" }), "sound: playing (9.9 s) · audio running");
  assert.match(soundText({ loaded: true, playing: false, durMs: 9876, audio: "none" }), /audio starts on the first click or key press/);
  assert.match(soundText({ loaded: true, playing: false, durMs: 9876, audio: "suspended" }), /audio suspended: click the page or press a key/);
  assert.equal(soundText({ error: "could not decode the audio of c1 (EncodingError: bad)" }), "sound: could not decode the audio of c1 (EncodingError: bad)");
});

test("page_has_its_player_and_view_controls", async (t) => {
  const s = await start(t);
  const page = (await call(s, tok(s, "/"))).body.toString();
  assert.match(page, /<button id="playclip"[^>]*>/, "a visible Play clip button");
  assert.match(page, /<div id="sound">/, "a sound line that shows the output's state and errors");
  assert.match(page, /<input type="checkbox" id="context" autocomplete="off">/, "context around a word, off by default");
  assert.match(page, /<div id="scroller"[^>]*><div id="thumb">/, "a scrollbar under the picture");
  const at = (f) => page.indexOf(`/${f}?token=${s.token}`);
  assert.ok(at("play.js") !== -1 && at("play.js") < at("sound.js") && at("sound.js") < at("label.js"), "play.js, sound.js, then label.js");
  for (const f of ["play.js", "sound.js"]) {
    const r = await call(s, tok(s, `/${f}`));
    assert.equal(r.status, 200, f);
    assert.match(r.headers["content-type"], /^text\/javascript/);
    assert.equal((await call(s, `/${f}`)).status, 403, `${f} needs the token`);
  }
  assert.match((await call(s, tok(s, "/"))).headers["content-security-policy"], /media-src 'self' blob:/, "the <audio> fallback's WAV blob may play");
});

test("wheel_deltas_are_normalised_to_pixels_on_the_time_axis", () => {
  const { wheelPx } = playJs();
  const W = 960; // the picture's width in CSS pixels
  assert.equal(wheelPx({ deltaMode: 0, deltaX: 0, deltaY: 100 }, W), 100, "a pixel wheel step as it is");
  assert.equal(wheelPx({ deltaMode: 1, deltaX: 0, deltaY: 3 }, W), 48, "Firefox's line mode: 3 lines are 48 px, not 3");
  assert.equal(wheelPx({ deltaMode: 2, deltaX: 0, deltaY: 1 }, W), W, "a page is the picture's width");
  assert.equal(wheelPx({ deltaMode: 0, deltaX: 40, deltaY: 4 }, W), 40, "a mostly horizontal swipe scrolls by its horizontal part");
  assert.equal(wheelPx({ deltaMode: 0, deltaX: -2, deltaY: 30 }, W), 30, "a mostly vertical wheel scrolls along time too");
  assert.equal(wheelPx({ deltaMode: 1, deltaX: 3, deltaY: 0, shiftKey: true }, W), 48, "Firefox's shift+wheel arrives as deltaX lines");
  assert.equal(wheelPx({ deltaMode: 0, deltaX: 0, deltaY: -100, shiftKey: true }, W), -100, "Chromium's shift+wheel arrives as deltaY");
  assert.equal(wheelPx({ deltaMode: 0, deltaX: 0, deltaY: 0 }, W), 0);
});

test("fallback_wav_leads_with_silence", () => {
  const { wav } = playJs();
  const rate = 16000;
  const samples = Float32Array.from({ length: rate }, () => 0.5);
  const out = wav(samples, rate, 0, 500, 250);
  const v = new DataView(out.buffer);
  const lead = 250 * 16, body = 500 * 16;
  assert.equal(out.length, 44 + 2 * (lead + body), "250 ms of silence, then the span");
  assert.equal(v.getUint32(4, true), out.length - 8, "RIFF size counts the lead-in");
  assert.equal(v.getUint32(40, true), 2 * (lead + body), "and so does the data size");
  assert.equal(v.getInt16(44 + 2 * (lead - 1), true), 0, "the lead-in is silent");
  assert.equal(v.getInt16(44 + 2 * lead, true), 16384, "the span follows it");
});

const SOURCE = "mfa-3.4.4/english_mfa-v3.1.0";
/** Writes Lane E's seed for `id`: `testdata/speech-gate/seeds/<lang>/<id>.json`. */
function writeSeed(root, id, seed, lang = "en") {
  const dir = join(root, "testdata/speech-gate/seeds", lang);
  mkdirSync(dir, { recursive: true });
  writeFileSync(join(dir, `${id}.json`), JSON.stringify(seed));
}
const seedC1 = { clip: "c1", source: SOURCE, words: [{ text: "one", startMs: 100, endMs: 300 }, { text: "two" }, { text: "three", startMs: 400, endMs: 650 }] };
const clipOf = async (s, id) => JSON.parse((await call(s, tok(s, `/api/clip/${id}`))).body.toString());

test("a_clip_not_saved_yet_comes_with_its_seed", async (t) => {
  const s = await start(t);
  writeSeed(s.root, "c1", seedC1);
  const c = await clipOf(s, "c1");
  assert.equal(c.saved, undefined);
  assert.deepEqual(c.seed, { source: SOURCE, words: [{ startMs: 100, endMs: 300 }, {}, { startMs: 400, endMs: 650 }] }, "the seed's marks; a word MFA did not align has none");
  assert.equal((await clipOf(s, "c2")).seed, undefined, "no seed file, no seed");
});

test("a_saved_label_records_its_seed_and_hides_it_after", async (t) => {
  const s = await start(t);
  writeSeed(s.root, "c1", seedC1);
  const words = [{ text: "one", startMs: 110, endMs: 300 }, { text: "two", startMs: 300, endMs: 390 }, { text: "three", startMs: 400, endMs: 640 }];
  assert.equal((await post(s, "c1", words, {}, { seed: "whisper/large" })).status, 400, "a seed not from MFA is refused");
  assert.equal((await post(s, "c1", words, {}, { seed: SOURCE })).status, 200);
  const out = join(s.root, "testdata/speech-gate/labels/en/c1.json");
  assert.equal(JSON.parse(readFileSync(out, "utf8")).seed, SOURCE, "the label says which seed it started from");
  const c = await clipOf(s, "c1");
  assert.equal(c.seed, undefined, "a saved clip reopens with the owner's own times, never the seed's");
  assert.equal(c.savedSeed, SOURCE);
  assert.deepEqual(c.saved, words);
  // Re-saved after reopening: it still started from that seed, even once the seed file is gone.
  rmSync(join(s.root, "testdata/speech-gate/seeds"), { recursive: true });
  assert.equal((await post(s, "c1", words, {}, { seed: SOURCE })).status, 200);
  assert.equal(JSON.parse(readFileSync(out, "utf8")).seed, SOURCE);
  for (const other of [null, "mfa-3.4.4/other_model-v1.0.0"]) assert.equal((await post(s, "c1", words, {}, { seed: other })).status, 400, `a re-save keeps the saved seed, not ${other}`);
  // A draft that started from a seed stays saveable after the seed file was re-made or removed.
  const c2 = [{ text: "four", startMs: 0, endMs: 10 }, { text: "five", startMs: 10, endMs: 20 }];
  assert.equal((await post(s, "c2", c2, {}, { seed: "mfa-3.4.3/english_us_arpa-v3.0.0" })).status, 200);
  assert.equal(JSON.parse(readFileSync(join(s.root, "testdata/speech-gate/labels/en/c2.json"), "utf8")).seed, "mfa-3.4.3/english_us_arpa-v3.0.0");
  // Without a seed the label says null.
  const s2 = await start(t);
  assert.equal((await post(s2, "c2", c2)).status, 200);
  assert.equal(JSON.parse(readFileSync(join(s2.root, "testdata/speech-gate/labels/en/c2.json"), "utf8")).seed, null);
});

test("a_bad_seed_is_not_served", async (t) => {
  const s = await start(t);
  const bad = {
    "another clip": { ...seedC1, clip: "c2" },
    "no mfa source": { ...seedC1, source: "whisper/large" },
    "a word short": { ...seedC1, words: seedC1.words.slice(0, 2) },
    "other words": { ...seedC1, words: [{ text: "one" }, { text: "TOO" }, { text: "three" }] },
    "overlapping": { ...seedC1, words: [{ text: "one", startMs: 100, endMs: 300 }, { text: "two", startMs: 200, endMs: 350 }, { text: "three" }] },
    "past the clip": { ...seedC1, words: [{ text: "one" }, { text: "two" }, { text: "three", startMs: 9000, endMs: 9999 }] },
    "fractional ms": { ...seedC1, words: [{ text: "one", startMs: 1.5, endMs: 30 }, { text: "two" }, { text: "three" }] },
  };
  for (const [why, seed] of Object.entries(bad)) {
    writeSeed(s.root, "c1", seed);
    assert.equal((await clipOf(s, "c1")).seed, undefined, why);
  }
  writeFileSync(join(s.root, "testdata/speech-gate/seeds/en/c1.json"), "{ not json");
  assert.equal((await clipOf(s, "c1")).seed, undefined, "not JSON");
});

test("page_shows_a_prefill_and_sends_its_seed", async (t) => {
  const s = await start(t);
  const page = (await call(s, tok(s, "/"))).body.toString();
  assert.match(page, /<div id="prefill" hidden>/, "a line that says the marks are pre-filled");
  const js = (await call(s, tok(s, "/label.js"))).body.toString();
  assert.match(js, /seed: clip\.seed/, "a save sends the seed the marks started from");
});
