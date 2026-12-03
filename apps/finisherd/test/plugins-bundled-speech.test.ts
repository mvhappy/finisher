// The bundled `@finisher/speech` package (8C Task 21; Decisions 18 and 24): the repository's tree
// holds no executable, so an unverified (dev or test) build leaves it out; a folder assembled by
// `scripts/bundle-native-plugins.mjs` installs it (a code plugin, off until enabled); a changed
// executable under hashes that cover it is a mismatch; and until a language passes the gate it
// offers none, so every analysis is `ANALYSIS_LANGUAGE_UNSUPPORTED` unless a test-hooks build
// sets `FIN_TEST_SPEECH_LANGUAGES`.
import { appendFileSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { describe, expect, test } from "vitest";
import { PluginCommandArgs } from "@finisher/fin-node";
import { assemble, platformOf } from "../../../scripts/bundle-native-plugins.mjs";
import { type AnalyzerRow, chooseAnalyzer, pickAnalyzer, setAnalyzerSource } from "../src/analysis/choose.ts";
import { resolveAnalyzerParams } from "../src/analysis/params.ts";
import { analyzerSourceOf } from "../src/analysis/run-wiring.ts";
import { testSpeechLanguages, withTestLanguages } from "../src/analysis/test-hooks.ts";
import { failure, hooks, plugins, run } from "./support/plugins-fixture.ts";

const f = plugins();
const REAL = fileURLToPath(new URL("../../../resources/plugins/bundled", import.meta.url));
const SPEECH = "@finisher/speech";
const CAPTIONS = "@finisher/captions-basic";
/** P0 Task 8: the formats pack ships beside them. */
const FORMATS_OK = { id: "@finisher/formats", version: "1.0.0", ok: true };
/** P0 Task 10: and the agents pack, which sorts first. */
const AGENTS_OK = { id: "@finisher/agents", version: "1.0.0", ok: true };
const PLATFORM = platformOf()!;

/** The bundled folder assembled for this platform with a stand-in executable. */
function assembled(): string {
  const exec = join(f.tmp, "fin-analyze-stand-in");
  writeFileSync(exec, "#!/bin/sh\nexit 0\n");
  const out = join(f.tmp, "assembled");
  assemble({ bundled: REAL, out, exec, platform: PLATFORM });
  return out;
}
const execOf = (root: string) => {
  const m = JSON.parse(readFileSync(join(root, "speech", "finisher-plugin.json"), "utf8")) as { runtime: { exec: Record<string, string> } };
  return join(root, "speech", ...m.runtime.exec[PLATFORM]!.split("/"));
};

/**
 * An installed, enabled speech package's analyzer rows as the server's source answers them. This
 * fixture runs no code host (`plugin.enable` of a code plugin needs one), so the row's switch is
 * set as an enable sets it.
 */
async function enabledSpeech() {
  const s = f.service({ bundledRoot: assembled() });
  await run(s.plugins.syncBundled());
  expect(s.tables.setState(SPEECH, true, "active", 1)).toBe(true);
  return { s, source: analyzerSourceOf({ serverData: f.serverData, tables: s.tables }) };
}

describe("the package in this (unverified) build", () => {
  test("dev_build_reports_executables_unverified: the repository's tree leaves speech out", async () => {
    const s = f.service();
    expect(s.native.bundledExecutables()).toBe("unverified");
    const status = await run(s.plugins.syncBundled());
    expect(status.executables).toBe("unverified");
    expect(status.plugins).toEqual([AGENTS_OK, { id: CAPTIONS, version: "1.0.0", ok: true }, FORMATS_OK]);
    expect(s.tables.installedOne(SPEECH)).toBeUndefined();
    // The compiled-in entry has the platform-free hash only; `plugin.list` shows what it did.
    const entry = (JSON.parse(s.native.bundledList()) as Array<Record<string, unknown>>).find((e) => e.id === SPEECH);
    expect(entry).toMatchObject({ id: SPEECH, version: "0.1.0" });
    expect([typeof entry?.restHash, entry?.treeHash]).toEqual(["string", undefined]);
    const list = await run(s.h["plugin.list"]());
    expect(list.bundled).toEqual({ integrity: "hashesOnly", plugins: [AGENTS_OK, { id: CAPTIONS, version: "1.0.0", ok: true }, FORMATS_OK] });
  });

  test("an assembled folder installs speech as a bundled code plugin, off until enabled", async () => {
    const root = assembled();
    const s = f.service({ bundledRoot: root });
    const status = await run(s.plugins.syncBundled());
    expect(status.plugins).toEqual([
      AGENTS_OK,
      { id: CAPTIONS, version: "1.0.0", ok: true },
      FORMATS_OK,
      { id: SPEECH, version: "0.1.0", ok: true },
    ]);
    expect(s.tables.installedFull(SPEECH)).toMatchObject({ source: "bundled", kind: "code", enabled: false, state: "disabled", version: "0.1.0" });
    // The staged tree is the assembled one, executable included.
    expect(s.tables.installedFull(SPEECH)?.treeHash).toBe(hooks.treeHash(join(root, "speech")));
    expect(s.tables.grants(SPEECH).map((g) => (JSON.parse(g) as { perm: string }).perm)).toEqual(["media:read"]);
    // A second start changes nothing.
    const before = f.snapshot();
    await run(s.plugins.syncBundled());
    expect(f.snapshot()).toEqual(before);
  });
});

describe("hashes that cover the executable", () => {
  test("tampered_executable_refused: PLUGIN_BUNDLED_MISMATCH, the installed copy revoked", async () => {
    const root = assembled();
    const s = f.service({ bundledRoot: root });
    // A verified build's entry: the whole assembled tree and the platform-free hash.
    const compiled = JSON.parse(s.native.bundledList()) as Array<{ id: string; version: string; treeHash?: string; restHash?: string }>;
    const list = compiled.map((e) => (e.id === SPEECH ? { ...e, treeHash: hooks.treeHash(join(root, "speech")) } : e));
    s.native.setBundledForTest(JSON.stringify(list));
    await run(s.plugins.syncBundled());
    expect(s.tables.installedOne(SPEECH)?.state).toBe("disabled");
    appendFileSync(execOf(root), "# changed\n");
    const status = await run(s.plugins.syncBundled());
    expect(status.plugins.find((p) => p.id === SPEECH)).toEqual({ id: SPEECH, version: "0.1.0", ok: false, code: "PLUGIN_BUNDLED_MISMATCH" });
    expect(s.tables.installedOne(SPEECH)?.state).toBe("revoked");
    const verified = JSON.parse(await s.native.bundledVerify(root)) as Array<{ id: string; reason?: string }>;
    expect(verified.find((v) => v.id === SPEECH)?.reason).toBe("executable");
  });
});

describe("languages (Decision 24)", () => {
  test("interim_package_supports_no_language: ANALYSIS_LANGUAGE_UNSUPPORTED without the test hook", async () => {
    const { source } = await enabledSpeech();
    const rows = source(undefined);
    expect(rows.map((r) => [r.id, r.plugin.bundled, r.contribution.appliesTo.languages])).toEqual([[`${SPEECH}:speech`, true, []]]);
    const restore = setAnalyzerSource(withTestLanguages(source, {}));
    try {
      for (const language of ["en", "uk", undefined]) {
        const e = await failure(chooseAnalyzer("transcript", language));
        expect(e?.code).toBe("ANALYSIS_LANGUAGE_UNSUPPORTED");
        expect(e?.details).toMatchObject({ supported: [] });
      }
    } finally {
      restore();
    }
  });

  test("the test hook enables the listed languages of the bundled speech analyzer only", async () => {
    const { source } = await enabledSpeech();
    const hooked = withTestLanguages(source, { FIN_TEST_SPEECH_LANGUAGES: "en,de" });
    const pick = (language: string) => pickAnalyzer(hooked(undefined), "transcript", language) as AnalyzerRow & { code?: string };
    expect(pick("en").id).toBe(`${SPEECH}:speech`);
    expect(pick("de").id).toBe(`${SPEECH}:speech`);
    expect(pick("fr").code).toBe("ANALYSIS_LANGUAGE_UNSUPPORTED");
    // A non-bundled row of another plugin is left as it is.
    const other = { ...source(undefined)[0]!, id: "@acme/speech:speech", plugin: { ...source(undefined)[0]!.plugin, id: "@acme/speech", bundled: false } };
    expect(withTestLanguages(() => [other], { FIN_TEST_SPEECH_LANGUAGES: "en" })(undefined)[0]!.contribution.appliesTo.languages).toEqual([]);
    // Without a test-hooks build the variable is never read.
    expect(withTestLanguages(source, { FIN_TEST_SPEECH_LANGUAGES: "en" }, { testHooks: false })).toBe(source);
    // A bad value refuses start.
    expect(() => testSpeechLanguages("en,pt-BR")).toThrow(/FIN_TEST_SPEECH_LANGUAGES/);
    expect(() => testSpeechLanguages("")).toThrow(/FIN_TEST_SPEECH_LANGUAGES/);
    expect(testSpeechLanguages(undefined)).toBeUndefined();
  });

  test("the params: defaults are the full raw map and validate; corrector rules are refused", async () => {
    const { source } = await enabledSpeech();
    const row = source(undefined)[0]!;
    const six = { en: "raw", uk: "raw", de: "raw", es: "raw", fr: "raw", pt: "raw" };
    expect(await run(resolveAnalyzerParams(row, undefined))).toEqual({ endRules: six });
    expect(await run(resolveAnalyzerParams(row, { endRules: { en: "raw+20" } }))).toEqual({ endRules: { ...six, en: "raw+20" } });
    expect(new PluginCommandArgs(row.contribution.params as object).validate(row.contribution.defaults).ok).toBe(true);
    expect((await failure(resolveAnalyzerParams(row, { endRules: { en: "corrector" } })))?.code).toBe("INVALID_REQUEST");
    expect((await failure(resolveAnalyzerParams(row, { endRules: { "pt-BR": "raw" } })))?.code).toBe("INVALID_REQUEST");
    expect((await failure(resolveAnalyzerParams(row, { language: "en" })))?.code).toBe("INVALID_REQUEST");
  });
});
