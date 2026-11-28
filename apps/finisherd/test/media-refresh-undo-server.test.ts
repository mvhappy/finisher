// A refresh revert's txId (`refresh-undo-<ulid>.<txId>`, 6E Task 29) through a whole server in
// this process: only the server writes one (`fin asset refresh --undo`), so the registry refuses
// it in every request a caller names a txId in, through the real handlers: a client's
// `tx.commit`, real or dry, an `asset.reprobe` and a history write. Each is `INVALID_OP {field:
// txId, reason: reserved}` and the project stays as it was; the request `refresh-undo.ts` mints
// (`serverRevert`) is the one the registry lets through.
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { SCHEMA_VERSION } from "@finisher/core-types";
import { probe, testHooks } from "@finisher/fin-node";
import { Effect, Exit as EffectExit, Scope } from "effect";
import { afterEach, beforeEach, expect, test } from "vitest";
import { reservedTxId, serverRevert } from "../src/media/refresh-after.ts";
import { makeProjectRegistry } from "../src/projects.ts";
import { AgentServer } from "./support/agent-server.ts";
import { commit, type Exit, generationOf, minted, ok, tx } from "./support/ndjson-client.ts";

let dir: string;
let server: AgentServer;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "refresh-undo-server-"));
  const serverData = join(dir, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  server = new AgentServer(serverData);
});

afterEach(async () => {
  await server.stop();
  rmSync(dir, { recursive: true, force: true });
});

const REVERT = "refresh-undo-01jf000000000000000000000z.01refresh";

function refused(exit: Exit): void {
  if (exit.ok) throw new Error(`not refused: ${JSON.stringify(exit)}`);
  expect([exit.error.code, exit.error.details], JSON.stringify(exit)).toEqual(["INVALID_OP", expect.objectContaining({ field: "txId", reason: "reserved", txId: REVERT })]);
}

test("a_revert_txid_from_a_caller_is_refused_by_every_write", async () => {
  await server.start();
  const local = await server.local();
  const projectDir = join(dir, "P");
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: projectDir, name: "P", rate: "25" })).projectId;
  // A portrait clip added the schema 4 way (no display geometry): a reprobe of it commits.
  testHooks!.writeFixture("mp4-r90", join(projectDir, "clip.mp4"));
  const p = JSON.parse(await probe(join(projectDir, "clip.mp4"))) as { fingerprint: string; duration: string; video: { width: number; height: number; rate: string }; audio: unknown };
  const { width, height, rate } = p.video;
  const add = { op: "asset.add", id: "$a", kind: "media", location: { root: { kind: "project" }, path: "clip.mp4" }, fingerprint: p.fingerprint, duration: p.duration, video: { width, height, rate }, audio: p.audio };
  const asset = minted(await commit(local, projectId, tx("01T00000000000000000000001", 0, [add])));
  const head = async () => ok<{ rev: number }>(await local.call("snapshot.get", { projectId, branch: "main" })).rev;
  const rev = await head();

  // A client's `tx.commit` under it, real and dry.
  const t = tx(REVERT, rev, [{ op: "asset.reprobe", asset, video: { width, height, rate } }]);
  refused(await commit(local, projectId, t));
  refused(await local.call("tx.commit", { projectId, tx: t, generation: await generationOf(local, projectId), dryRun: true }));
  // An `asset.reprobe` under it.
  const reprobe = { projectId, asset, branch: "main", author: "test" };
  refused(await local.call("asset.reprobe", { ...reprobe, txId: REVERT }));
  // A history write under it.
  refused(await local.call("history.undo", { projectId, branch: "main", txId: REVERT, author: "test" }));
  expect(await head()).toBe(rev);

  // The same reprobe under a txId of the caller's own commits.
  const done = ok<{ rev: number; txId: string }>(await local.call("asset.reprobe", { ...reprobe, txId: "01reprobe0000000000000001" }));
  expect(done).toMatchObject({ rev: rev + 1, txId: "01reprobe0000000000000001" });
}, 120_000);

test("the_registry_lets_through_only_the_revert_the_server_minted", async () => {
  const scope = await Effect.runPromise(Scope.make());
  try {
    const r = await Effect.runPromise(Scope.provide(scope)(makeProjectRegistry(join(dir, "server-data"), { reservedTxId })));
    const { projectId } = await Effect.runPromise(r.create(join(dir, "R"), "R", "25"));
    const snap = (await Effect.runPromise(r.snapshot(projectId, "main"))) as unknown as { rev: number; project: { timelines: Array<{ id: string }> } };
    const t = { txId: REVERT, author: "owner", branch: "main", baseRev: snap.rev, schemaVersion: SCHEMA_VERSION, ops: [{ op: "track.add", id: "$t", timeline: snap.project.timelines[0]!.id, kind: "video" }] };
    for (const dryRun of [false, true]) {
      const e = await Effect.runPromise(Effect.flip(r.commit(projectId, { ...t }, undefined, undefined, undefined, dryRun)));
      expect([e.code, e.details]).toEqual(["INVALID_OP", expect.objectContaining({ field: "txId", reason: "reserved" })]);
    }
    const e = await Effect.runPromise(Effect.flip(r.history(projectId, "undo", { branch: "main", txId: REVERT, author: "owner" } as never)));
    expect([e.code, e.details]).toEqual(["INVALID_OP", expect.objectContaining({ field: "txId", reason: "reserved" })]);
    expect((await Effect.runPromise(r.commit(projectId, serverRevert({ ...t })))).tx.txId).toBe(REVERT);
  } finally {
    await Effect.runPromise(Scope.close(scope, EffectExit.void));
  }
}, 60_000);
