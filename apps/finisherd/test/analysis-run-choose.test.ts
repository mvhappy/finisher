// Analyzer choice, params and recipes (plan 8C Task 17-run, Decisions 1, 12, 19; fc §4.4–4.6):
// `chooseAnalyzer` names, then bundled, then `ANALYZER_NOT_FOUND`, within `appliesTo.languages`;
// `resolveAnalyzerParams` merges over the defaults and checks the schema; the recipe hashes the
// resolved values, the qualified analyzer, the canonical language and the loaded runtime's version.
import type { AnalyzerContribution } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { type AnalyzerRow, analyzersFor, chooseAnalyzer, pluginOfCall, setAnalyzerSource } from "../src/analysis/choose.ts";
import { resolveAnalyzerParams } from "../src/analysis/params.ts";
import { canonicalLanguage, feedOf, NO_RUNTIME, recipeOf, runtimeClassOf } from "../src/analysis/recipe.ts";
import { finError } from "../src/errors.ts";

const SHA = "a".repeat(64);

function contribution(o: Partial<AnalyzerContribution> = {}): AnalyzerContribution {
  return {
    id: "transcribe",
    version: "1.0.0",
    kv: 1,
    artifact: "transcript",
    inputs: { pcm: "pcm16m" },
    appliesTo: { media: ["audio"] },
    params: { type: "object", additionalProperties: false, properties: { beam: { type: "integer", minimum: 1, maximum: 8 }, mode: { type: "string", enum: ["fast", "exact"] } } },
    defaults: { beam: 2, mode: "fast" },
    resources: { memoryMiB: 512, threads: 1 },
    ...o,
  } as AnalyzerContribution;
}

function row(plugin: string, o: { bundled?: boolean; contribution?: Partial<AnalyzerContribution>; models?: boolean } = {}): AnalyzerRow {
  const c = contribution(o.contribution);
  return {
    id: `${plugin}:${c.id}`,
    plugin: { id: plugin, version: "1.0.0", source: o.bundled === true ? "bundled" : "registry", bundled: o.bundled === true },
    grants: [{ perm: "media:read" }],
    contribution: c,
    models: o.models === true ? [{ id: "asr", url: "https://models.example.org/asr.onnx", sha256: SHA, bytes: 4, license: "MIT", purpose: "asr" } as never] : [],
  };
}

const uninstall: Array<() => void> = [];
afterEach(() => {
  for (const u of uninstall.splice(0).reverse()) u();
});
const source = (rows: ReadonlyArray<AnalyzerRow>, only?: (projectId: string | undefined) => boolean) => uninstall.push(setAnalyzerSource((p) => (only === undefined || only(p) ? rows : [])));
const choose = (kind: string, language?: string, named?: string, projectId?: string) => Effect.runPromise(Effect.result(chooseAnalyzer(kind, language, projectId, named)));
const codeOf = (r: Awaited<ReturnType<typeof choose>>) => (r._tag === "Success" ? r.success.id : r.failure.code);

