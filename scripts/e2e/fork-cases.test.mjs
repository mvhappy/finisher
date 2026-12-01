// The comparisons of the fork scenario (P0 Task 4, fc §2.4 gate 1): what a bundled plugin and
// its fork must agree on, and the provenance differences the scenario asserts instead.
import assert from "node:assert/strict";
import { test } from "node:test";
import { commandResultsDiff, findingsDiff, renderCheckDiff, renderReportDiff, retargeted, styleRecordsDiff } from "./fork-cases.mjs";

const FROM = "@finisher/captions-basic";
const TO = "@e2e/captions-basic";

/** A style record as the snapshot holds it after `fin style add --from <plugin>:bold`. */
const style = (plugin, id = "s1") => ({
  id,
  name: "Bold",
  text: { family: "Inter", weight: 700, italic: false, size: 72, lineHeight: 1.2, letterSpacing: 0, align: "center" },
  color: "#ffffff",
  stroke: { color: "#000000", width: 6 },
  highlight: "#ffd400",
  position: { anchor: "bottom", offset: 0 },
  safeZone: "tiktok",
  maxChars: 24,
  maxLines: 2,
  origin: `${plugin}:bold`,
});

test("style_records_equal_but_origin", () => {
  // The same copy by two plugins: only the minted id and the origin's plugin id differ.
  assert.deepEqual(styleRecordsDiff(style(FROM, "s1"), style(TO, "s2"), { from: FROM, to: TO }), []);
  // A field that differs is named by its path.
  const changed = style(TO, "s2");
  changed.text.size = 70;
  changed.stroke.width = 5;
  assert.deepEqual(styleRecordsDiff(style(FROM), changed, { from: FROM, to: TO }), ["stroke.width: 6 ≠ 5", "text.size: 72 ≠ 70"]);
  // The fork's origin must name the fork, and the original's the original: a fork that kept the
  // bundled id (or a record with no origin) is a difference, not a pass.
  assert.deepEqual(styleRecordsDiff(style(FROM), style(FROM, "s2"), { from: FROM, to: TO }), [`origin: the fork's is ${JSON.stringify(`${FROM}:bold`)}, not ${TO}:…`]);
  const bare = style(TO, "s2");
  delete bare.origin;
  assert.deepEqual(styleRecordsDiff(style(FROM), bare, { from: FROM, to: TO }), ["origin: the fork's is undefined, not @e2e/captions-basic:…"]);
  // A name the fork's copy lost.
  assert.deepEqual(styleRecordsDiff(style(FROM), { ...style(TO, "s2"), name: "Other" }, { from: FROM, to: TO }), ["name: \"Bold\" ≠ \"Other\""]);
});

test("retargeted_swaps_both_spellings_in_strings_only", () => {
  assert.deepEqual(retargeted({ a: ["@e2e/ts-tools@0.1.0", "e2e/ts-tools", 3, null], "@e2e/ts-tools": "k" }, { from: "@e2e/ts-tools", to: "@example/ts-tools" }), {
    a: ["@example/ts-tools@0.1.0", "example/ts-tools", 3, null],
    "@e2e/ts-tools": "k",
  });
});

/** One command's comparable view: its answer's `outcome` and `data`, and the commit's author, via and ops. */
const view = (plugin, extra = {}) => ({
  outcome: "accepted",
  data: { removed: 1 },
  tx: { author: "local:local", via: { plugin: `${plugin}@0.1.0`, command: "trim-silence" }, ops: [{ op: "item.delete", item: "c3" }] },
  ...extra,
});

test("command_results_equal_but_author", () => {
  const ids = { from: "@example/ts-tools", to: "@e2e/ts-tools" };
  // Equal but for the plugin id `via` (and an author that names one) carries.
  assert.deepEqual(commandResultsDiff(view("@example/ts-tools"), view("@e2e/ts-tools"), ids), []);
  const named = view("@e2e/ts-tools");
  named.tx.author = "plugin:@e2e/ts-tools";
  const original = view("@example/ts-tools");
  original.tx.author = "plugin:@example/ts-tools";
  assert.deepEqual(commandResultsDiff(original, named, ids), []);
  // A different answer, op or command is a difference, named by its path.
  const other = view("@e2e/ts-tools", { data: { removed: 2 } });
  other.tx.ops = [{ op: "item.delete", item: "c4" }];
  other.tx.via.command = "other";
  assert.deepEqual(commandResultsDiff(view("@example/ts-tools"), other, ids), ["data.removed: 1 ≠ 2", 'tx.ops[0].item: "c3" ≠ "c4"', 'tx.via.command: "trim-silence" ≠ "other"']);
  // A fork that signs as the original (its `via` kept the bundled id) is a difference too.
  assert.deepEqual(commandResultsDiff(view("@example/ts-tools"), view("@example/ts-tools"), ids), [`tx.via.plugin: the fork's names @example/ts-tools@0.1.0, not @e2e/ts-tools`]);
});

