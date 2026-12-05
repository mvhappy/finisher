// End to end through the cache's adoption at open (plan 8C Task 17, read half; Gitea #684
// decision 9): a transcript written as the host's commit leaves it (`<hex16>.json` beside its
// `<hex16>.meta.json` under `<server-data>/cache/analysis/transcript/`) while the server is
// stopped is adopted at the next start, and `analysis.get` by an asset of its fingerprint finds
// it. This is how `fin`'s tests seed transcripts (`crates/fin/tests/support/analysis.rs`): no
// test hook in shipped code. A cross-project hit needs the server's evidence (Gitea #684): the
// asset's real file here; a project that only names the fingerprint gets a miss.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { open } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { AnalysisPage } from "@finisher/contracts";
import type { Recipe } from "@finisher/core-types";
import { analysisArtifactRef, blake3Hex } from "@finisher/fin-node";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { sampledFingerprintOf } from "../src/media/asset-url.ts";
import { AgentServer } from "./support/agent-server.ts";
import { addAsset, commit, connectProved, minted, type NdjsonClient, ok, type RunningServer, startServer, tx } from "./support/ndjson-client.ts";

let tmp: string;
let serverData: string;
let server: RunningServer | AgentServer | undefined;
let client: NdjsonClient | undefined;

/** The server's own switches: a test server never takes them from the environment the tests run in. */
const SERVER_SWITCHES = ["DO_NOT_TRACK", "FIN_DIAGNOSTICS", "FIN_TRAINING", "FIN_SERVER_DATA"] as const;

beforeEach(() => {
  for (const k of SERVER_SWITCHES) vi.stubEnv(k, undefined);
  tmp = mkdtempSync(join(tmpdir(), "finisherd-analysis-adopt-"));
  serverData = join(tmp, "sd");
});

afterEach(async () => {
  await client?.close().catch(() => undefined);
  client = undefined;
  await server?.stop();
  server = undefined;
  vi.unstubAllEnvs();
  rmSync(tmp, { recursive: true, force: true });
});

/**
 * A fresh server in this process and a client of it: the test checks what a server adopts at its
 * start (after a clean stop), not the server's process, and a spawned one costs ~1 CPU-s to load
 * the server graph per start. On Windows it is spawned: a server there takes native state the
 * process keeps after its stop (the ACL broker's handles, the token's and threads' DACLs).
 */
async function start(): Promise<NdjsonClient> {
  if (process.platform === "win32") server = await startServer(serverData);
  else {
    const s = new AgentServer(serverData);
    s.likeSpawned = true;
    server = s;
    await s.start();
  }
  client = await connectProved(server);
  return client;
}

async function stop(): Promise<void> {
  await client?.close();
  client = undefined;
  await server?.stop();
  server = undefined;
}

test("a transcript adopted at open answers analysis.get by asset", { timeout: 120_000 }, async () => {
  let c = await start();
  const { projectId } = ok<{ projectId: string }>(await c.call("project.create", { dir: join(tmp, "p"), name: "Demo", rate: "30" }));
  // The seed serves no project: the asset reaches it on the server's evidence that the project
  // holds the file (Gitea #684), here the live check of a real file with its real fingerprint.
  const file = join(tmp, "p", "media", "a.mov");
  mkdirSync(join(file, ".."), { recursive: true });
  writeFileSync(file, "seeded footage");
  const fh = await open(file, "r");
  const st = await fh.stat({ bigint: true });
  const fingerprint = await sampledFingerprintOf(fh, st.size, st.mtimeNs, "fp2").finally(() => fh.close());
  const asset = minted(await commit(c, projectId, tx("tx-1", 0, [{ ...addAsset(), fingerprint }])));
  // Another project that only names the fingerprint, at a file it does not have.
  const other = ok<{ projectId: string }>(await c.call("project.create", { dir: join(tmp, "q"), name: "Other", rate: "30" })).projectId;
  const forged = minted(await commit(c, other, tx("tx-2", 0, [{ ...addAsset(), fingerprint }])));
  // Nothing cached yet.
  const none = await c.call("analysis.get", { projectId, asset, kind: "transcript" });
  expect(!none.ok && none.error).toMatchObject({ code: "ARTIFACT_NOT_FOUND", details: { asset, kind: "transcript" } });
  await stop();

  const transcript = {
    language: "en",
    models: { asr: "parakeet", aligner: "wav2vec2", corrector: "boundary-start" },
    words: [
      { text: "Hello", startMs: 0, endMs: 400, conf: 0.9, timing: "aligned", filler: false },
      { text: "world", startMs: 500, endMs: 900, conf: 0.8, timing: "aligned", filler: false },
    ],
    segments: [{ startMs: 0, endMs: 900, words: [0, 2] }],
    silences: [{ startMs: 400, endMs: 500 }],
  };
  const recipe: Recipe = {
    spec: { analyzer: "transcribe", analyzerVersion: "1.0.0+seed", models: ["a".repeat(64)], params: { language: "en", n: 1 } },
    input: { fingerprint, stream: 0, feed: { recipe: "pcm16m", recipeVersion: 1, renderVersion: 1, audioVersion: 1, decoderClass: "ffmpeg-7" } },
    runtime: { ort: "1.22.0", provider: "cpu" },
  };
  const ref = analysisArtifactRef(recipe, "transcript");
  const hex = ref.slice("ar:transcript:".length);
  const dir = join(serverData, "cache", "analysis", "transcript");
  mkdirSync(dir, { recursive: true });
  const text = JSON.stringify(transcript);
  writeFileSync(join(dir, `${hex}.json`), text);
  const meta = { artifact: ref, recipe, bytes: Buffer.byteLength(text), contentBlake3: blake3Hex(Buffer.from(text)), durationMs: 600_000, createdAt: Date.now() };
  writeFileSync(join(dir, `${hex}.meta.json`), JSON.stringify(meta));

  c = await start();
  // The forged one is a miss, before and after the real one is served.
  const refused = await c.call("analysis.get", { projectId: other, asset: forged, kind: "transcript" });
  expect(!refused.ok && refused.error).toMatchObject({ code: "ARTIFACT_NOT_FOUND", details: { asset: forged, kind: "transcript" } });
  const page = ok<AnalysisPage>(await c.call("analysis.get", { projectId, asset, kind: "transcript" }));
  expect(page).toMatchObject({ artifact: ref, fingerprint, contentBlake3: meta.contentBlake3, wordCount: 2, nextCursor: null, analyzer: "transcribe" });
  expect(page.transcript).toEqual(transcript);
  // It now serves the project: by ref too, and the status lists it with its asset.
  expect(ok<AnalysisPage>(await c.call("analysis.get", { projectId, ref })).artifact).toBe(ref);
  const status = ok<{ ready: Array<{ artifact: string; assets: string[] }> }>(await c.call("analysis.status", { projectId }));
  expect(status.ready).toEqual([expect.objectContaining({ artifact: ref, assets: [asset] })]);
  const marks = ok<{ total: number }>(await c.call("analysis.marks", { projectId, ref, set: "words", fromMs: 0, toMs: 1000, maxMarks: 10 }));
  expect(marks.total).toBe(2);
  const still = await c.call("analysis.get", { projectId: other, asset: forged, kind: "transcript" });
  expect(!still.ok && still.error).toMatchObject({ code: "ARTIFACT_NOT_FOUND" });
  expect(ok<{ ready: unknown[] }>(await c.call("analysis.status", { projectId: other })).ready).toEqual([]);
});
