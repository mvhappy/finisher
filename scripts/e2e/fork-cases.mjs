// The comparisons of the fork scenario (`fork.mjs`; P0 Task 4, fc §2.4 gate 1): what a bundled
// plugin and its fork must agree on (a style copied by either, a command's answer and commit, a
// conformance profile's findings), as pure functions over plain values, each returning the
// differences it finds (empty when they agree). The provenance rows, which differ by design (the
// fork warns `thirdPartyCode`, its journal entries are keyed, a bundled tree is refused by
// `fin-plugin` as a reserved publisher's) are asserted by the scenario, never compared here.
import { createHash } from "node:crypto";

/** `text` with every spelling of the plugin id `from` (`@pub/name` and `pub/name`) changed to `to`'s. */
const swapIn = (text, { from, to }) => text.split(from).join(to).split(from.slice(1)).join(to.slice(1));

/** `value` with `from` changed to `to` in every string (keys and numbers are kept). */
export function retargeted(value, ids) {
  if (typeof value === "string") return swapIn(value, ids);
  if (Array.isArray(value)) return value.map((v) => retargeted(v, ids));
  if (value !== null && typeof value === "object") return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, retargeted(v, ids)]));
  return value;
}

/** The differences of two plain values, each `<path>: <a> ≠ <b>`, in path order (`a.b[0].c`). */
function differences(a, b, path = "") {
  const at = (key) => (path === "" ? key : typeof key === "number" ? `${path}[${key}]` : `${path}.${key}`);
  if (Array.isArray(a) && Array.isArray(b)) {
    const out = a.length === b.length ? [] : [`${at("length")}: ${a.length} ≠ ${b.length}`];
    for (let i = 0; i < Math.min(a.length, b.length); i++) out.push(...differences(a[i], b[i], at(i)));
    return out;
  }
  const isObject = (v) => v !== null && typeof v === "object" && !Array.isArray(v);
  if (isObject(a) && isObject(b)) {
    return [...new Set([...Object.keys(a), ...Object.keys(b)])].sort().flatMap((k) => differences(a[k], b[k], at(k)));
  }
  return JSON.stringify(a) === JSON.stringify(b) ? [] : [`${path}: ${JSON.stringify(a)} ≠ ${JSON.stringify(b)}`];
}

/**
 * Two caption-style records, as the snapshot holds a project's copy of a pack's style, from the
 * bundled plugin `from` and its fork `to`: equal but for `id` (the project's own, minted by the
 * add) and the plugin id in `origin`, which must name `from` in the first and `to` in the second.
 */
export function styleRecordsDiff(bundled, fork, { from, to }) {
  const { id: _a, origin: bundledOrigin, ...a } = bundled;
  const { id: _b, origin: forkOrigin, ...b } = fork;
  const out = differences(a, b);
  if (!(typeof bundledOrigin === "string" && bundledOrigin.startsWith(`${from}:`))) out.push(`origin: the original's is ${JSON.stringify(bundledOrigin)}, not ${from}:…`);
  if (!(typeof forkOrigin === "string" && forkOrigin.startsWith(`${to}:`))) out.push(`origin: the fork's is ${JSON.stringify(forkOrigin)}, not ${to}:…`);
  else if (typeof bundledOrigin === "string" && bundledOrigin.startsWith(`${from}:`) && swapIn(bundledOrigin, { from, to }) !== forkOrigin) out.push(`origin: ${JSON.stringify(forkOrigin)} names another style than ${JSON.stringify(bundledOrigin)}`);
  return out.sort();
}

/**
 * One command run on two copies of a project, as `{outcome, data, tx: {author, via, ops}}`: the
 * answer's outcome and data, and the commit's author, `via` and ops (`tx` absent for a dry run or
 * a command that commits nothing). Equal once the fork's plugin id is read as the original's, which
 * is where `author` or `via.plugin` carries it; a fork whose commit still names the original's id
 * is a difference.
 */
export function commandResultsDiff(bundled, fork, { from, to }) {
  const out = [];
  const named = fork.tx?.via?.plugin;
  if (typeof named === "string" && named.startsWith(`${from}@`)) out.push(`tx.via.plugin: the fork's names ${named}, not ${to}`);
  return [...out, ...differences(bundled, retargeted(fork, { from: to, to: from }))].sort();
}

/**
 * Two `fin-plugin test` reports of a plugin and its fork: the same `ok`, profile, runtime and
 * findings (each finding's text naming its own plugin id) and the fork's report naming the fork.
 */
