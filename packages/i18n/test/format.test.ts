import { expect, test } from "vitest";
import { hostLocaleIs } from "./support/host.ts";
import { fixtureI18n, problemLog, translation } from "./support/i18n.ts";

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
  i18n.setPluginCatalogues({ "com.example.takes": { sourceLocale: "ru", locales: { ru: { count: "{count, plural, one {# дубль} few {# дубля} many {# дублей} other {# дубля}}" } } } });
  await i18n.setLocale("xx");
  expect([1, 3, 5, 21].map((count) => i18n.tPlugin("com.example.takes", "count", { count }))).toEqual(["1 дубль", "3 дубля", "5 дублей", "21 дубль"]);
});

test("a language the runtime has no rules for takes English plurals and numbers, not the machine's", async () => {
  // Japanese has one plural form and no "one": a machine set to it must not choose the form.
  hostLocaleIs("ja");
  expect(new Intl.PluralRules("xx").select(1)).toBe("other");
  const i18n = fixtureI18n();
  await i18n.setLocale("xx");
  expect(i18n.t("clips.count", { count: 1 })).toBe("1 xx");
  expect(i18n.t("clips.count", { count: 2 })).toBe("2 xxs");
});

test("missing_plugin_key_falls_back_to_source_language_not_raw_key", async () => {
  const log = problemLog();
  const i18n = fixtureI18n(log);
  i18n.setPluginCatalogues({
    "com.example.grade": {
      sourceLocale: "de",
      locales: {
        de: { "panel.title": "Farbkorrektur", "panel.reset": "Zurücksetzen" },
        pt: { "panel.title": "Correção de cor" },
      },
    },
  });
  await i18n.setLocale("pt-BR");
  expect(i18n.tPlugin("com.example.grade", "panel.title")).toBe("Correção de cor");
  expect(i18n.tPlugin("com.example.grade", "panel.reset")).toBe("Zurücksetzen");
  // A key in a parent or in the source language is how a partial translation works: nothing to report.
  expect(log.rows).toEqual([]);
  // A key the plugin has in no language, and a plugin with no catalogue, never show the key.
  expect(i18n.tPlugin("com.example.grade", "panel.gone")).toBe("");
  expect(i18n.tPlugin("com.example.absent", "panel.title")).toBe("");
  // The namespaces are apart: a first-party key is not a plugin's.
  expect(i18n.tPlugin("com.example.grade", "export.title")).toBe("");
  expect(log.rows).toEqual([
    ["com.example.grade", "panel.gone", "pt-BR", "missing"],
    ["com.example.absent", "panel.title", "pt-BR", "missing"],
    ["com.example.grade", "export.title", "pt-BR", "missing"],
  ]);
});

test("a message that cannot be shown falls to the next language, and is reported once", async () => {
  const log = problemLog();
  const i18n = fixtureI18n(log);
  i18n.setPluginCatalogues({ "com.example.broken": { sourceLocale: "en", locales: { en: { hello: "Hello, {name}" }, xx: { hello: "Xx {name, plural, one {x}" } } } });
  await i18n.setLocale("xx");
  // Not ICU in the shown language: the source language has the words.
  expect(i18n.tPlugin("com.example.broken", "hello", { name: "Ada" })).toBe("Hello, Ada");
  expect(i18n.tPlugin("com.example.broken", "hello", { name: "Ada" })).toBe("Hello, Ada");
  expect(log.rows).toEqual([["com.example.broken", "hello", "xx", "syntax"]]);

  // A value the message needs is not given: no language can show it, and each says so.
  log.rows.length = 0;
  expect(i18n.t("greeting", {} as { name: string })).toBe("");
  expect(i18n.t("greeting", {} as { name: string })).toBe("");
  expect(log.rows).toEqual([
    [null, "greeting", "xx", "values"],
    [null, "greeting", "en", "values"],
  ]);

  // A key that is in no catalogue renders empty, never as the key.
  log.rows.length = 0;
  expect(i18n.t("export.gone" as "export.title")).toBe("");
  expect(i18n.t("export.gone" as "export.title")).toBe("");
  expect(log.rows).toEqual([[null, "export.gone", "xx", "missing"]]);
});

test("one bad entry in a translation falls back for its key; the rest of the language is shown", async () => {
  const log = problemLog();
  const i18n = fixtureI18n({
    ...log,
    translations: {
      "messages/xx.json": async () => ({ greeting: { message: "" }, "export.title": { message: "Xxport" }, "clips.count": "not an entry" }),
      "messages/pt.json": async () => ["not", "a", "catalogue"],
    },
  });
  await i18n.setLocale("xx");
  expect(i18n.getSnapshot().locale).toBe("xx");
  expect(i18n.t("export.title")).toBe("Xxport");
  expect(i18n.t("greeting", { name: "Ada" })).toBe("Hello, Ada");
  expect(i18n.t("clips.count", { count: 2 })).toBe("2 clips");
  expect(log.rows).toEqual([
    [null, "greeting", "xx", "empty"],
    [null, "clips.count", "xx", "empty"],
  ]);

  // A file that is not a catalogue at all: its language is shown in English words.
  log.rows.length = 0;
  await i18n.setLocale("pt");
  expect(i18n.getSnapshot().locale).toBe("pt");
  expect(i18n.t("export.title")).toBe("Export clips");
  expect(log.rows).toEqual([[null, "", "pt", "bad-file"]]);
});