/** A `fin-plugin test` report: its findings and the facts the profile reports besides. */
const report = (plugin, findings = []) => ({ ok: findings.length === 0, profile: "command", plugin: `${plugin}@0.1.0`, runtime: "node", findings });

test("findings_equal", () => {
  const ids = { from: "@example/ts-tools", to: "@e2e/ts-tools" };
  assert.deepEqual(findingsDiff(report("@example/ts-tools"), report("@e2e/ts-tools"), ids), []);
  // The same findings, naming each their own id in the message.
  const f = (plugin) => [{ check: "answer", code: "ANSWER_SHAPE", command: "trim-silence", message: `${plugin} answered a string` }];
  assert.deepEqual(findingsDiff(report("@example/ts-tools", f("@example/ts-tools")), report("@e2e/ts-tools", f("@e2e/ts-tools")), ids), []);
  // A finding only one has, a different profile, and a fork that reports the bundled id.
  assert.deepEqual(findingsDiff(report("@example/ts-tools"), report("@e2e/ts-tools", f("@e2e/ts-tools")), ids), ["findings.length: 0 ≠ 1", "ok: true ≠ false"]);
  assert.deepEqual(findingsDiff(report("@example/ts-tools"), { ...report("@e2e/ts-tools"), profile: "hook" }, ids), ['profile: "command" ≠ "hook"']);
  assert.deepEqual(findingsDiff(report("@example/ts-tools"), report("@example/ts-tools"), ids), ["plugin: the fork's report names @example/ts-tools@0.1.0, not @e2e/ts-tools"]);
});

const FORMATS = { from: "@finisher/formats", to: "@e2e/formats" };

/** What `fin render --check --template <pack>:av1-web` answers (`finRaw`'s `{status, json}`). */
const checked = (pack, extra = {}) => ({
  status: 0,
  json: { kind: "checked", preflight: { refusals: [], warnings: [], template: `${pack}:av1-web` }, lines: [`checked ${pack}:av1-web`], ...extra },
});

test("render_checks_equal_but_pack_id", () => {
  // The same answer, each naming its own pack.
  assert.deepEqual(renderCheckDiff(checked(FORMATS.from), checked(FORMATS.to), FORMATS), []);
  // A refusal compares as well: the same code and fix, naming each its own pack.
  const refused = (pack) => ({ status: 3, json: { error: { code: "EXPORT_TEMPLATE_UNSUPPORTED", fix: `pick another of ${pack}'s templates` } } });
  assert.deepEqual(renderCheckDiff(refused(FORMATS.from), refused(FORMATS.to), FORMATS), []);
  // A different answer is named by its path.
  assert.deepEqual(renderCheckDiff(checked(FORMATS.from), checked(FORMATS.to, { lines: [] }), FORMATS), ["json.lines.length: 1 ≠ 0"]);
  assert.deepEqual(renderCheckDiff(checked(FORMATS.from), { status: 3, json: { error: { code: "X" } } }, FORMATS).length > 0, true);
  // A fork's answer that still names the bundled pack is a difference.
  assert.deepEqual(renderCheckDiff(checked(FORMATS.from), checked(FORMATS.from), FORMATS), ["the fork's answer names @finisher/formats"]);
});

/** A `fin render --json` report with the fields that vary run to run (`bytes`, `file`, `job`). */
const rendered = (pack, extra = {}) => ({
  kind: "report",
  file: `out-${pack}.mp4`,
  bytes: pack.length * 1000,
  job: `j_${pack}`,
  frames: 180,
  rate: "30",
  duration: "6",
  range: { from: "0", to: "6" },
  purpose: "export",
  dimensions: { width: 1920, height: 1080 },
  templateRef: `${pack}:av1-web`,
  video: { codec: "av1", profile: "main", encoder: "svt-av1", class: "software", hw: false, bitrate: 2_000_000, bytes: pack.length },
  audio: { codec: "opus", encoder: "libopus", rate: 48000, channels: 2, bitrate: 160000 },
  digests: { plan: "p1", render: "r1", mix: "m1" },
  ...extra,
});

test("render_reports_equal_but_pack_id", () => {
  // The files differ in size and name (the encoder is not bit-exact run to run, and each render writes its own file):
  // the digests of what was handed to the encoders, the size, the frames and the template ref agree.
  assert.deepEqual(renderReportDiff(rendered(FORMATS.from), rendered(FORMATS.to), FORMATS), []);
  assert.deepEqual(renderReportDiff(rendered(FORMATS.from), rendered(FORMATS.to, { digests: { plan: "p1", render: "r2", mix: "m1" } }), FORMATS), ['digests.render: "r1" ≠ "r2"']);
  assert.deepEqual(renderReportDiff(rendered(FORMATS.from), rendered(FORMATS.to, { frames: 179 }), FORMATS), ["frames: 180 ≠ 179"]);
  // The reported template ref names the fork's pack.
  assert.deepEqual(renderReportDiff(rendered(FORMATS.from), rendered(FORMATS.from), FORMATS), ["templateRef: the fork's names @finisher/formats:av1-web, not @e2e/formats"]);
});