export function findingsDiff(bundled, fork, { from, to }) {
  const out = [];
  if (typeof fork.plugin === "string" && fork.plugin.startsWith(`${from}@`)) out.push(`plugin: the fork's report names ${fork.plugin}, not ${to}`);
  const pick = ({ ok, profile, runtime, findings }) => ({ ok, profile, runtime, findings });
  return [...out, ...differences(pick(bundled), pick(retargeted(fork, { from: to, to: from })))].sort();
}

/**
 * Two `fin render --check --template <pack>:<name>` answers (`{status, json}`: an answer or a
 * refusal) of a pack and its fork: equal once the fork's pack id is read as the original's, and
 * the fork's answer names no pack but its own.
 */
export function renderCheckDiff(bundled, fork, { from, to }) {
  const out = [];
  const text = JSON.stringify(fork);
  if (text.includes(from) || text.includes(from.slice(1))) out.push(`the fork's answer names ${from}`);
  const view = ({ status, json }) => ({ status, json });
  return [...out, ...differences(view(bundled), view(retargeted(fork, { from: to, to: from })))].sort();
}

/**
 * Two `fin render --json` reports of a pack's template and its fork's (the wire's names, #771:
 * `templateRef {name, templateVersion}`, `video.codecProfile`/`encoderName`, `audio.sampleRate`):
 * the same frames, rate, range, size, codecs and digests (what the encoders were handed: SVT-AV1
 * is not bit-exact run to run, so the file's own bytes, path and job are not compared) and the
 * fork's `templateRef.name` naming the fork. A report with no `frames` or no render digest is a
 * difference too (the comparison would hold vacuously).
 */
export function renderReportDiff(bundled, fork, { from, to }) {
  const out = [];
  const ref = fork.templateRef?.name;
  if (typeof ref !== "string" || !ref.startsWith(`${to}:`)) out.push(`templateRef.name: the fork's is ${JSON.stringify(ref)}, not ${to}:…`);
  for (const [who, r] of [["the original's", bundled], ["the fork's", fork]]) {
    if (r.frames === undefined || r.digests?.render === undefined) out.push(`${who} report has no frames or render digest`);
  }
  const part = (o, keys) => Object.fromEntries(keys.map((k) => [k, o?.[k]]));
  const pick = (r) => ({
    ...part(r, ["frames", "rate", "duration", "range", "purpose", "dimensions", "templateRef", "digests"]),
    video: part(r.video, ["codec", "codecProfile", "encoderName", "class", "hw", "bitrate"]),
    audio: part(r.audio, ["codec", "encoderName", "sampleRate", "channels", "bitrate"]),
  });
  return [...out, ...differences(pick(bundled), pick(retargeted(fork, { from: to, to: from })))].sort();
}

/** The `[short name, qualified name]` pairs of a `fin render --list-templates` answer, in order: what a bare name reaches. */
export function aliasedTemplates(listed) {
  return (listed?.templates ?? []).filter((t) => t.alias !== undefined).map((t) => [t.alias, t.name]);
}

const HEX64 = /^[0-9a-f]{64}$/;
const nonEmpty = (v) => typeof v === "string" && v.trim().length > 0;
const sha256Text = (text) => createHash("sha256").update(text, "utf8").digest("hex");

function checkQualifiedId(field, who, value, pack, local) {
  const expected = local === undefined ? `${pack}:…` : `${pack}:${local}`;
  const ok = typeof value === "string" && (local === undefined ? value.startsWith(`${pack}:`) : value === `${pack}:${local}`);
  return ok ? [] : [`${field}: ${who} is ${JSON.stringify(value)}, not ${expected}`];
}

/**
 * Two `agent.guide` list entries (`{slug, title, summary}`) from a pack and its fork: equal on
 * title and summary once the fork's pack id is read as the original's, with both naming `slug`
 * (when given) under their own pack and carrying non-empty title and summary.
 */
export function guideListEntryDiff(orig, fork, { from, to, slug }) {
  const out = [
    ...checkQualifiedId("slug", "the original's", orig?.slug, from, slug),
    ...checkQualifiedId("slug", "the fork's", fork?.slug, to, slug),
  ];
  for (const [who, e] of [["the original's", orig], ["the fork's", fork]]) {
    if (!nonEmpty(e?.title) || !nonEmpty(e?.summary)) out.push(`${who} guide entry has no title or summary`);
  }
  const pick = (e) => ({ slug: e?.slug, title: e?.title, summary: e?.summary });
  return [...out, ...differences(pick(orig), pick(retargeted(fork, { from: to, to: from })))].sort();
}

/**
 * Two `agent.guide` topic answers (`{slug, title, revision, text}`, `guide.ts`) from a pack and its
 * fork: equal once the fork's pack id is read as the original's, with both naming `slug` (when
 * given) under their own pack. A topic with no `revision` or an empty body is a difference too.
 */
