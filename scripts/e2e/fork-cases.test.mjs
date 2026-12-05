// The comparisons of the fork scenario (P0 Task 4, fc §2.4 gate 1): what a bundled plugin and
// its fork must agree on, and the provenance differences the scenario asserts instead.
import assert from "node:assert/strict";
import { test } from "node:test";
import { agentLaunchDiff, agentSessionDiff, aliasedTemplates, commandResultsDiff, findingsDiff, guideListEntryDiff, guideTopicDiff, renderCheckDiff, renderReportDiff, retargeted, savedPromptDiff, styleRecordsDiff } from "./fork-cases.mjs";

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

/** What `fin render --check` answers (`finRaw`'s `{status, json}`): the preflight's refusals and warnings, and the lines. */
const checked = (extra = {}) => ({ status: 0, json: { kind: "checked", preflight: { refusals: [], warnings: [] }, lines: ["ok"], ...extra } });

test("render_checks_equal_but_pack_id", () => {
  assert.deepEqual(renderCheckDiff(checked(), checked(), FORMATS), []);
  // A refusal compares as well: the same code and fix, naming each its own pack.
  const refused = (pack) => ({ status: 3, json: { error: { code: "EXPORT_TEMPLATE_UNSUPPORTED", fix: `pick another of ${pack}'s templates` } } });
  assert.deepEqual(renderCheckDiff(refused(FORMATS.from), refused(FORMATS.to), FORMATS), []);
  // A different answer is named by its path.
  assert.deepEqual(renderCheckDiff(checked(), checked({ lines: [] }), FORMATS), ["json.lines.length: 1 ≠ 0"]);
  assert.equal(renderCheckDiff(checked(), refused(FORMATS.to), FORMATS).length > 0, true);
  // A fork's answer that still names the bundled pack is a difference.
  assert.deepEqual(renderCheckDiff(checked(), checked({ lines: ["@finisher/formats:av1-web"] }), FORMATS).includes("the fork's answer names @finisher/formats"), true);
});

/** A `fin render --json` report as the wire names it (`media_wire.rs`), the fields that vary run to run included. */
const rendered = (pack, extra = {}) => ({
  kind: "report",
  file: { path: `out-${pack}.mp4`, external: false },
  bytes: pack.length * 1000,
  frames: 180,
  rate: "30",
  duration: "6",
  range: { from: "0", to: "6" },
  purpose: "export",
  dimensions: { width: 1920, height: 1080 },
  templateRef: { name: `${pack}:av1-web`, templateVersion: 1, pack: { id: pack, version: "1.0.0" } },
  video: { codec: "av1", codecProfile: "main", encoderName: "svt-av1", class: "software", hw: false, bitrate: 2_000_000 },
  audio: { codec: "opus", encoderName: "libopus", sampleRate: 48000, channels: 2, bitrate: 160000 },
  digests: { planDigest: "p1", render: "r1", mixDigest: "m1" },
  ...extra,
});

test("render_reports_equal_but_pack_id", () => {
  // The files differ in size and path (the encoder is not bit-exact run to run): the digests of
  // what was handed to the encoders, the size, the frames and the template ref agree.
  assert.deepEqual(renderReportDiff(rendered(FORMATS.from), rendered(FORMATS.to), FORMATS), []);
  assert.deepEqual(renderReportDiff(rendered(FORMATS.from), rendered(FORMATS.to, { digests: { planDigest: "p1", render: "r2", mixDigest: "m1" } }), FORMATS), ['digests.render: "r1" ≠ "r2"']);
  assert.deepEqual(renderReportDiff(rendered(FORMATS.from), rendered(FORMATS.to, { frames: 179 }), FORMATS), ["frames: 180 ≠ 179"]);
  const other = rendered(FORMATS.to);
  other.video.encoderName = "x264";
  other.audio.sampleRate = 44100;
  assert.deepEqual(renderReportDiff(rendered(FORMATS.from), other, FORMATS), ['audio.sampleRate: 48000 ≠ 44100', 'video.encoderName: "svt-av1" ≠ "x264"']);
  // The reported template names the fork's pack.
  assert.deepEqual(renderReportDiff(rendered(FORMATS.from), rendered(FORMATS.from), FORMATS), ['templateRef.name: the fork\'s is "@finisher/formats:av1-web", not @e2e/formats:…']);
  // A report with nothing to compare would hold vacuously.
  const empty = { templateRef: { name: `${FORMATS.to}:av1-web` } };
  assert.equal(renderReportDiff({}, empty, FORMATS).some((d) => d.includes("no frames or render digest")), true);
});

