// The run half wired into a real server (plan 8C Task 17-run): `analysis.run` and
// `analysis.runLibrary` are answered by the run handlers (not `SERVER_UNAVAILABLE`), choose among
// the server's enabled analyzers (none ships with an analyzer before Task 21, so the choice is
// `ANALYZER_NOT_FOUND`), and `analysis.status` lists nothing being made.
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { addAsset, commit, connectProved, minted, type NdjsonClient, ok, type RunningServer, startServer, tx } from "./support/ndjson-client.ts";

let tmp: string;
let server: RunningServer | undefined;
let client: NdjsonClient | undefined;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-analysis-run-"));
});

afterEach(async () => {
  await client?.close().catch(() => undefined);
  client = undefined;
  await server?.stop();
  server = undefined;
  rmSync(tmp, { recursive: true, force: true });
});

test("the run half answers through the server", { timeout: 120_000 }, async () => {
  server = await startServer(join(tmp, "sd"));
  client = await connectProved(server);
  const c = client;
  const { projectId } = ok<{ projectId: string }>(await c.call("project.create", { dir: join(tmp, "p"), name: "Demo", rate: "30" }));
  const asset = minted(await commit(c, projectId, tx("tx-1", 0, [addAsset()])));
  const run = await c.call("analysis.run", { projectId, asset, kind: "transcript" });
  expect(!run.ok && run.error).toMatchObject({ code: "ANALYZER_NOT_FOUND", details: { kind: "transcript" } });
  const named = await c.call("analysis.run", { projectId, asset, kind: "transcript", analyzer: "@acme/asr:transcribe", language: "DE" });
  expect(!named.ok && named.error).toMatchObject({ code: "ANALYZER_NOT_FOUND", details: { analyzer: "@acme/asr:transcribe" } });
  const badLanguage = await c.call("analysis.run", { projectId, asset, kind: "transcript", language: "de_DE" });
  expect(!badLanguage.ok && badLanguage.error).toMatchObject({ code: "INVALID_REQUEST", details: { field: "language" } });
  const library = await c.call("analysis.runLibrary", { library: "nope", fingerprint: `fp2:${"0".repeat(64)}`, kind: "transcript" });
  expect(!library.ok && library.error).toMatchObject({ code: "LIBRARY_NOT_FOUND" });
  expect(ok<{ making: unknown[] }>(await c.call("analysis.status", { projectId })).making).toEqual([]);
});
