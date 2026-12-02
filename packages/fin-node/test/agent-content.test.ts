// `parseRole` and `parseSavedPrompt` (8J Task 7) through the built binding: a file is answered as
// its definition and the crate's RFC 8785 hash, or refused as the crate's first problem (field,
// stable reason, words), never thrown.
import { expect, test } from "vitest";

import { canonicalSha256, parseRole, parseSavedPrompt } from "../index.js";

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
