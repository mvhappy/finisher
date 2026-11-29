// The reference set's rules (8C Task 23a, Decision 24): the label schema, the seeded draw and
// its speaker-disjoint split, the skip rule's replacements and the minimum retained counts; the
// music copies of §9 (Task 24).
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { MUSIC_SNR_DB, check, drawLanguage, keyOf, musicCopies, musicList, outcome, readLabels, recordOutcome, validateLabel } from "./speech-labels.mjs";
import { fixtureRoot } from "./gate-helpers.mjs";

const SEED = "test-seed";

/** `speakers` speakers × `per` clips each; clip words vary 20–39 so the halves must balance. */
function candidates({ speakers = 30, per = 5, corpus = "librispeech", stratum } = {}) {
  const out = [];
  for (let s = 0; s < speakers; s++) {
    for (let c = 0; c < per; c++) {
      const id = `${s}-${c}`;
      const n = 20 + ((s * 7 + c * 3) % 20);
      out.push({
        id: `${corpus}-${id}${stratum ? `-${stratum}` : ""}`,
        corpus,
        archive: "test-clean.tar.gz",
        file: `LibriSpeech/test-clean/${s}/${id}.flac`,
        sha256: "a".repeat(64),
        bytes: 100,
        speaker: `${stratum ?? ""}${s}`,
        durationMs: 8000 + ((s + c) % 12) * 1000,
        text: Array.from({ length: n }, (_, i) => `w${i}`).join(" "),
        ...(stratum ? { stratum } : {}),
      });
    }
  }
  return out;
}

const drawn = (d) => d.clips.filter((c) => c.role === "draw");
const sum = (cs) => cs.reduce((a, c) => a + c.words, 0);

/** A label for `clip` with every word timed, or `skips` of them skipped. */
function labelFor(clip, skips = 0) {
  const words = clip.text.split(" ").map((text, i) => (i < skips ? { text, skip: true, reason: "noise" } : { text, startMs: i * 100, endMs: i * 100 + 90 }));
  return { clip: clip.id, words, labeller: "owner", tool: "scripts/speech-label", toolVersion: "t", date: "2026-11-27" };
}

test("schema_refuses_overlap", () => {
  const clip = { id: "c", text: "a b c", words: 3, durationMs: 5000 };
  const ok = labelFor(clip);
  assert.deepEqual(validateLabel(ok, clip), []);
  const over = structuredClone(ok);
  over.words[1].startMs = 50; // starts before word 0 ends (90)
  assert.match(validateLabel(over, clip).join("\n"), /overlap/);
  const order = structuredClone(ok);
  order.words[2] = { text: "c", startMs: 10, endMs: 20 };
  assert.match(validateLabel(order, clip).join("\n"), /overlap|order/);
  const rev = structuredClone(ok);
  rev.words[0] = { text: "a", startMs: 50, endMs: 50 };
  assert.match(validateLabel(rev, clip).join("\n"), /end after its start/);
  const past = structuredClone(ok);
  past.words[2] = { text: "c", startMs: 4000, endMs: 5001 };
  assert.match(validateLabel(past, clip).join("\n"), /past the clip/);
  assert.match(validateLabel({ ...ok, clip: "other" }, clip).join("\n"), /clip/);
  assert.match(validateLabel({ ...ok, labeller: "someone" }, clip).join("\n"), /labeller/);
  assert.match(validateLabel({ ...ok, words: ok.words.slice(1) }, clip).join("\n"), /3 reference words/);
  const text = structuredClone(ok);
  text.words[1].text = "B";
  assert.match(validateLabel(text, clip).join("\n"), /reference word 2/);
  const extra = structuredClone(ok);
  extra.words[0].confidence = 1;
  assert.match(validateLabel(extra, clip).join("\n"), /unknown field/);
  // A word is a token with a letter or a digit: punctuation in the reference text is no word.
  const dash = { id: "d", text: "olá — mundo 42 !", words: 3, durationMs: 5000 };
  assert.deepEqual(validateLabel(labelFor({ ...dash, text: "olá mundo 42" }), dash), []);
});