test("a file not named after a language is left out and reported, not thrown when the app loads", () => {
  const log = problemLog();
  const file = async () => translation({ "export.title": "X" });
  const i18n = fixtureI18n({
    ...log,
    translations: { "messages/pt_BR.json": file, "messages/readme.json": file, "messages/pt-br.json": file, "messages/pt-BR.json": file, "messages/en.json": file, "messages/xx.json": file },
  });
  expect(i18n.availableLocales()).toEqual(["en", "pt-BR", "xx"]);
  expect(log.rows).toEqual([
    [null, "", "en", "duplicate-locale"],
    [null, "", "pt-br", "duplicate-locale"],
    [null, "", "pt_BR", "bad-locale"],
    [null, "", "readme", "bad-locale"],
  ]);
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

test("the last language asked for wins when the first one's file arrives last", async () => {
  const [pt, xx] = [Promise.withResolvers<unknown>(), Promise.withResolvers<unknown>()];
  const i18n = fixtureI18n({ translations: { "messages/pt.json": () => pt.promise, "messages/xx.json": () => xx.promise } });
  const seen: string[] = [];
  i18n.subscribe(() => seen.push(i18n.getSnapshot().locale));

  const first = i18n.setLocale("pt");
  const second = i18n.setLocale("xx");
  xx.resolve(translation({ "export.title": "Xxport" }));
  await second;
  expect(i18n.t("export.title")).toBe("Xxport");
  pt.resolve(translation({ "export.title": "Exportar clipes" }));
  await first;

  expect(seen).toEqual(["xx"]);
  expect(i18n.t("export.title")).toBe("Xxport");
});

test("plugin catalogues that arrive together are one change; one can be replaced or taken away", async () => {
  const i18n = fixtureI18n();
  let heard = 0;
  i18n.subscribe(() => heard++);
  i18n.setPluginCatalogues({
    "com.example.late": { sourceLocale: "en", locales: { en: { title: "Late" } } },
    "com.example.later": { sourceLocale: "en", locales: { en: { title: "Later" } } },
  });
  expect(heard).toBe(1);
  expect(i18n.tPlugin("com.example.late", "title")).toBe("Late");
  expect(i18n.tPlugin("com.example.later", "title")).toBe("Later");

  i18n.setPluginCatalogues({ "com.example.late": { sourceLocale: "en", locales: { en: { title: "Late, again" } } }, "com.example.later": null });
  expect(heard).toBe(2);
  expect(i18n.tPlugin("com.example.late", "title")).toBe("Late, again");
  expect(i18n.tPlugin("com.example.later", "title")).toBe("");
});

test("a plugin's language tags are read as tags, however they are written; what is not a tag is reported", async () => {
  const log = problemLog();
  const i18n = fixtureI18n(log);
  i18n.setPluginCatalogues({
    "com.example.grade": { sourceLocale: "DE", locales: { de: { title: "Farbkorrektur" }, "pt-br": { title: "Correção de cor" }, pt_PT: { title: "never read" } } },
    "com.example.untagged": { sourceLocale: "not a tag", locales: { en: { title: "Untagged", empty: "" } } },
  });
  await i18n.setLocale("pt-BR");
  expect(i18n.tPlugin("com.example.grade", "title")).toBe("Correção de cor");
  await i18n.setLocale("xx");
  expect(i18n.tPlugin("com.example.grade", "title")).toBe("Farbkorrektur");
  // A source language that is not a tag is taken as English, so the plugin's English words still show.
  expect(i18n.tPlugin("com.example.untagged", "title")).toBe("Untagged");
  expect(log.rows).toEqual([
    ["com.example.grade", "", "pt_PT", "bad-locale"],
    ["com.example.untagged", "", "not a tag", "bad-locale"],
    ["com.example.untagged", "empty", "en", "empty"],
  ]);
});

test("a plugin's catalogue that is no catalogue is left out and reported; the rest of the batch is set, and nothing is thrown", async () => {
  const log = problemLog();
  const i18n = fixtureI18n(log);
  let heard = 0;
  i18n.subscribe(() => heard++);
  i18n.setPluginCatalogues({
    "com.example.text": "not a catalogue",
    "com.example.list": ["en"],
    "com.example.bare": { sourceLocale: "en" },
    "com.example.flat": { sourceLocale: "en", locales: "en" },
    "com.example.good": { sourceLocale: "en", locales: { en: { title: "Good" } } },
  } as never);
  expect(i18n.tPlugin("com.example.good", "title")).toBe("Good");
  expect(heard).toBe(1);
  expect(log.rows).toEqual([
    ["com.example.text", "", "", "bad-file"],
    ["com.example.list", "", "", "bad-file"],
    ["com.example.bare", "", "", "bad-file"],
    ["com.example.flat", "", "", "bad-file"],
  ]);
});

test("a plugin's catalogue that is no catalogue leaves the one the plugin had in place", () => {
  const i18n = fixtureI18n();
  i18n.setPluginCatalogues({ "com.example.grade": { sourceLocale: "en", locales: { en: { title: "Grade" } } } });
  i18n.setPluginCatalogues({ "com.example.grade": { sourceLocale: "en" } } as never);
  expect(i18n.tPlugin("com.example.grade", "title")).toBe("Grade");
});

test("two of a plugin's tags that are one language after case folding: the first is kept, the second reported", async () => {
  const log = problemLog();
  const i18n = fixtureI18n(log);
  i18n.setPluginCatalogues({ "com.example.grade": { sourceLocale: "en", locales: { "pt-BR": { title: "Primeiro" }, "pt-br": { title: "Segundo" }, en: { title: "Grade" } } } });
  await i18n.setLocale("pt-BR");
  expect(i18n.tPlugin("com.example.grade", "title")).toBe("Primeiro");
  expect(log.rows).toEqual([["com.example.grade", "", "pt-br", "duplicate-locale"]]);
});
