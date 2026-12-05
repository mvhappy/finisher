import { expect, test } from "vitest";
import { argumentsOf, mergeAreas } from "../src/core.ts";
import { shippedI18n } from "../src/index.ts";
import { fixtureI18n } from "./support/i18n.ts";

test("new_locale_is_one_file", async () => {
  // The fixture tree is a messages directory with one made-up language, xx.json. No list names it.
  const fixture = fixtureI18n();
  expect(fixture.availableLocales()).toEqual(["en", "pt", "pt-BR", "xx"]);
  await fixture.setLocale("xx");
  expect(fixture.t("greeting", { name: "Ada" })).toBe("Xx Ada xx");
});

test("the shipped catalogue is English, shown without a language being asked for", () => {
  const i18n = shippedI18n();
  expect(i18n.getSnapshot().locale).toBe("en");
  expect(i18n.t("selection.count", { count: 3 })).toBe("3 items selected");
});

test("area_files_merge_and_duplicate_keys_fail", () => {
  const core = { "export.title": { message: "Export", description: "The export dialog's title." } };
  const clips = { "clips.empty": { message: "No clips", description: "An empty bin." } };
  expect(mergeAreas({ "messages/en/core.json": core, "messages/en/clips.json": clips })).toEqual({ "export.title": "Export", "clips.empty": "No clips" });

  const again = { "export.title": { message: "Export it", description: "The same key in a second area." } };
  expect(() => mergeAreas({ "messages/en/core.json": core, "messages/en/export.json": again })).toThrow(
    'I18N_DUPLICATE_KEY "export.title": messages/en/core.json and messages/en/export.json',
  );
});

test("the source language's areas are one catalogue: a key of either file renders", () => {
  const fixture = fixtureI18n();
  expect(fixture.t("export.title")).toBe("Export clips");
  expect(fixture.t("clips.kind", { kind: "audio" })).toBe("Audio file");
});

test("a message's arguments are found at every depth, and a name used twice takes its narrower use", () => {
  expect(argumentsOf("Export")).toEqual({});
  expect(argumentsOf("{who} moved {count, plural, one {{kind, select, video {a clip} other {{count} of {total, number}}}} other {# clips}} on {day, date, short}")).toEqual({
    count: "number",
    day: "date",
    kind: "select",
    total: "number",
    who: "text",
  });
  expect(() => argumentsOf("{count, plural, one {x}")).toThrow();
});