test("skipped_word_has_no_times", () => {
  const clip = { id: "c", text: "a b", words: 2, durationMs: 5000 };
  const base = labelFor(clip);
  const timed = structuredClone(base);
  timed.words[0] = { text: "a", skip: true, reason: "noise", startMs: 0, endMs: 10 };
  assert.match(validateLabel(timed, clip).join("\n"), /skipped word 1 has times/);
  for (const reason of [undefined, "boring", ""]) {
    const bad = structuredClone(base);
    bad.words[0] = { text: "a", skip: true, ...(reason === undefined ? {} : { reason }) };
    assert.match(validateLabel(bad, clip).join("\n"), /reason/, String(reason));
  }
  for (const reason of ["overlap", "noise", "inaudible", "other"]) {
    const good = structuredClone(base);
    good.words[0] = { text: "a", skip: true, reason };
    assert.deepEqual(validateLabel(good, clip), [], reason);
  }
});

test("split_is_speaker_disjoint_and_seeded", () => {
  const cs = candidates();
  const a = drawLanguage({ candidates: cs, seed: SEED, lang: "en" });
  assert.deepEqual(drawLanguage({ candidates: cs, seed: SEED, lang: "en" }), a, "the same seed gives the same draw");
  assert.deepEqual(drawLanguage({ candidates: [...cs].reverse(), seed: SEED, lang: "en" }), a, "the listing order does not matter");
  const b = drawLanguage({ candidates: cs, seed: "another", lang: "en" });
  assert.notDeepEqual(b.clips.map((c) => c.id), a.clips.map((c) => c.id), "another seed gives another draw");
  const half = new Map();
  for (const c of a.clips) {
    if (half.has(c.speaker)) assert.equal(half.get(c.speaker), c.half, `speaker ${c.speaker} in one half only`);
    half.set(c.speaker, c.half);
  }
  assert.match(keyOf(SEED, "en", "x"), /^[0-9a-f]{64}$/);
});

test("draw_reaches_600_words_per_language", () => {
  const cs = candidates();
  cs.push({ ...cs[0], id: "too-long", file: "LibriSpeech/test-clean/x/too-long.flac", speaker: "long", durationMs: 25000 });
  cs.push({ ...cs[0], id: "too-short", file: "LibriSpeech/test-clean/x/too-short.flac", speaker: "short", durationMs: 4000 });
  const d = drawLanguage({ candidates: cs, seed: SEED, lang: "en" });
  const sel = drawn(d).filter((c) => c.half === "select");
  const gate = drawn(d).filter((c) => c.half === "gate");
  assert.ok(sum(sel) >= 300 && sum(gate) >= 300, `${sum(sel)} and ${sum(gate)} words`);
  assert.ok(sum(sel) + sum(gate) >= 600);
  assert.ok(new Set(drawn(d).map((c) => c.speaker)).size >= 12, "at least 12 speakers");
  const per = new Map();
  for (const c of d.clips) per.set(c.speaker, (per.get(c.speaker) ?? 0) + 1);
  assert.ok(Math.max(...per.values()) <= 3, "at most 3 clips per speaker, reserves included");
  assert.ok(d.clips.every((c) => c.durationMs >= 8000 && c.durationMs <= 20000), "LibriSpeech segments of 8–20 s");
  assert.deepEqual(d.shortfall, []);
  // Common Voice clips are whole, whatever their length.
  const cv = candidates({ corpus: "common-voice" }).map((c) => ({ ...c, durationMs: 4000 }));
  assert.ok(sum(drawn(drawLanguage({ candidates: cv, seed: SEED, lang: "uk" }))) >= 600);
  // Too few speakers is recorded, not hidden.
  const few = drawLanguage({ candidates: candidates({ speakers: 8, per: 3 }), seed: SEED, lang: "pt" });
  assert.match(few.shortfall.join("\n"), /speakers/);
  // Common Voice clips of fewer than 3 words are not candidates; words exclude punctuation.
  const tiny = candidates({ corpus: "common-voice", speakers: 30 }).map((c, i) => ({ ...c, durationMs: 3000, text: i % 2 ? "sim — não" : c.text }));
  const t = drawLanguage({ candidates: tiny, seed: SEED, lang: "uk" });
  assert.ok(t.clips.every((c) => c.text !== "sim — não"));
});

