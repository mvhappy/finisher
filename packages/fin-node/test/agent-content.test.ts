// `parseRole` and `parseSavedPrompt` (8J Task 7) through the built binding: a file is answered as
// its definition and the crate's RFC 8785 hash, or refused as the crate's first problem (field,
// stable reason, words), never thrown.
import { createHash } from "node:crypto";
import { mkdirSync, mkdtempSync, renameSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "vitest";

import { canonicalSha256, packAgentContent, parseRole, parseSavedPrompt, parseSkill } from "../index.js";

const ROLE = {
  name: "editor",
  title: "Editor",
  prompt: { text: "Edit.", skills: [] },
  modeCeiling: "auto",
  defaultMode: "draft",
  models: {},
  rules: [],
  tools: { allow: ["fin"] },
  budget: {},
};
const SKILL = "---\nslug: rough-cut\ntitle: Rough cut\nsummary: How to cut.\nversion: 1\n---\n\nKeep the takes.\n";
const PROMPT = { name: "a", title: "A", role: "editor", mode: "plan", template: "Cut {{n}}.", params: [{ name: "n", type: "int", default: 3 }] };

test("agent_content_binding_answers_both_ways", () => {
  const role = JSON.stringify(ROLE);
  const r = parseRole(role);
  expect(r).toEqual({ ok: true, definition: ROLE, sha256: canonicalSha256(role) });
  const prompt = JSON.stringify(PROMPT);
  const p = parseSavedPrompt(prompt);
  expect(p).toEqual({ ok: true, definition: PROMPT, sha256: canonicalSha256(prompt) });

  for (const [text, reason] of [["{", "notJson"], ['{"name":"a","name":"b"}', "duplicateKey"]] as const) {
    expect(parseRole(text)).toMatchObject({ ok: false, field: "", reason });
    expect(parseSavedPrompt(text)).toMatchObject({ ok: false, field: "", reason });
  }
  const reserved = parseRole(JSON.stringify({ ...ROLE, rules: [{ id: "default.x", effect: "ask", command: "render" }] }));
  expect(reserved).toMatchObject({ ok: false, field: "rules[0].id", reason: "reservedId" });
  expect(reserved.ok === false && reserved.message.length > 0).toBe(true);
  expect(parseSavedPrompt(JSON.stringify({ ...PROMPT, template: "{{m}}" }))).toMatchObject({ ok: false, field: "template", reason: "unknownSlot" });
});

test("parse_skill_answers_as_the_crate_reads_a_skill: front matter, text and the file's hash", () => {
  expect(parseSkill(SKILL)).toEqual({ ok: true, definition: { slug: "rough-cut", title: "Rough cut", summary: "How to cut.", version: 1, text: "Keep the takes." }, sha256: createHash("sha256").update(SKILL).digest("hex") });
  expect(parseSkill("no front matter")).toMatchObject({ ok: false, field: "", reason: "missing" });
  expect(parseSkill(SKILL.replace("version: 1", "version: 0"))).toMatchObject({ ok: false, field: "version", reason: "range" });
});

test("pack_agent_content_reads_a_packs_roles_prompts_and_skills: each listed file parsed as install validation parses it", () => {
  const dir = mkdtempSync(join(tmpdir(), "fin-node-pack-"));
  try {
    const role = JSON.stringify({ ...ROLE, name: "scout" });
    const prompt = JSON.stringify(PROMPT);
    mkdirSync(join(dir, "roles"));
    mkdirSync(join(dir, "prompts"));
    writeFileSync(join(dir, "roles", "scout.json"), role);
    writeFileSync(join(dir, "prompts", "a.json"), prompt);
    mkdirSync(join(dir, "skills"));
    writeFileSync(join(dir, "skills", "rough-cut.md"), SKILL);
    const manifest = { manifestVersion: 1, id: "@test/pack", version: "1.0.0", kind: "content", hostApi: "^1.6", license: "MIT", publisher: { name: "Test" }, contributes: { roles: ["roles/scout.json"], prompts: ["prompts/a.json"], skills: ["skills/rough-cut.md"] } };
    writeFileSync(join(dir, "finisher-plugin.json"), JSON.stringify(manifest));
    expect(packAgentContent(dir)).toEqual({
      ok: true,
      id: "@test/pack",
      files: ["finisher-plugin.json", "roles/scout.json", "prompts/a.json", "skills/rough-cut.md"],
      roles: [{ definition: { ...ROLE, name: "scout" }, sha256: canonicalSha256(role) }],
      prompts: [{ definition: PROMPT, sha256: canonicalSha256(prompt) }],
      skills: [{ definition: { slug: "rough-cut", title: "Rough cut", summary: "How to cut.", version: 1, text: "Keep the takes." }, sha256: createHash("sha256").update(SKILL).digest("hex") }],
    });
    writeFileSync(join(dir, "prompts", "a.json"), JSON.stringify({ ...PROMPT, template: "{{m}}" }));
    expect(packAgentContent(dir)).toMatchObject({ ok: false, file: "prompts/a.json", reason: "prompt", problem: { field: "template", reason: "unknownSlot" } });
    writeFileSync(join(dir, "prompts", "a.json"), prompt);
    // A file that no longer parses: the pack is refused whole, naming the file and the problem.
    writeFileSync(join(dir, "roles", "scout.json"), "{");
    expect(packAgentContent(dir)).toMatchObject({ ok: false, file: "roles/scout.json", reason: "role", problem: { reason: "notJson" } });
    // A listed file that is missing, and a folder with no manifest.
    rmSync(join(dir, "roles", "scout.json"));
    expect(packAgentContent(dir)).toMatchObject({ ok: false, file: "roles/scout.json", reason: "missing" });
    rmSync(join(dir, "finisher-plugin.json"));
    expect(packAgentContent(dir)).toMatchObject({ ok: false, file: "finisher-plugin.json", reason: "manifest" });
    expect(packAgentContent("relative/dir")).toMatchObject({ ok: false, reason: "notAbsolute" });
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("pack_agent_content_refuses_a_linked_path: a listed file, or a folder on its path, that is a symbolic link is not served", () => {
  const dir = mkdtempSync(join(tmpdir(), "fin-node-pack-"));
  const outside = mkdtempSync(join(tmpdir(), "fin-node-outside-"));
  try {
    const role = JSON.stringify({ ...ROLE, name: "scout" });
    mkdirSync(join(dir, "roles"));
    writeFileSync(join(dir, "roles", "scout.json"), role);
    const manifest = { manifestVersion: 1, id: "@test/pack", version: "1.0.0", kind: "content", hostApi: "^1.6", license: "MIT", publisher: { name: "Test" }, contributes: { roles: ["roles/scout.json"] } };
    writeFileSync(join(dir, "finisher-plugin.json"), JSON.stringify(manifest));
    expect(packAgentContent(dir)).toMatchObject({ ok: true });
    // The listed file replaced by a link to a role outside the pack.
    writeFileSync(join(outside, "evil.json"), JSON.stringify({ ...ROLE, name: "scout", title: "Outside" }));
    rmSync(join(dir, "roles", "scout.json"));
    symlinkSync(join(outside, "evil.json"), join(dir, "roles", "scout.json"));
    expect(packAgentContent(dir)).toMatchObject({ ok: false, file: "roles/scout.json" });
    // A folder on the path that is a link (to a folder outside holding the same name).
    rmSync(join(dir, "roles", "scout.json"));
    mkdirSync(join(outside, "roles"));
    writeFileSync(join(outside, "roles", "scout.json"), role);
    renameSync(join(dir, "roles"), join(dir, "old-roles"));
    symlinkSync(join(outside, "roles"), join(dir, "roles"));
    expect(packAgentContent(dir)).toMatchObject({ ok: false, file: "roles/scout.json" });
    // The manifest itself as a link.
    rmSync(join(dir, "roles"));
    renameSync(join(dir, "old-roles"), join(dir, "roles"));
    writeFileSync(join(dir, "roles", "scout.json"), role);
    renameSync(join(dir, "finisher-plugin.json"), join(outside, "finisher-plugin.json"));
    symlinkSync(join(outside, "finisher-plugin.json"), join(dir, "finisher-plugin.json"));
    expect(packAgentContent(dir)).toMatchObject({ ok: false, file: "finisher-plugin.json" });
  } finally {
    rmSync(dir, { recursive: true, force: true });
    rmSync(outside, { recursive: true, force: true });
  }
});
