import { expect, test } from "vitest";
import { directionOf, fallbackChain, resolveLocale } from "../src/index.ts";
import { fixtureI18n } from "./support/i18n.ts";

test("fallback_chain_pt_br_to_pt_to_en", async () => {
  // The forms that name the likely script sit between the region and the bare language.
  expect(fallbackChain("pt-BR", "en")).toEqual(["pt-BR", "pt-Latn-BR", "pt-Latn", "pt", "en"]);
  expect(fallbackChain("zh-Hant-TW", "en")).toEqual(["zh-Hant-TW", "zh-Hant", "zh", "en"]);
  expect(fallbackChain("en-GB", "en")).toEqual(["en-GB", "en-Latn-GB", "en-Latn", "en"]);

  // Each key comes from the nearest language that has it: pt-BR, then pt, then English.
  const i18n = fixtureI18n();
  await i18n.setLocale("pt-BR");
  expect(i18n.t("export.title")).toBe("Exportar clipes (Brasil)");
  expect(i18n.t("greeting", { name: "Ada" })).toBe("Olá, Ada");
  expect(i18n.t("clips.count", { count: 2 })).toBe("2 clips");
});

test("a region implies its script: Taiwan reads the Traditional catalogue before the bare one", () => {
  expect(fallbackChain("zh-TW", "en")).toEqual(["zh-TW", "zh-Hant-TW", "zh-Hant", "zh", "en"]);
  expect(resolveLocale(["zh-TW"], ["en", "zh-Hant"], "en")).toBe("zh-TW");
  expect(resolveLocale(["zh-CN"], ["en", "zh-Hans", "zh-Hant"], "en")).toBe("zh-CN");
  expect(fallbackChain("zh-CN", "en")).not.toContain("zh-Hant");
});

test("a language of a macrolanguage falls to it: Bokmål and Nynorsk read the Norwegian catalogue", () => {
  expect(resolveLocale(["nb-NO"], ["en", "no"], "en")).toBe("nb-NO");
  expect(fallbackChain("nn", "en")).toEqual(["nn", "nn-Latn", "no", "en"]);
});

test("extensions and private use are not part of a catalogue's name", () => {
  expect(fallbackChain("de-DE-u-co-phonebk", "en")).toEqual(["de-DE", "de-Latn-DE", "de-Latn", "de", "en"]);
  expect(fallbackChain("pt-x-studio", "en")).toEqual(["pt", "pt-Latn", "en"]);
  // The extension still reaches `Intl`: the shown locale keeps it.
  expect(resolveLocale(["de-DE-u-co-phonebk"], ["en", "de"], "en")).toBe("de-DE-u-co-phonebk");
});

test("direction_from_locale", async () => {
  expect(directionOf("en")).toBe("ltr");
  expect(directionOf("pt-BR")).toBe("ltr");
  expect(directionOf("ar")).toBe("rtl");
  expect(directionOf("he-IL")).toBe("rtl");
  expect(directionOf("fa")).toBe("rtl");
  // The script decides, not the language: Uzbek in Arabic script, Punjabi in Gurmukhi and in Arabic script.
  expect(directionOf("uz-Arab")).toBe("rtl");
  expect(directionOf("pa")).toBe("ltr");
  expect(directionOf("pa-PK")).toBe("rtl");

  const i18n = fixtureI18n();
  expect(i18n.getSnapshot().direction).toBe("ltr");
  await i18n.setLocale("ar-XB");
  expect(i18n.getSnapshot().direction).toBe("rtl");
});

test("the language follows the first preference that has a catalogue, else English", () => {
  const available = ["en", "pt", "xx"];
  expect(resolveLocale(["fr-FR", "pt-BR", "xx"], available, "en")).toBe("pt-BR");
  expect(resolveLocale(["fr-FR", "de"], available, "en")).toBe("en");
  expect(resolveLocale(["en-GB"], available, "en")).toBe("en-GB");
  expect(resolveLocale(["not a tag", "xx"], available, "en")).toBe("xx");
});