test("split_deals_speakers_alternately_and_balances_words", () => {
  const cs = candidates();
  const d = drawLanguage({ candidates: cs, seed: SEED, lang: "en" });
  const k = (sp) => keyOf(SEED, "en", `librispeech:${sp}`);
  const speakers = [...new Set(cs.map((c) => c.speaker))].sort((x, y) => (k(x) < k(y) ? -1 : 1));
  const dealt = new Map(speakers.map((s, i) => [s, i % 2 === 0 ? "select" : "gate"]));
  for (const c of d.clips) assert.equal(c.half, dealt.get(c.speaker), `${c.speaker} dealt by its place in key order`);
  // Each clip went to the half with fewer words at the time (ties to select).
  const w = { select: 0, gate: 0 };
  for (const c of drawn(d).sort((x, y) => x.order - y.order)) {
    const open = ["select", "gate"].filter((h) => w[h] < 300);
    const want = open.length === 2 ? (w.gate < w.select ? "gate" : "select") : open[0];
    assert.equal(c.half, want, `clip ${c.order}`);
    w[c.half] += c.words;
  }
  const max = Math.max(...cs.map((c) => c.text.split(" ").length));
  assert.ok(Math.abs(w.select - w.gate) < max, `balanced within one clip (${w.select} vs ${w.gate})`);
  // Round robin: no speaker gets a second clip before every speaker of its half has one.
  for (const h of ["select", "gate"]) {
    const seq = d.clips.filter((c) => c.half === h).sort((x, y) => x.order - y.order).map((c) => c.speaker);
    const firstRepeat = seq.findIndex((s, i) => seq.indexOf(s) < i);
    const halfSpeakers = speakers.filter((s) => dealt.get(s) === h).length;
    if (firstRepeat !== -1) assert.ok(firstRepeat >= halfSpeakers, h);
  }
  // Two strata (LibriSpeech test-clean and test-other) are dealt each on its own and alternate.
  const two = [...candidates({ speakers: 20, stratum: "clean" }), ...candidates({ speakers: 20, stratum: "other" })];
  const s2 = drawLanguage({ candidates: two, seed: SEED, lang: "en" });
  for (const h of ["select", "gate"]) {
    const seq = s2.clips.filter((c) => c.half === h).sort((x, y) => x.order - y.order).slice(0, 6).map((c) => c.stratum);
    assert.deepEqual(seq, ["clean", "other", "clean", "other", "clean", "other"], h);
  }
  const otherWords = sum(drawn(s2).filter((c) => c.stratum === "other"));
  assert.ok(otherWords >= 0.2 * sum(drawn(s2)), "at least 20 % from the harder stratum");
});

test("draw_excludes_fixture_clips", () => {
  const cs = candidates();
  const first = drawLanguage({ candidates: cs, seed: SEED, lang: "en" });
  const exclude = new Set(first.clips.slice(0, 4).map((c) => c.file));
  const d = drawLanguage({ candidates: cs, seed: SEED, lang: "en", exclude });
  for (const c of d.clips) assert.ok(!exclude.has(c.file), `${c.id} is a fixture clip`);
  assert.ok(sum(drawn(d)) >= 600);
});