test("bare_names_reach_the_bundled_pack", () => {
  const row = (name, alias) => ({ name, ...(alias === undefined ? {} : { alias }) });
  const listed = { kind: "templates", templates: [row("@finisher/formats:av1-web", "av1-web"), row("@finisher/formats:master-16x9-1080p", "master-16x9-1080p"), row("@e2e/formats:av1-web")] };
  assert.deepEqual(aliasedTemplates(listed), [["av1-web", "@finisher/formats:av1-web"], ["master-16x9-1080p", "@finisher/formats:master-16x9-1080p"]]);
  assert.deepEqual(aliasedTemplates({ templates: [] }), []);
  assert.deepEqual(aliasedTemplates(undefined), []);
});

const AGENT = { from: "@example/agent-content", to: "@e2e/agent-content" };

test("agent_content_consumers_equal_but_pack_id", () => {
  const listEntry = (pack, extra = {}) => ({ slug: `${pack}:pacing-checks`, title: "Pacing checks", summary: "Spot slow openings.", ...extra });
  assert.deepEqual(guideListEntryDiff(listEntry(AGENT.from), listEntry(AGENT.to), { ...AGENT, slug: "pacing-checks" }), []);
  assert.deepEqual(guideListEntryDiff(listEntry(AGENT.from), listEntry(AGENT.to, { title: "Other" }), { ...AGENT, slug: "pacing-checks" }), ['title: "Pacing checks" ≠ "Other"']);
  assert.deepEqual(guideListEntryDiff(listEntry(AGENT.from), listEntry(AGENT.to, { summary: "Different summary." }), { ...AGENT, slug: "pacing-checks" }), ['summary: "Spot slow openings." ≠ "Different summary."']);
  assert.deepEqual(guideListEntryDiff(listEntry(AGENT.from, { title: "", summary: "  " }), listEntry(AGENT.to, { title: "", summary: "  " }), { ...AGENT, slug: "pacing-checks" }), [
    "the fork's guide entry has no title or summary",
    "the original's guide entry has no title or summary",
  ]);
  assert.equal(guideListEntryDiff(listEntry(AGENT.from), listEntry(AGENT.to), { ...AGENT, slug: "other-slug" }).length > 0, true);

  const topic = (pack, extra = {}) => ({ slug: `${pack}:pacing-checks`, title: "Pacing checks", revision: 1, text: "Check the intro.", ...extra });
  assert.deepEqual(guideTopicDiff(topic(AGENT.from), topic(AGENT.to), { ...AGENT, slug: "pacing-checks" }), []);
  assert.deepEqual(guideTopicDiff(topic(AGENT.from), topic(AGENT.from), AGENT), ['slug: the fork\'s is "@example/agent-content:pacing-checks", not @e2e/agent-content:…']);
  assert.deepEqual(guideTopicDiff(topic(AGENT.from), topic(AGENT.to, { text: "Other." }), AGENT), ['text: "Check the intro." ≠ "Other."']);
  // The guide answers `revision` (guide.ts): a real difference fails, and a topic without one or with an empty body is never vacuously equal.
  assert.deepEqual(guideTopicDiff(topic(AGENT.from), topic(AGENT.to, { revision: 2 }), AGENT), ["revision: 1 ≠ 2"]);
  assert.deepEqual(guideTopicDiff(topic(AGENT.from, { revision: undefined }), topic(AGENT.to, { revision: undefined }), AGENT), ["the fork's topic has no revision or non-empty text", "the original's topic has no revision or non-empty text"]);
  assert.deepEqual(guideTopicDiff(topic(AGENT.from, { text: "   " }), topic(AGENT.to, { text: "   " }), { ...AGENT, slug: "pacing-checks" }), [
    "the fork's topic has no revision or non-empty text",
    "the original's topic has no revision or non-empty text",
  ]);
  // A guide reply naming an unrequested slug fails even if both sides return the same wrong topic.
  assert.deepEqual(guideTopicDiff(topic(AGENT.from), topic(AGENT.to), { ...AGENT, slug: "requested-slug" }), [
    'slug: the fork\'s is "@e2e/agent-content:pacing-checks", not @e2e/agent-content:requested-slug',
    'slug: the original\'s is "@example/agent-content:pacing-checks", not @example/agent-content:requested-slug',
  ]);

  const prompt = (pack, extra = {}) => ({
    id: `${pack}:tighten-pacing`,
    name: "tighten-pacing",
    title: "Tighten pacing",
    role: "pacer",
    mode: "draft",
    template: "Review {{section}}.",
    parameters: [{ name: "section", type: "enum", values: ["intro", "body"], defaultText: "intro" }],
    source: "pack",
    packSource: "registry",
    ...extra,
  });
  assert.deepEqual(savedPromptDiff(prompt(AGENT.from), prompt(AGENT.to), { ...AGENT, name: "tighten-pacing", requireParameters: true, paramNames: ["section"] }), []);
  assert.deepEqual(savedPromptDiff(prompt(AGENT.from), prompt(AGENT.from), AGENT), ['id: the fork\'s is "@example/agent-content:tighten-pacing", not @e2e/agent-content:…']);
  assert.deepEqual(savedPromptDiff(prompt(AGENT.from), prompt(AGENT.to, { mode: "plan" }), AGENT), ['mode: "draft" ≠ "plan"']);
  assert.deepEqual(savedPromptDiff(prompt(AGENT.from), prompt(AGENT.to, { template: "Other {{section}}." }), AGENT), ['template: "Review {{section}}." ≠ "Other {{section}}."']);
  assert.equal(savedPromptDiff(prompt(AGENT.from), prompt(AGENT.to, { parameters: [] }), { ...AGENT, name: "tighten-pacing", requireParameters: true }).length > 0, true);
  // Placeholder parameter objects `[{}]` on both sides fail (each parameter must carry name and type).
  assert.deepEqual(savedPromptDiff(prompt(AGENT.from, { parameters: [{}] }), prompt(AGENT.to, { parameters: [{}] }), { ...AGENT, name: "tighten-pacing", requireParameters: true }), [
    "the fork's saved prompt is missing title, role, mode, template or parameters",
    "the original's saved prompt is missing title, role, mode, template or parameters",
  ]);
  // Missing a declared parameter name fails even when both sides omit it.
  assert.equal(savedPromptDiff(prompt(AGENT.from), prompt(AGENT.to), { ...AGENT, name: "tighten-pacing", requireParameters: true, paramNames: ["count"] }).length > 0, true);
  // Rows carrying only IDs (missing template/parameters/metadata) never compare vacuously equal.
  assert.deepEqual(savedPromptDiff({ id: `${AGENT.from}:tighten-pacing` }, { id: `${AGENT.to}:tighten-pacing` }, { ...AGENT, name: "tighten-pacing", requireParameters: true }), [
    "the fork's saved prompt is missing title, role, mode, template or parameters",
    "the original's saved prompt is missing title, role, mode, template or parameters",
  ]);

  // Provenance (`packSource`: bundled vs registry) is asserted by the scenario, not a behaviour difference.
  assert.deepEqual(savedPromptDiff(prompt(AGENT.from, { packSource: "bundled" }), prompt(AGENT.to, { packSource: "registry" }), AGENT), []);

  const hex = (c) => c.repeat(64);
  const session = (pack, extra = {}) => ({
    id: `s-${pack}`,
    role: "pacer",
    roleId: `${pack}:pacer`,
    roleSha256: pack === AGENT.from ? hex("a") : hex("b"),
    promptId: `${pack}:tighten-pacing`,
    promptSha256: hex("c"),
    mode: "draft",
    status: "idle",
    title: "Tighten pacing",
    ...extra,
  });
  assert.deepEqual(agentSessionDiff(session(AGENT.from), session(AGENT.to), AGENT), []);
  assert.deepEqual(agentSessionDiff(session(AGENT.from), session(AGENT.from), AGENT), [
    'promptId: the fork\'s is "@example/agent-content:tighten-pacing", not @e2e/agent-content:…',
    'roleId: the fork\'s is "@example/agent-content:pacer", not @e2e/agent-content:…',
  ]);
  assert.deepEqual(agentSessionDiff(session(AGENT.from), session(AGENT.to, { promptSha256: hex("d") }), AGENT), [`promptSha256: "${hex("c")}" ≠ "${hex("d")}"`]);
  // Sessions from a saved prompt must both record it: two that omit the record never compare equal.
  const unprompted = { promptId: undefined, promptSha256: undefined };
  assert.deepEqual(agentSessionDiff(session(AGENT.from), session(AGENT.to), { ...AGENT, prompted: true }), []);
  assert.deepEqual(agentSessionDiff(session(AGENT.from, unprompted), session(AGENT.to, unprompted), AGENT), []);
  assert.deepEqual(agentSessionDiff(session(AGENT.from, unprompted), session(AGENT.to, unprompted), { ...AGENT, prompted: true }), [
    "the fork's session has no prompt id and 64-hex promptSha256",
    "the original's session has no prompt id and 64-hex promptSha256",
  ]);
});