export function guideTopicDiff(orig, fork, { from, to, slug }) {
  const out = [
    ...checkQualifiedId("slug", "the original's", orig?.slug, from, slug),
    ...checkQualifiedId("slug", "the fork's", fork?.slug, to, slug),
  ];
  for (const [who, t] of [["the original's", orig], ["the fork's", fork]]) {
    if (!Number.isInteger(t?.revision) || !nonEmpty(t?.text)) out.push(`${who} topic has no revision or non-empty text`);
  }
  const pick = (t) => ({ slug: t?.slug, title: t?.title, summary: t?.summary, revision: t?.revision, text: t?.text });
  return [...out, ...differences(pick(orig), pick(retargeted(fork, { from: to, to: from })))].sort();
}

/**
 * Two `agent.savedPrompt.list` rows from a pack and its fork: equal once the fork's pack id is
 * read as the original's, with both naming `name` (when given) under their own pack and carrying
 * non-empty title, role, mode, template and valid parameters (each with non-empty `name` and
 * `type`; non-empty when `requireParameters`; matching `paramNames` when given). `packSource`
 * (bundled vs registry: `whatItIs`) is provenance, asserted by the scenario.
 */
export function savedPromptDiff(orig, fork, { from, to, name, requireParameters = false, paramNames }) {
  const out = [
    ...checkQualifiedId("id", "the original's", orig?.id, from, name),
    ...checkQualifiedId("id", "the fork's", fork?.id, to, name),
  ];
  const validParam = (q) => q !== null && typeof q === "object" && nonEmpty(q.name) && nonEmpty(q.type);
  for (const [who, p] of [["the original's", orig], ["the fork's", fork]]) {
    const paramsOk = Array.isArray(p?.parameters) && p.parameters.every(validParam) && (!requireParameters || p.parameters.length > 0);
    if (!nonEmpty(p?.title) || !nonEmpty(p?.role) || !nonEmpty(p?.mode) || !nonEmpty(p?.template) || !paramsOk) {
      out.push(`${who} saved prompt is missing title, role, mode, template or parameters`);
    } else if (Array.isArray(paramNames)) {
      out.push(...differences(p.parameters.map((q) => q.name), paramNames, `${who} parameters`));
    }
  }
  const { packSource: _a, ...a } = orig ?? {};
  const { packSource: _b, ...b } = fork ?? {};
  return [...out, ...differences(a, retargeted(b, { from: to, to: from }))].sort();
}

/**
 * Two `Session` records started from a pack's role or saved prompt and its fork's: equal on role,
 * qualified ids, mode, status, title and `promptSha256` (when present) once the fork's pack id is
 * read as the original's, with `roleSha256` present on both (a role referencing its own pack's
 * skill legitimately hashes differently after retargeting). `prompted`: both were started from a
 * saved prompt, so each must record its prompt's id and 64-hex hash (else both omitting them would
 * compare equal).
 */
export function agentSessionDiff(orig, fork, { from, to, prompted = false }) {
  const out = [];
  if (prompted) {
    for (const [who, s] of [["the original's", orig], ["the fork's", fork]]) {
      if (typeof s?.promptId !== "string" || typeof s?.promptSha256 !== "string" || !HEX64.test(s.promptSha256)) out.push(`${who} session has no prompt id and 64-hex promptSha256`);
    }
  }
  if (typeof fork?.roleId !== "string" || !fork.roleId.startsWith(`${to}:`)) out.push(`roleId: the fork's is ${JSON.stringify(fork?.roleId)}, not ${to}:…`);
  if (orig?.promptId !== undefined && (typeof fork?.promptId !== "string" || !fork.promptId.startsWith(`${to}:`))) {
    out.push(`promptId: the fork's is ${JSON.stringify(fork?.promptId)}, not ${to}:…`);
  }
  for (const [who, s] of [["the original's", orig], ["the fork's", fork]]) {
    if (typeof s?.roleSha256 !== "string" || !HEX64.test(s.roleSha256)) out.push(`${who} session has no 64-hex roleSha256`);
  }
  const pick = (s) => ({
    role: s?.role,
    roleId: s?.roleId,
    ...(s?.promptId === undefined ? {} : { promptId: s.promptId }),
    ...(s?.promptSha256 === undefined ? {} : { promptSha256: s.promptSha256 }),
    mode: s?.mode,
    status: s?.status,
    title: s?.title,
  });
  return [...out, ...differences(pick(orig), pick(retargeted(fork, { from: to, to: from })))].sort();
}