/** A language entry built by hand: per half, `n` drawn clips of `words` words, then `r` reserves. */
function entry({ n = 10, r = 4, words = 32 } = {}) {
  const clips = [];
  let order = 0;
  for (const half of ["select", "gate"]) {
    for (let i = 0; i < n + r; i++) {
      const id = `${half}-${i}`;
      clips.push({ id, corpus: "librispeech", speaker: `${half}-spk${i}`, durationMs: 9000, words, text: Array.from({ length: words }, (_, k) => `w${k}`).join(" "), half, role: i < n ? "draw" : "reserve", order: order++ });
    }
  }
  return { clips, exclusions: [], replacements: [] };
}
const labelsOf = (e, ids, skips = () => 0) => new Map(e.clips.filter((c) => ids.includes(c.id)).map((c) => [c.id, labelFor(c, skips(c))]));
const drawIds = (e) => e.clips.filter((c) => c.role === "draw").map((c) => c.id);

test("check_reports_unlabelled_and_skipped", () => {
  const e = entry();
  const ids = drawIds(e);
  const labels = labelsOf(e, ids.slice(1), (c) => (c.id === "gate-3" ? 2 : 0));
  const doc = { seed: SEED, languages: { en: e } };
  const r = check(doc, new Map([["en", labels]]));
  const en = r.languages.en;
  assert.deepEqual(en.unlabelled, ["select-0"]);
  assert.equal(en.skipped, 2);
  assert.equal(en.labelledWords, 19 * 32 - 2);
  assert.ok(r.errors.some((x) => /select-0.*not labelled/.test(x)));
  // A label for a clip that is not in the list, and a broken label, are errors too.
  labels.set("ghost", { ...labelFor(e.clips[0]), clip: "ghost" });
  const bad = labelFor(e.clips[0]);
  bad.words[1].startMs = 0;
  labels.set("select-0", bad);
  const r2 = check(doc, new Map([["en", labels]]));
  assert.ok(r2.errors.some((x) => /ghost.*not in clips\.json/.test(x)));
  assert.ok(r2.errors.some((x) => /select-0.*overlap/.test(x)));
  // A recorded exclusion or replacement the labels do not produce is an error.
  const recorded = structuredClone(doc);
  recorded.languages.en.exclusions = [{ clip: "gate-2", reason: "skipped 9 of 32 words (> 10 %)", skipped: 9, words: 32 }];
  recorded.languages.en.replacements = [{ for: "gate-2", by: "gate-10", why: "skipped" }];
  const r3 = check(recorded, new Map([["en", labelsOf(e, ids)]]));
  assert.ok(r3.errors.some((x) => /gate-2: recorded as excluded/.test(x)));
  assert.ok(r3.errors.some((x) => /gate-10: recorded as a replacement/.test(x)));
  // The draw's own invariants: words, one half per speaker, at most 3 clips a speaker.
  const broken = structuredClone(doc);
  broken.languages.en.clips[0].words = 99;
  broken.languages.en.clips[1].speaker = broken.languages.en.clips.find((c) => c.half === "gate").speaker;
  for (const c of broken.languages.en.clips.filter((c) => c.half === "select").slice(2, 6)) c.speaker = "select-spk2";
  const r4 = check(broken, new Map()).errors.join("\n");
  assert.match(r4, /select-0: words is 99, the text has 32/);
  assert.match(r4, /in both halves/);
  assert.match(r4, /select-spk2 has 4 clips \(at most 3\)/);
  // Fewer than 600 labelled words is reported as a shortfall.
  assert.deepEqual(r.languages.en.shortfall, [], "606 labelled words");
  assert.ok(check(doc, new Map()).languages.en.shortfall.some((x) => /0 labelled words, fewer than 600/.test(x)));
});

