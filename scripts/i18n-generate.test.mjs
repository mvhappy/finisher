// packages/i18n/scripts/generate.mjs: the message keys' types and the source messages the bundle
// loads, both from the area files messages/en/<area>.json. Plain Node, as `pnpm regen` runs it.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { dirname, join, posix } from "node:path";
import { fileURLToPath } from "node:url";
import { generate } from "../packages/i18n/scripts/generate.mjs";

const ROOT = join(dirname(fileURLToPath(import.meta.url)), "..");
const PACKAGE = join(ROOT, "packages", "i18n");
const KEYS = "src/generated/keys.ts";
const SOURCE = "src/generated/source.ts";

/** An area file from its messages, each with a description as a translator needs. */
const area = (messages) => Object.fromEntries(Object.entries(messages).map(([key, message]) => [key, { message, description: `Translators: where ${key} is shown.` }]));

test("a key's argument types follow how its message uses each argument; keys are in order", () => {
  const out = generate({
    "messages/en/timeline.json": area({ "timeline.empty": "No clips" }),
    "messages/en/clips.json": area({
      "clips.moved": "{who} moved {count, plural, one {# clip} other {# clips}} of {kind, select, video {video} other {audio}} on {day, date, short} at {at, time, short}: {size, number}",
    }),
  });
  assert.deepEqual(Object.keys(out).sort(), [KEYS, SOURCE]);
  const rows = out[KEYS].split("\n").filter((line) => line.startsWith("  "));
  assert.deepEqual(rows, [
    '  "clips.moved": { "at": Date | number; "count": number; "day": Date | number; "kind": string; "size": number; "who": string | number };',
    '  "timeline.empty": null;',
  ]);
});

test("the source messages the bundle loads are the messages alone: no description ships", () => {
  const out = generate({ "messages/en/core.json": area({ "export.title": 'Export "all"', "clips.count": "{count, plural, one {# clip} other {# clips}}" }) });
  const rows = out[SOURCE].split("\n").filter((line) => line.startsWith("  "));
  assert.deepEqual(rows, ['  "clips.count": "{count, plural, one {# clip} other {# clips}}",', '  "export.title": "Export \\"all\\"",']);
  assert.doesNotMatch(out[SOURCE], /Translators: where/);
});

test("a key in two areas, an entry without a message or a description, and a message that is not ICU fail by name", () => {
  const core = area({ "export.title": "Export" });
  assert.throws(() => generate({ "messages/en/a.json": core, "messages/en/b.json": core }), { message: 'I18N_DUPLICATE_KEY "export.title": messages/en/a.json and messages/en/b.json' });
  assert.throws(() => generate({ "messages/en/a.json": { "export.title": { message: "Export" } } }), { message: 'I18N_NO_DESCRIPTION "export.title": messages/en/a.json' });
  assert.throws(() => generate({ "messages/en/a.json": { "export.title": { message: "Export", description: "  " } } }), { message: 'I18N_NO_DESCRIPTION "export.title": messages/en/a.json' });
  assert.throws(() => generate({ "messages/en/a.json": { "export.title": { description: "The title." } } }), { message: 'I18N_NO_MESSAGE "export.title": messages/en/a.json' });
  assert.throws(() => generate({ "messages/en/a.json": ["export.title"] }), { message: "I18N_BAD_CATALOGUE: messages/en/a.json is not an object of entries" });
  assert.throws(() => generate({ "messages/en/a.json": area({ "bad.icu": "{count, plural, one {x}" }) }), /^Error: I18N_BAD_MESSAGE "bad\.icu" \(messages\/en\/a\.json\): /);
});

test("the package's core entry loads in plain Node by its package name, without a bundler", () => {
  const script = 'const core = await import("@finisher/i18n/core"); console.log(core.createI18n({ source: { hi: "Hi, {name}" }, translations: {} }).t("hi", { name: "Ada" }));';
  const run = spawnSync(process.execPath, ["--input-type=module", "-e", script], { cwd: PACKAGE, encoding: "utf8" });
  assert.equal(run.status, 0, run.stderr);
  assert.equal(run.stdout, "Hi, Ada\n");
});

test("the regen row writes both files, and names as its code every module the generator loads", async () => {
  const { ROWS } = await import("./regen.mjs");
  const row = ROWS.find((r) => r.name === "message keys");
  assert.deepEqual(row.outputs, [`packages/i18n/${KEYS}`, `packages/i18n/${SOURCE}`]);
  // The generator imports the package by name: its code is the core entry and what that reaches.
  const loaded = new Set();
  const visit = (path) => {
    if (loaded.has(path)) return;
    loaded.add(path);
    for (const [, to] of readFileSync(join(ROOT, path), "utf8").matchAll(/ from "(\.[^"]+)"/g)) visit(posix.join(posix.dirname(path), to));
  };
  visit("packages/i18n/src/core.ts");
  assert.ok(loaded.size > 1, "the walk follows imports");
  assert.deepEqual(row.code, ["packages/i18n/scripts/generate.mjs", "packages/i18n/package.json", ...[...loaded].sort(), "packages/i18n/messages/en/"]);
});