/** The `# Skill topics` section of a system prompt (`{start, end, body}`), or `undefined`. */
function skillTopicsSection(text) {
  if (typeof text !== "string") return undefined;
  const m = /^# Skill topics\r?\n/m.exec(text);
  if (m === null) return undefined;
  const start = m.index + m[0].length;
  const next = /\r?\n# /.exec(text.slice(start));
  const end = next === null ? text.length : start + next.index;
  return { start, end, body: text.slice(start, end) };
}

/** The skill slugs listed in `# Skill topics` (`- <slug>: <summary>`). */
export function extractSkillSlugs(text) {
  const sec = skillTopicsSection(text);
  if (sec === undefined) return [];
  const slugs = [];
  for (const m of sec.body.matchAll(/^- ([^\s]+): (.+)$/gm)) {
    if (nonEmpty(m[2])) slugs.push(m[1]);
  }
  return slugs;
}

/** Replaces only parsed, verified `- <slug>: <non-empty summary>` rows inside `# Skill topics`. */
function normalizeSkillSection(text, { from, to, verified }) {
  const sec = skillTopicsSection(text);
  if (sec === undefined) return text;
  const allowed = new Set(verified);
  const body = sec.body.replace(/^- ([^\s]+): (.+)$/gm, (line, slug, summary) =>
    nonEmpty(summary) && allowed.has(slug) && slug.startsWith(`${to}:`)
      ? `- ${from}:${slug.slice(to.length + 1)}: ${summary}`
      : line,
  );
  return `${text.slice(0, sec.start)}${body}${text.slice(sec.end)}`;
}

/**
 * What `fin-agent-fakes` (`fake-claude`) observed when two sessions started from a pack's role
 * and its fork's (`{systemPrompt, tools, disallowedTools}`):
 *   - both carry a non-empty `systemPrompt` with a non-empty `# Skill topics` block naming each
 *     its own pack's skill ids (`from:<slug>` vs `to:<slug>`); a fork launch referencing bundled
 *     skills fails before any normalization;
 *   - once those verified skill ids are normalized to `from`, both system prompts hash to the
 *     exact same SHA-256;
 *   - both carry non-empty, equal `tools` and `disallowedTools` lists.
 */
export function agentLaunchDiff(orig, fork, { from, to, skills } = {}) {
  const out = [];
  for (const [who, l] of [["the original's", orig], ["the fork's", fork]]) {
    if (!nonEmpty(l?.systemPrompt)) out.push(`${who} launch has no systemPrompt`);
    if (!Array.isArray(l?.tools) || l.tools.length === 0) out.push(`${who} launch has no tools`);
    if (!Array.isArray(l?.disallowedTools) || l.disallowedTools.length === 0) out.push(`${who} launch has no disallowedTools`);
  }
  const origSkills = extractSkillSlugs(orig?.systemPrompt);
  const forkSkills = extractSkillSlugs(fork?.systemPrompt);
  if (origSkills.length === 0) out.push("the original's launch has no skill topics");
  if (forkSkills.length === 0) out.push("the fork's launch has no skill topics");
  for (const s of origSkills) {
    if (!s.startsWith(`${from}:`)) out.push(`the original's skill topic ${JSON.stringify(s)} does not name ${from}:…`);
  }
  for (const s of forkSkills) {
    if (!s.startsWith(`${to}:`)) out.push(`the fork's skill topic ${JSON.stringify(s)} does not name ${to}:…`);
  }
  if (Array.isArray(skills) && skills.length > 0 && origSkills.length > 0 && forkSkills.length > 0) {
    out.push(...differences(origSkills, skills.map((s) => `${from}:${s}`), "origSkills"));
    out.push(...differences(forkSkills, skills.map((s) => `${to}:${s}`), "forkSkills"));
  }
  if (out.length === 0) {
    const origHash = sha256Text(orig.systemPrompt);
    const forkHash = sha256Text(normalizeSkillSection(fork.systemPrompt, { from, to, verified: forkSkills }));
    out.push(...differences({ systemPromptSha256: origHash }, { systemPromptSha256: forkHash }));
  }
  if (Array.isArray(orig?.tools) && orig.tools.length > 0 && Array.isArray(fork?.tools) && fork.tools.length > 0) {
    out.push(...differences(orig.tools, fork.tools, "tools"));
  }
  if (Array.isArray(orig?.disallowedTools) && orig.disallowedTools.length > 0 && Array.isArray(fork?.disallowedTools) && fork.disallowedTools.length > 0) {
    out.push(...differences(orig.disallowedTools, fork.disallowedTools, "disallowedTools"));
  }
  return out.sort();
}