test("replacement_follows_draw_order_and_limit", () => {
  const e = entry({ n: 10, r: 4 }); // 20 drawn: the limit is floor(0.2 × 20) = 4
  // select-2 has 4 of 32 words skipped (12.5 % > 10 %): out, replaced by select-10.
  const all = e.clips.map((c) => c.id);
  let o = outcome(e, labelsOf(e, all, (c) => (c.id === "select-2" ? 4 : c.id === "select-3" ? 3 : 0)));
  assert.deepEqual(o.excluded.map((x) => x.clip), ["select-2"], "3 of 32 skipped (9.4 %) stays");
  assert.deepEqual(o.replacements, [{ for: "select-2", by: "select-10", why: "skipped" }]);
  assert.ok(o.active.includes("select-10") && !o.active.includes("select-2"));
  assert.equal(o.limit, 4);
  assert.equal(o.measurable, true);
  // A replacement that is itself excluded is replaced by the next one in draw order.
  o = outcome(e, labelsOf(e, all, (c) => (["select-2", "select-10"].includes(c.id) ? 5 : 0)));
  assert.deepEqual(o.replacements.map((x) => x.by), ["select-10", "select-11"]);
  // Past the limit, the language is not measurable rather than redrawn further.
  o = outcome(e, labelsOf(e, all, (c) => (/^gate-[0-4]$/.test(c.id) ? 6 : 0)));
  assert.equal(o.replaced, 4);
  assert.equal(o.measurable, false);
  assert.match(o.reason, /20 %/);
  // Past the limit every exclusion is still judged and recorded, in both halves.
  o = outcome(e, labelsOf(e, all, (c) => (/^gate-[0-4]$/.test(c.id) || c.id === "select-7" ? 6 : 0)));
  assert.deepEqual(o.excluded.map((x) => x.clip).sort(), ["gate-0", "gate-1", "gate-2", "gate-3", "gate-4", "select-7"]);
  assert.ok(!o.active.includes("select-7") && !o.active.includes("gate-4"));
  // An unlabelled replacement is what the labeller does next.
  o = outcome(e, labelsOf(e, drawIds(e), (c) => (c.id === "gate-1" ? 5 : 0)));
  assert.deepEqual(o.next, ["gate-10"]);
});

test("excluded_clips_kept_with_reasons", () => {
  const e = entry();
  const doc = { seed: SEED, languages: { en: e } };
  const before = structuredClone(e.clips);
  const o = outcome(e, labelsOf(e, e.clips.map((c) => c.id), (c) => (c.id === "gate-4" ? 8 : 0)));
  const after = recordOutcome(doc, "en", o);
  assert.deepEqual(after.languages.en.clips, before, "every drawn and reserve clip stays, unchanged");
  assert.deepEqual(after.languages.en.exclusions, [{ clip: "gate-4", reason: "skipped 8 of 32 words (> 10 %)", skipped: 8, words: 32 }]);
  assert.deepEqual(after.languages.en.replacements, [{ for: "gate-4", by: "gate-10", why: "skipped" }]);
  assert.deepEqual(doc.languages.en.exclusions, [], "the input is not changed");
});

test("minimum_retained_after_skips", () => {
  // 10 clips of 30 words per half = 300; 3 skipped in each (10 %, kept) leaves 270: enough.
  const e = entry({ n: 10, r: 4, words: 30 });
  const all = e.clips.map((c) => c.id);
  let o = outcome(e, labelsOf(e, drawIds(e), () => 3));
  assert.deepEqual(o.replacements, []);
  assert.equal(o.halves.select.retained, 270);
  // A half that ends below 270 retained words (no clip over 10 % skipped) takes the next clip.
  const short = entry({ n: 10, r: 4, words: 30 });
  const g9 = short.clips.find((c) => c.id === "gate-9");
  g9.words = 28;
  g9.text = Array.from({ length: 28 }, (_, k) => `w${k}`).join(" ");
  o = outcome(short, labelsOf(short, short.clips.map((c) => c.id), (c) => (c.id === "gate-9" ? 2 : c.half === "gate" && c.role === "draw" ? 3 : 0)));
  assert.deepEqual(o.excluded, []);
  assert.deepEqual(o.replacements, [{ for: null, by: "gate-10", why: "minimum" }]);
  assert.equal(o.halves.gate.retained, 269 + 30);
  // Fewer than 6 speakers in a half also continues the draw, within the same limit.
  const few = entry({ n: 5, r: 4, words: 70 });
  o = outcome(few, labelsOf(few, few.clips.map((c) => c.id)));
  assert.deepEqual(o.replacements.filter((x) => x.why === "minimum").map((x) => x.by), ["select-5", "gate-5"]);
  assert.equal(o.halves.select.speakers, 6);
});