describe("chooseAnalyzer", () => {
  test("choose_named_then_bundled_then_not_found", async () => {
    const bundled = row("@finisher/speech", { bundled: true });
    const other = row("@acme/asr");
    source([other, bundled]);
    // Named by its qualified id: that one, bundled or not.
    expect(codeOf(await choose("transcript", undefined, "@acme/asr:transcribe"))).toBe("@acme/asr:transcribe");
    // A short name resolves only to a bundled analyzer (fc §2.3).
    expect(codeOf(await choose("transcript", undefined, "transcribe"))).toBe("@finisher/speech:transcribe");
    // Unnamed: the bundled one.
    expect(codeOf(await choose("transcript"))).toBe("@finisher/speech:transcribe");
    // Without a bundled one, nothing is chosen unnamed (8I's defaults will), and a short name finds none.
    source([other]);
    expect(codeOf(await choose("transcript"))).toBe("ANALYZER_NOT_FOUND");
    expect(codeOf(await choose("transcript", undefined, "transcribe"))).toBe("ANALYZER_NOT_FOUND");
    // An unknown name, another kind, a reserved kind: not found.
    const unknown = await choose("transcript", undefined, "@acme/asr:nope");
    expect(unknown._tag === "Failure" && unknown.failure).toMatchObject({ code: "ANALYZER_NOT_FOUND", details: { kind: "transcript", analyzer: "@acme/asr:nope" } });
    expect(codeOf(await choose("scenes"))).toBe("ANALYZER_NOT_FOUND");
  });

  test("choose_respects_language_applies_to", async () => {
    const en = row("@finisher/speech", { bundled: true, contribution: { appliesTo: { media: ["audio"], languages: ["en"] } } });
    const any = row("@acme/asr", { contribution: { appliesTo: { media: ["audio"] } } });
    source([en, any]);
    expect(codeOf(await choose("transcript", "en"))).toBe("@finisher/speech:transcribe");
    // No language asked: one that lists languages detects among them.
    expect(codeOf(await choose("transcript"))).toBe("@finisher/speech:transcribe");
    // A language the bundled one does not cover: the unbundled one fits but is not chosen unnamed.
    expect(codeOf(await choose("transcript", "de"))).toBe("ANALYZER_NOT_FOUND");
    expect(codeOf(await choose("transcript", "de", "@acme/asr:transcribe"))).toBe("@acme/asr:transcribe");
    // A named analyzer that does not cover it, or none that does: the language's refusal.
    const named = await choose("transcript", "de", "@finisher/speech:transcribe");
    expect(named._tag === "Failure" && named.failure).toMatchObject({ code: "ANALYSIS_LANGUAGE_UNSUPPORTED", details: { language: "de", supported: ["en"] } });
    // An empty list is no language (Decision 24: the gate passed none yet), even for detection.
    source([row("@finisher/speech", { bundled: true, contribution: { appliesTo: { media: ["audio"], languages: [] } } })]);
    const none = await choose("transcript");
    expect(none._tag === "Failure" && none.failure).toMatchObject({ code: "ANALYSIS_LANGUAGE_UNSUPPORTED", details: { language: "und", supported: [] } });
    expect(codeOf(await choose("transcript", "en"))).toBe("ANALYSIS_LANGUAGE_UNSUPPORTED");
  });

  test("analyzers_for_project_is_the_one_site", async () => {
    // The choice reads the source installed for the server, per project: 8I narrows it there.
    expect(analyzersFor("p1")).toEqual([]);
    const bundled = row("@finisher/speech", { bundled: true });
    source([bundled], (p) => p !== "p-off");
    expect(analyzersFor("p1")).toEqual([bundled]);
    expect(codeOf(await choose("transcript", undefined, undefined, "p1"))).toBe("@finisher/speech:transcribe");
    expect(codeOf(await choose("transcript", undefined, undefined, "p-off"))).toBe("ANALYZER_NOT_FOUND");
    expect(pluginOfCall("analysis.run", { projectId: "p-off", kind: "transcript" })).toBeUndefined();
  });

  test("plugin_of_call_names_the_analyzer_plugin", () => {
    source([row("@finisher/speech", { bundled: true, contribution: { appliesTo: { media: ["audio"], languages: ["en"] } } }), row("@acme/asr")]);
    expect(pluginOfCall("analysis.run", { projectId: "p1", asset: "a1", kind: "transcript" })).toBe("@finisher/speech");
    expect(pluginOfCall("analysis.run", { projectId: "p1", asset: "a1", kind: "transcript", analyzer: "@acme/asr:transcribe" })).toBe("@acme/asr");
    expect(pluginOfCall("analysis.runLibrary", { library: "l", fingerprint: "f", kind: "transcript", language: "EN" })).toBe("@finisher/speech");
    // A call that would be refused, or any other RPC: no plugin.
    expect(pluginOfCall("analysis.run", { projectId: "p1", kind: "transcript", language: "de" })).toBeUndefined();
    expect(pluginOfCall("analysis.run", { projectId: "p1", kind: "transcript", language: "not a tag" })).toBeUndefined();
    expect(pluginOfCall("analysis.get", { projectId: "p1", asset: "a1", kind: "transcript" })).toBeUndefined();
    expect(pluginOfCall("analysis.run", null)).toBeUndefined();
  });
});

describe("resolveAnalyzerParams", () => {
  const resolve = (r: AnalyzerRow, req: unknown) => Effect.runPromise(Effect.result(resolveAnalyzerParams(r, req)));

  test("params_outside_schema_refused", async () => {
    const r = row("@finisher/speech", { bundled: true });
    for (const bad of [{ beam: 99 }, { mode: "slow" }, { other: 1 }, [1], "x"]) {
      const got = await resolve(r, bad);
      expect(got._tag === "Failure" && got.failure, JSON.stringify(bad)).toMatchObject({ code: "INVALID_REQUEST", details: { field: "params" } });
    }
    // A default the schema refuses is the analyzer's fault, refused the same way.
    const broken = row("@acme/asr", { contribution: { defaults: { beam: 0 } } });
    expect((await resolve(broken, undefined))._tag).toBe("Failure");
  });

  test("merges the request over the defaults", async () => {
    const r = row("@finisher/speech", { bundled: true, contribution: { params: { type: "object", additionalProperties: false, properties: { beam: { type: "integer" }, vad: { type: "object", additionalProperties: false, properties: { minMs: { type: "integer" }, maxMs: { type: "integer" } } } } }, defaults: { beam: 2, vad: { minMs: 250, maxMs: 30_000 } } } });
    const got = await resolve(r, { vad: { minMs: 100 } });
    expect(got._tag === "Success" && got.success).toEqual({ beam: 2, vad: { minMs: 100, maxMs: 30_000 } });
    expect((await resolve(r, undefined))._tag === "Success").toBe(true);
  });
});