test("agent_launch_equal_prompt_hash_and_tools", () => {
  const AGENTS = { from: "@finisher/agents", to: "@e2e/agents", skills: ["timeline-basics", "trim-and-ripple"] };
  const promptFor = (pack, extra = "") =>
    `You are Finisher's editor.${extra}\n\n# Skill topics\n\nShort guides:\n\n- ${pack}:timeline-basics: Basics.\n- ${pack}:trim-and-ripple: Trim.\n\n# fin\n\nCommand map.\n`;
  const launch = (pack, extra = {}) => ({
    systemPrompt: promptFor(pack),
    tools: ["Read", "Edit", "Write", "Glob", "Grep", "Bash", "Skill"],
    disallowedTools: ["Task", "Agent"],
    ...extra,
  });
  assert.deepEqual(agentLaunchDiff(launch(AGENTS.from), launch(AGENTS.to), AGENTS), []);
  // A fork launch whose skill block still references bundled skills fails (not vacuously equal!).
  const forkWithBundledSkills = launch(AGENTS.from);
  assert.equal(agentLaunchDiff(launch(AGENTS.from), forkWithBundledSkills, AGENTS).some((d) => d.includes("does not name @e2e/agents:")), true);
  // Different role text, tool list, or deny list fails.
  assert.equal(agentLaunchDiff(launch(AGENTS.from), launch(AGENTS.to, { systemPrompt: promptFor(AGENTS.to, " Extra.") }), AGENTS).some((d) => d.startsWith("systemPromptSha256:")), true);
  // An extra blank-summary topic row skipped by the parser is NOT normalized, so the hash fails.
  const blankRow = (pack) =>
    `You are Finisher's editor.\n\n# Skill topics\n\nShort guides:\n\n- ${pack}:timeline-basics: Basics.\n- ${pack}:trim-and-ripple: Trim.\n- ${pack}:ghost:   \n\n# fin\n\nCommand map.\n`;
  assert.equal(agentLaunchDiff(launch(AGENTS.from, { systemPrompt: blankRow(AGENTS.from) }), launch(AGENTS.to, { systemPrompt: blankRow(AGENTS.to) }), AGENTS).some((d) => d.startsWith("systemPromptSha256:")), true);
  assert.deepEqual(agentLaunchDiff(launch(AGENTS.from), launch(AGENTS.to, { tools: ["Read", "Bash"] }), AGENTS), ['tools.length: 7 ≠ 2', 'tools[1]: "Edit" ≠ "Bash"']);
  assert.deepEqual(agentLaunchDiff(launch(AGENTS.from), launch(AGENTS.to, { disallowedTools: ["Task"] }), AGENTS), ["disallowedTools.length: 2 ≠ 1"]);
  // Two empty deny lists or missing/empty fields never compare vacuously equal.
  assert.deepEqual(agentLaunchDiff(launch(AGENTS.from, { disallowedTools: [] }), launch(AGENTS.to, { disallowedTools: [] }), AGENTS), [
    "the fork's launch has no disallowedTools",
    "the original's launch has no disallowedTools",
  ]);
  assert.deepEqual(agentLaunchDiff({ systemPrompt: "", tools: [], disallowedTools: undefined }, { systemPrompt: "", tools: [], disallowedTools: undefined }, AGENTS), [
    "the fork's launch has no disallowedTools",
    "the fork's launch has no skill topics",
    "the fork's launch has no systemPrompt",
    "the fork's launch has no tools",
    "the original's launch has no disallowedTools",
    "the original's launch has no skill topics",
    "the original's launch has no systemPrompt",
    "the original's launch has no tools",
  ]);
});