test("the committed clips.json and the protocol agree", () => {
  const read = (p) => readFileSync(new URL(`../testdata/speech-gate/${p}`, import.meta.url), "utf8");
  const doc = JSON.parse(read("clips.json"));
  const protocol = read("PROTOCOL.md");
  assert.ok(protocol.includes(doc.seed), "the seed is the one PROTOCOL.md pre-registers");
  const r = check(doc, new Map());
  assert.deepEqual(r.errors.filter((x) => !/not labelled/.test(x)), [], "the committed draw keeps its invariants");
  const en = doc.languages.en.clips.filter((c) => c.role === "draw");
  assert.ok(sum(en.filter((c) => c.stratum === "test-other")) >= 0.2 * sum(en), "at least 20 % of en words from test-other");
  for (const [lang, l] of Object.entries(doc.languages)) {
    if (l.status === "owed") continue;
    const d = l.clips.filter((c) => c.role === "draw");
    for (const h of ["select", "gate"]) assert.ok(sum(d.filter((c) => c.half === h)) >= 300 || l.shortfall.length, `${lang} ${h}`);
    for (const c of l.clips) {
      assert.match(c.sha256, /^[0-9a-f]{64}$/, c.id);
      assert.ok(!("startMs" in c) && !("endMs" in c), c.id);
    }
    assert.ok(r.languages[lang], lang);
  }
});

test("readLabels skips what is not a label directory or a label file", () => {
  const root = fixtureRoot({});
  const dir = join(root, "testdata/speech-gate/labels");
  mkdirSync(join(dir, "en"), { recursive: true });
  writeFileSync(join(dir, ".DS_Store"), "x");
  writeFileSync(join(dir, "en", ".DS_Store"), "x");
  writeFileSync(join(dir, "en", "c1.json"), '{"clip":"c1"}');
  writeFileSync(join(dir, "en", "c2.json"), "not json");
  const got = readLabels(root);
  assert.deepEqual([...got.keys()], ["en"]);
  assert.deepEqual([...got.get("en").entries()], [["c1", { clip: "c1" }], ["c2", null]]);
});

test("a_label_may_name_the_seed_it_started_from", () => {
  const clip = { id: "c", text: "a b c", words: 3, durationMs: 5000 };
  const ok = labelFor(clip);
  assert.deepEqual(validateLabel(ok, clip), [], "a label from before seeds has no seed field");
  assert.deepEqual(validateLabel({ ...ok, seed: null }, clip), []);
  assert.deepEqual(validateLabel({ ...ok, seed: "mfa-3.4.4/english_mfa-v3.1.0" }, clip), []);
  for (const bad of ["", "whisper/large", "mfa-3.4.4/", "mfa-3.4.4/english_mfa", "mfa-3.4.4/../x-v1", 7]) assert.match(validateLabel({ ...ok, seed: bad }, clip).join("\n"), /seed/, String(bad));
});

// PROTOCOL.md §9 (Task 24): one copy per clip of the final set, the file chosen by key.
const pick = (lang, id, n) => Number(BigInt(`0x${keyOf("finisher-8c-speech-gate-1", lang, `music:${id}`)}`) % BigInt(n));

