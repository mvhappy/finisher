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

test("pseudo_rtl_wraps_and_keeps_arguments", async () => {
  const i18n = fixtureI18n();
  await i18n.setLocale("ar-XB");
  // Each run of words is forced right to left (RLO … PDF); what the caller passed is untouched.
  expect(i18n.t("greeting", { name: "Ada" })).toBe("\u202EHello, \u202CAda");
  expect(i18n.t("clips.count", { count: 3 })).toBe("3\u202E clips\u202C");
  expect(i18n.getSnapshot().direction).toBe("rtl");
});

test("the pseudo-locales are made from English and offered only when asked for", () => {
  const i18n = fixtureI18n();
  expect(i18n.availableLocales()).not.toContain("en-XA");
  expect(i18n.availableLocales({ pseudo: true })).toEqual(["en", "pt", "pt-BR", "xx", "en-XA", "ar-XB"]);
});
