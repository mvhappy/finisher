import { expect, test } from "vitest";
import { fixtureI18n } from "./support/i18n.ts";

test("plural_and_select", async () => {
  const i18n = fixtureI18n();
  expect(i18n.t("clips.count", { count: 0 })).toBe("No clips");
  expect(i18n.t("clips.count", { count: 1 })).toBe("1 clip");
  expect(i18n.t("clips.count", { count: 1234 })).toBe("1,234 clips");
  expect(i18n.t("clips.kind", { kind: "video" })).toBe("Video file");
  expect(i18n.t("clips.kind", { kind: "constructor" })).toBe("File");
  expect(i18n.t("clips.moved", { who: "Ada", count: 1, kind: "video", track: "V1" })).toBe("Ada moved a video clip to V1");
  expect(i18n.t("clips.moved", { who: "Ada", count: 3, kind: "audio", track: "A2" })).toBe("Ada moved 3 clips to A2");

  // A plugin's catalogue is data that arrives while running; the plural rules are its language's.
  i18n.addPluginCatalogue("com.example.takes", { sourceLocale: "ru", locales: { ru: { count: "{count, plural, one {# дубль} few {# дубля} many {# дублей} other {# дубля}}" } } });
  await i18n.setLocale("xx");
  expect([1, 3, 5, 21].map((count) => i18n.tPlugin("com.example.takes", "count", { count }))).toEqual(["1 дубль", "3 дубля", "5 дублей", "21 дубль"]);
});

test("missing_plugin_key_falls_back_to_source_language_not_raw_key", async () => {
  const i18n = fixtureI18n();
  i18n.addPluginCatalogue("com.example.grade", {
    sourceLocale: "de",
    locales: {
      de: { "panel.title": "Farbkorrektur", "panel.reset": "Zurücksetzen" },
      pt: { "panel.title": "Correção de cor" },
    },
  });
  await i18n.setLocale("pt-BR");
  expect(i18n.tPlugin("com.example.grade", "panel.title")).toBe("Correção de cor");
  expect(i18n.tPlugin("com.example.grade", "panel.reset")).toBe("Zurücksetzen");
  // A key the plugin has in no language, and a plugin with no catalogue, never show the key.
  expect(i18n.tPlugin("com.example.grade", "panel.gone")).toBe("");
  expect(i18n.tPlugin("com.example.absent", "panel.title")).toBe("");
  // The namespaces are apart: a first-party key is not a plugin's.
  expect(i18n.tPlugin("com.example.grade", "export.title")).toBe("");
});

test("a translation that cannot be formatted falls back to the next language", async () => {
  const i18n = fixtureI18n();
  i18n.addPluginCatalogue("com.example.broken", { sourceLocale: "en", locales: { en: { hello: "Hello, {name}" }, xx: { hello: "Xx {name, plural, one {x}" } } });
  await i18n.setLocale("xx");
  expect(i18n.tPlugin("com.example.broken", "hello", { name: "Ada" })).toBe("Hello, Ada");
});

test("switching_locale_notifies_subscribers_without_reload", async () => {
  const i18n = fixtureI18n();
  const seen: string[] = [];
  const unsubscribe = i18n.subscribe(() => seen.push(i18n.getSnapshot().locale));
  const before = i18n.getSnapshot();
  expect(before.locale).toBe("en");
  expect(i18n.getSnapshot()).toBe(before);

  await i18n.setLocale("xx");
  expect(seen).toEqual(["xx"]);
  expect(i18n.getSnapshot()).not.toBe(before);
  expect(i18n.t("export.title")).toBe("Xxport");

  // The same language again changes nothing; after unsubscribing, nothing is heard.
  await i18n.setLocale("xx");
  expect(seen).toEqual(["xx"]);
  unsubscribe();
  await i18n.setLocale("pt");
  expect(seen).toEqual(["xx"]);
  expect(i18n.t("export.title")).toBe("Exportar clipes");
});

test("the last language asked for wins when two are loading", async () => {
  const i18n = fixtureI18n();
  const first = i18n.setLocale("pt");
  const second = i18n.setLocale("xx");
  await Promise.all([first, second]);
  expect(i18n.getSnapshot().locale).toBe("xx");
});

test("a plugin catalogue that arrives is a change subscribers hear", () => {
  const i18n = fixtureI18n();
  let heard = 0;
  i18n.subscribe(() => heard++);
  i18n.addPluginCatalogue("com.example.late", { sourceLocale: "en", locales: { en: { title: "Late" } } });
  expect(heard).toBe(1);
  expect(i18n.tPlugin("com.example.late", "title")).toBe("Late");
});