test("music_copies_follow_the_protocol", () => {
  const e = entry({ n: 3, r: 2 });
  const doc = { languages: { en: e } };
  const music = musicList({ corpora: [{ id: "musan", files: [3, 1, 2, 0].map((i) => ({ path: `music/x/m${i}.wav`, samples: 400_000 })) }] });
  assert.deepEqual(music.map((m) => m.path), ["music/x/m0.wav", "music/x/m1.wav", "music/x/m2.wav", "music/x/m3.wav"], "sorted by path");
  const copies = musicCopies(doc, new Map(), music);
  // No labels: the final set is the drawn clips, in clips.json's order; reserves get none.
  assert.deepEqual(copies.map((c) => c.clip), drawIds(e));
  for (const c of copies) {
    assert.deepEqual(Object.keys(c), ["clip", "musanFile", "snrDb", "seed"]);
    assert.equal(c.musanFile, music[pick("en", c.clip, 4)].path, c.clip);
    assert.equal(c.snrDb, MUSIC_SNR_DB);
    assert.equal(c.seed, "finisher-8c-speech-gate-1");
  }
  // A file shorter than the clip (9 s = 144,000 samples) gives way to the next, cyclically.
  const id = drawIds(e)[0];
  const first = pick("en", id, 4);
  const short = music.map((m, i) => ({ ...m, samples: i === first ? 143_999 : 400_000 }));
  assert.equal(musicCopies(doc, new Map(), short).find((c) => c.clip === id).musanFile, short[(first + 1) % 4].path);
  assert.throws(() => musicCopies(doc, new Map(), music.map((m) => ({ ...m, samples: 10 }))), /no music file is as long as the clip/);
  // An excluded clip has no copy; its called-up replacement has one.
  const labels = labelsOf(e, drawIds(e), (c) => (c.id === "select-1" ? 9 : 0));
  const after = musicCopies(doc, new Map([["en", labels]]), music).map((c) => c.clip);
  assert.ok(!after.includes("select-1") && after.includes("select-3"), after.join(" "));
  assert.throws(() => musicList({ corpora: [{ id: "musan", files: [{ path: "music/x/a.wav" }] }] }), /no length in samples/);
});

test("check_refuses_stale_music_copies", () => {
  const e = entry({ n: 3, r: 2 });
  const music = [{ path: "music/x/a.wav", samples: 400_000 }, { path: "music/x/b.wav", samples: 400_000 }];
  const doc = { languages: { en: e }, musicCopies: [] };
  const errs = (d, m = music) => check(d, new Map(), m).errors.filter((x) => /musicCopies/.test(x));
  assert.deepEqual(errs(doc), ["musicCopies: entry 0: missing from the recorded list (run `node scripts/speech-labels.mjs music`)"]);
  doc.musicCopies = musicCopies(doc, new Map(), music);
  assert.deepEqual(errs(doc), []);
  // Same length, one field changed: the first differing entry and field are named.
  const other = structuredClone(doc);
  const at2 = other.musicCopies[2];
  at2.musanFile = at2.musanFile === "music/x/a.wav" ? "music/x/b.wav" : "music/x/a.wav";
  assert.match(errs(other)[0], new RegExp(`entry 2 \\(${at2.clip}\\): musanFile is "${at2.musanFile}", the rule gives`));
  const louder = structuredClone(doc);
  louder.musicCopies[4].snrDb = 20;
  assert.match(errs(louder)[0], /entry 4 \(.+\): snrDb is 20, the rule gives 10/);
  const extra = structuredClone(doc);
  extra.musicCopies.push({ ...extra.musicCopies[0] });
  assert.match(errs(extra)[0], /entry 6: not in the rule's list/);
  // No corpora.json, or one with no MUSAN file: reported, never skipped silently.
  assert.deepEqual(errs(doc, null), ["musicCopies: no corpora.json, so §9's copies cannot be checked"]);
  assert.deepEqual(errs(doc, []), ["musicCopies: corpora.json lists no MUSAN music file"]);
});

test("the committed music copies are the protocol's", () => {
  const read = (p) => JSON.parse(readFileSync(new URL(`../testdata/speech-gate/${p}`, import.meta.url), "utf8"));
  const doc = read("clips.json");
  const music = musicList(read("corpora.json"));
  assert.equal(music.length, 327);
  assert.ok(doc.musicCopies.length > 0);
  assert.deepEqual(doc.musicCopies, musicCopies(doc, new Map(), music));
});

