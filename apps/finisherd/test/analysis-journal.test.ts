// `analysis.run` in the diagnostics journal (8C Task 21, Decision 26) over a real fin-node
// `Journal`: a finished `plugin.analyze` job, a cache hit, the engine wiring, no free text, nothing
// while recording is off and refusals logged.
import { mkdtempSync, rmSync } from "node:fs";
import { hostname, tmpdir } from "node:os";
import { join } from "node:path";
import type { JobView } from "@finisher/contracts";
import type { Envelope, ExportPage } from "@finisher/core-types";
import { Journal } from "@finisher/fin-node";
import { afterEach, expect, test } from "vitest";
import { analysisRunOfJob, recordCacheHit, wireAnalysisJournal } from "../src/analysis/journal.ts";

let journal: Journal | undefined;
let dir: string | undefined;
afterEach(async () => {
  await journal?.close();
  journal = undefined;
  if (dir !== undefined) rmSync(dir, { recursive: true, force: true });
  dir = undefined;
});

function open(privacy: object): Journal {
  dir = mkdtempSync(join(tmpdir(), "fin-analysis-journal-"));
  journal = Journal.open(dir, JSON.stringify(privacy), hostname());
  return journal;
}

async function runs(j: Journal): Promise<Envelope[]> {
  const page = JSON.parse(await j.export(JSON.stringify({ kinds: ["analysis.run"] }), null, 1000)) as ExportPage;
  return page.lines;
}

const ARTIFACT = "01JC0000000000000000000003";

function job(over: Partial<JobView> & { plugin?: string; analyzer?: string; models?: string[]; language?: string } = {}): JobView {
  const { plugin = "@finisher/speech@1.0.0", analyzer = "speech", models = ["silero-vad", "parakeet-tdt-0.6b-v2"], language, ...rest } = over;
  return {
    id: "01JOB",
    kind: "plugin.analyze",
    kindVersion: 1,
    family: "plugin",
    params: { analyzer, artifact: ARTIFACT, input: { fingerprint: "fp", durationMs: 600_000, ...(language === undefined ? {} : { language }) }, models: models.map((id) => ({ id, sha256: "x", files: ["https://huggingface.co/secret/model.onnx"] })), params: {}, recipe: {} },
    owner: { kind: "system" },
    via: { plugin },
    priority: "normal",
    state: "succeeded",
    attempts: 1,
    maxAttempts: 2,
    warm: false,
    createdAt: 1_000,
    startedAt: 2_000,
    finishedAt: 62_000,
    result: { artifact: ARTIFACT, existed: false },
    ...rest,
  } as unknown as JobView;
}

test("a_succeeded_job_is_one_analysis_run", async () => {
  const j = open({ diagnostics: "on" });
  const logs: string[] = [];
  const events = new Set<(j: JobView) => void>();
  const stop = wireAnalysisJournal({ engine: { onDone: (l) => (events.add(l), () => events.delete(l)) }, journal: j, log: (_l, m) => logs.push(m) });
  const finished = job({ language: "uk" });
  for (const l of events) l(finished);
  // The engine may announce a job again after a restart: one entry.
  for (const l of events) l(finished);
  // Another kind and an unfinished job are not analyses.
  for (const l of events) l({ ...finished, id: "02", kind: "media.look" });
  for (const l of events) l({ ...finished, id: "03", state: "running", finishedAt: undefined } as unknown as JobView);
  const lines = await runs(j);
  expect(lines).toHaveLength(1);
  expect(lines[0]).toMatchObject({
    kind: "analysis.run",
    kv: 1,
    source: "finisherd",
    payload: { analyzer: { name: "finisher/speech/speech" }, models: [{ name: "silero-vad" }, { name: "parakeet-tdt-0.6b-v2" }], language: "uk", outcome: "succeeded", inputSecondsLog2: 10, rtfMilli: 100, provider: "cpu", cacheHit: false, attempts: 1 },
  });
  expect(lines[0]?.payload).toHaveProperty("artifact");
  expect(JSON.stringify(lines[0])).not.toContain("huggingface");
  expect(logs).toEqual([]);
  stop();
  expect(events.size).toBe(0);
});

test("a_failed_job_has_no_success_fields_and_a_registry_plugin_is_hashed", async () => {
  const j = open({ diagnostics: "on" });
  const failed = job({ plugin: "@acme/speech@2.0.0", state: "failed", attempts: 2, error: { code: "ANALYSIS_FAILED", message: "a transcript line the plugin printed", details: {} }, result: undefined });
  const logs: string[] = [];
  const events: Array<(j: JobView) => void> = [];
  wireAnalysisJournal({ engine: { onDone: (l) => (events.push(l), () => undefined) }, journal: j, log: (_l, m) => logs.push(m) });
  events[0]?.(failed);
  const [e] = await runs(j);
  expect(e?.payload).toMatchObject({ outcome: "failed", code: "ANALYSIS_FAILED", attempts: 2, language: "und", cacheHit: false });
  for (const absent of ["inputSecondsLog2", "rtfMilli", "artifact"]) expect(e?.payload).not.toHaveProperty(absent);
  const text = JSON.stringify(e);
  expect(text).not.toContain("acme");
  expect(text).not.toContain("silero");
  expect(text).not.toContain("transcript");
  expect((e?.payload as { analyzer: object }).analyzer).toHaveProperty("hashed");
  expect(logs).toEqual([]);
});

test("a_cache_hit_runs_no_model", async () => {
  const j = open({ diagnostics: "on" });
  recordCacheHit(j, () => undefined, { plugin: "@finisher/speech", analyzer: "speech", language: "en-US", durationMs: 3_000, artifact: ARTIFACT });
  const [e] = await runs(j);
  expect(e?.payload).toMatchObject({ analyzer: { name: "finisher/speech/speech" }, language: "en", outcome: "succeeded", cacheHit: true, attempts: 0, inputSecondsLog2: 2, provider: "cpu" });
  expect(e?.payload).not.toHaveProperty("models");
  expect(e?.payload).not.toHaveProperty("rtfMilli");
});

test("nothing_is_recorded_while_off_and_refusals_are_logged", async () => {
  const off = open({ diagnostics: "off" });
  let calls = 0;
  const spy = { enabled: off.enabled, recordAnalysis: () => void calls++ };
  recordCacheHit(spy, () => undefined, { plugin: "@finisher/speech", analyzer: "speech", artifact: ARTIFACT });
  expect(calls).toBe(0);
  expect(await runs(off)).toEqual([]);
  const logs: string[] = [];
  recordCacheHit({ enabled: true, recordAnalysis: () => { throw new Error("EVENT_INVALID nope"); } }, (_l, m) => logs.push(m), { plugin: "@finisher/speech", analyzer: "speech", artifact: ARTIFACT });
  expect(logs).toHaveLength(1);
  expect(logs[0]).toContain("refused");
});

test("a_job_that_names_no_plugin_is_skipped", () => {
  expect(analysisRunOfJob(job({ via: undefined } as unknown as Partial<JobView>))).toBeUndefined();
});