describe("recipes", () => {
  const ort = () => ({ dir: "/nowhere", version: "1.31.0" });
  const make = (r: AnalyzerRow, params: Record<string, unknown>, language?: string, runtime = runtimeClassOf(r, ort)) => {
    if ("code" in runtime) throw new Error("no runtime");
    return Effect.runPromise(recipeOf({ row: r, params, fingerprint: "fp2:x", language, feed: feedOf("ffmpeg-7"), runtime }));
  };

  test("recipe_runtime_class_from_loaded_ort", async () => {
    const withModels = row("@finisher/speech", { bundled: true, models: true });
    expect(runtimeClassOf(withModels, ort)).toEqual({ ort: "1.31.0", provider: "cpu" });
    const a = await make(withModels, {});
    const b = await make(withModels, {}, undefined, runtimeClassOf(withModels, () => ({ dir: "/x", version: "1.32.0" })));
    expect(a.recipe.runtime.ort).toBe("1.31.0");
    expect(a.artifact).not.toBe(b.artifact);
    // No runtime on this host: an analyzer with models cannot run; one without loads none.
    const none = () => finError("PLUGIN_RUNTIME_UNAVAILABLE", "none", { runtime: "onnxruntime", reason: "notBundled" });
    expect(runtimeClassOf(withModels, none)).toMatchObject({ code: "PLUGIN_RUNTIME_UNAVAILABLE" });
    const plain = row("@acme/asr");
    expect(runtimeClassOf(plain, none)).toEqual({ ort: NO_RUNTIME, provider: "cpu" });
    expect(runtimeClassOf(plain, ort)).toEqual({ ort: NO_RUNTIME, provider: "cpu" });
  });

  test("recipe_hashes_resolved_params_only", async () => {
    const r = row("@finisher/speech", { bundled: true });
    const resolved = (req: unknown) => Effect.runPromise(resolveAnalyzerParams(r, req));
    // The same values, given or defaulted: one recipe.
    const given = await make(r, await resolved({ beam: 2, mode: "fast" }));
    const defaulted = await make(r, await resolved(undefined));
    expect(given.artifact).toBe(defaulted.artifact);
    expect(given.recipe.spec.params).toEqual({ beam: 2, mode: "fast" });
    // Another value, or a moved default: another recipe.
    expect((await make(r, await resolved({ beam: 3 }))).artifact).not.toBe(given.artifact);
    const moved = row("@finisher/speech", { bundled: true, contribution: { defaults: { beam: 4, mode: "fast" } } });
    expect((await make(moved, await Effect.runPromise(resolveAnalyzerParams(moved, undefined)))).artifact).not.toBe(given.artifact);
    // The analyzer is qualified by its plugin: another plugin's analyzer of the same id is another recipe.
    expect(given.recipe.spec.analyzer).toBe("@finisher/speech:transcribe");
    expect((await make(row("@acme/speech", { bundled: true }), await resolved(undefined))).artifact).not.toBe(given.artifact);
  });

  test("the language is one spelling and moves the id", async () => {
    const r = row("@finisher/speech", { bundled: true });
    const lang = (t: string) => Effect.runPromise(canonicalLanguage(t));
    expect(await lang("DE")).toBe("de");
    expect(await lang("pt-br")).toBe("pt-BR");
    const de = await make(r, {}, await lang("de"));
    expect((await make(r, {}, await lang("DE"))).artifact).toBe(de.artifact);
    expect((await make(r, {}, await lang("uk"))).artifact).not.toBe(de.artifact);
    expect((await make(r, {})).artifact).not.toBe(de.artifact);
    expect(de.recipe.input.language).toBe("de");
    const bad = await Effect.runPromise(Effect.result(canonicalLanguage("de_DE")));
    expect(bad._tag === "Failure" && bad.failure).toMatchObject({ code: "INVALID_REQUEST", details: { field: "language" } });
  });
});
