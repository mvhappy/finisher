import { expect, test } from "vitest";
import { fixtureI18n } from "./support/i18n.ts";

test("pseudo_en_xa_expands_40_percent_and_keeps_arguments", async () => {
  const i18n = fixtureI18n();
  const cases = [
    { english: i18n.t("export.title"), values: [] as string[], pseudo: () => i18n.t("export.title") },
    { english: i18n.t("greeting", { name: "Ada" }), values: ["Ada"], pseudo: () => i18n.t("greeting", { name: "Ada" }) },
    { english: i18n.t("clips.count", { count: 1234 }), values: ["1,234"], pseudo: () => i18n.t("clips.count", { count: 1234 }) },
    {
      english: i18n.t("clips.moved", { who: "Ada", count: 3, kind: "video", track: "V1" }),
      values: ["Ada", "3", "V1"],
      pseudo: () => i18n.t("clips.moved", { who: "Ada", count: 3, kind: "video", track: "V1" }),
    },
    // Mostly punctuation: the 40 % is of the whole message, carried by the one word it has.
    { english: i18n.t("clips.range", { from: 3, to: 7, count: 5 }), values: ["3", "7", "5"], pseudo: () => i18n.t("clips.range", { from: 3, to: 7, count: 5 }) },
  ];
  await i18n.setLocale("en-XA");
  for (const { english, values, pseudo } of cases) {
    const text = pseudo();
    // Brackets mark where the message starts and ends; the words between are accented, not English.
    expect(text.startsWith("[") && text.endsWith("]")).toBe(true);
    expect(text).not.toBe(`[${english}]`);
    for (const value of values) expect(text).toContain(value);
    const fixed = values.join("").length;
    const words = english.length - fixed;
    expect(text.length - 2 - fixed).toBeGreaterThanOrEqual(Math.ceil(words * 1.4));
  }
  // "Export clips" is 12 characters: 5 more, shared among its vowels in turn.
  expect(i18n.t("export.title")).toBe("[ÉÉÉẋþöööŕţ çļîîþš]");
});

test("en-XA lengthens words in any alphabet, and leaves a message without words as it is", async () => {
  const i18n = fixtureI18n();
  // A plugin written in Russian or German is shown from its own words.
  i18n.setPluginCatalogues({
    "com.example.ru": { sourceLocale: "ru", locales: { ru: { title: "Экспорт клипов", ratio: "{a} / {b}" } } },
    "com.example.de": { sourceLocale: "de", locales: { de: { title: "Größe" } } },
  });
  await i18n.setLocale("en-XA");
  const russian = i18n.tPlugin("com.example.ru", "title");
  expect(russian).toMatch(/^\[Э.*в\]$/);
  expect(russian.length - 2).toBeGreaterThanOrEqual(Math.ceil("Экспорт клипов".length * 1.4));
  // No letter but its own repeated: there is no accented form to swap in.
  expect([...new Set(russian)].toSorted()).toEqual([...new Set("[Экспорт клипов]")].toSorted());
  expect(i18n.tPlugin("com.example.de", "title")).toBe("[Ĝŕößééé]");
  expect(i18n.tPlugin("com.example.ru", "ratio", { a: 1, b: 2 })).toBe("[1 / 2]");
});

test("pseudo_rtl_wraps_and_keeps_arguments", async () => {
  const i18n = fixtureI18n();
  await i18n.setLocale("ar-XB");
  // Each run of words is forced right to left (RLO … PDF); what the caller passed is untouched.
  expect(i18n.t("greeting", { name: "Ada" })).toBe("\u202EHello, \u202CAda");
  expect(i18n.t("clips.count", { count: 3 })).toBe("3\u202E clips\u202C");
  expect(i18n.getSnapshot().direction).toBe("rtl");
});

test("a pseudo-locale chooses a plural by the rules of the catalogue it rewrites: a plugin's source language, not English", async () => {
  const i18n = fixtureI18n();
  // Russian has "few" and "many", which English lacks. The options hold no letters, so nothing is rewritten.
  i18n.setPluginCatalogues({ "com.example.takes": { sourceLocale: "ru", locales: { ru: { count: "{count, plural, one {# (1)} few {# (2-4)} many {# (5+)} other {# (?)}}" } } } });
  await i18n.setLocale("ar-XB");
  expect([1, 3, 5, 21].map((count) => i18n.tPlugin("com.example.takes", "count", { count }))).toEqual(["1 (1)", "3 (2-4)", "5 (5+)", "21 (1)"]);
});

test("the pseudo-locales are made from English and offered only when asked for", () => {
  const i18n = fixtureI18n();
  expect(i18n.availableLocales()).not.toContain("en-XA");
  expect(i18n.availableLocales({ pseudo: true })).toEqual(["en", "pt", "pt-BR", "xx", "en-XA", "ar-XB"]);
});
