import { Effect, Schema } from "effect";
import type { CommittedTx } from "@finisher/core-types";
import { RpcSchema } from "effect/rpc";
import { expect, test } from "vitest";
import { FinError, FinRpcs, MERGE_INCLUDE_MAX, PROTOCOL_VERSION, ruleOf, SEEN_IDS_MAX, SEEN_NOTICES_MAX, SERVER_FEATURES, STREAM_RPCS, TX_COMMIT_DEDUPED_CAPABILITY, TX_COMMIT_DRY_RUN_CAPABILITY, TX_SEEN_REV_CAPABILITY, TxCommitSuccess } from "./index.ts";

test("protocol version is 2 (5A: the handshake, tickets, asset.probe {projectId})", () => {
  expect(PROTOCOL_VERSION).toBe(2);
});

test("generation_is_required, probe_requires_project_id (protocol 2)", () => {
  const decode = (tag: string, payload: unknown) => Schema.decodeUnknownExit(FinRpcs.requests.get(tag)!.payloadSchema as Schema.Codec<unknown>)(payload)._tag;
  const generation = { incarnation: "i", n: 0 };
  expect(decode("tx.commit", { projectId: "p", tx: {} })).toBe("Failure");
  expect(decode("tx.commit", { projectId: "p", tx: {}, generation })).toBe("Success");
  // 7G Decision 6: `expectRev`, a revision number when given.
  expect(decode("tx.commit", { projectId: "p", tx: {}, generation, expectRev: 4 })).toBe("Success");
  for (const bad of [-1, 1.5, "4"]) expect(decode("tx.commit", { projectId: "p", tx: {}, generation, expectRev: bad })).toBe("Failure");
  expect(decode("tx.commit", { projectId: "p", tx: {}, generation, dryRun: true })).toBe("Success");
  expect(decode("tx.commit", { projectId: "p", tx: {}, generation, expectRev: 4, dryRun: true })).toBe("Success");
  expect(decode("tx.commit", { projectId: "p", tx: {}, generation, dryRun: "yes" })).toBe("Failure");
  expect(TX_COMMIT_DRY_RUN_CAPABILITY).toBe("tx.commit.dryRun");
  expect(SERVER_FEATURES).toContain(TX_COMMIT_DRY_RUN_CAPABILITY);
  // #617: a plan's answer is marked `deduped: true` when its txId already committed.
  expect(TX_COMMIT_DEDUPED_CAPABILITY).toBe("tx.commit.dryRun.deduped");
  expect(SERVER_FEATURES).toContain(TX_COMMIT_DEDUPED_CAPABILITY);
  // The answer's type is the generated `CommitAnswer` (`deduped` optional): passed through, as `CommittedTx` is.
  const marked: typeof TxCommitSuccess.Type = { ...({} as CommittedTx), deduped: true };
  expect(Schema.decodeUnknownExit(FinRpcs.requests.get("tx.commit")!.successSchema as Schema.Codec<unknown>)(marked)._tag).toBe("Success");
  expect(decode("ops.subscribe", { projectId: "p", branch: "main", fromRev: 0 })).toBe("Failure");
  expect(decode("ops.subscribe", { projectId: "p", branch: "main", fromRev: 0, generation })).toBe("Success");
  expect(decode("asset.probe", { path: "/m/a.mov" })).toBe("Failure");
  expect(decode("asset.probe", { projectId: "p", path: "/m/a.mov" })).toBe("Success");
});

test("branch_seen_payloads (arch D41, #303): a receipt, never a bare rev, moves a cursor", () => {
  const exit = (tag: string, side: "payloadSchema" | "successSchema", v: unknown) => Schema.decodeUnknownExit(FinRpcs.requests.get(tag)![side] as Schema.Codec<unknown>)(v)._tag;
  const generation = { incarnation: "i", n: 0 };
  expect(exit("branch.seen", "payloadSchema", { projectId: "p", branch: "main", upTo: 4 })).toBe("Success");
  expect(exit("branch.seen", "payloadSchema", { projectId: "p", branch: "main", upTo: 4, from: 2 })).toBe("Success");
  for (const bad of [-1, 1.5, "4"]) expect(exit("branch.seen", "payloadSchema", { projectId: "p", branch: "main", upTo: bad })).toBe("Failure");
  // mark_without_a_receipt_is_impossible: the ack takes only a receipt, no RPC takes a rev to keep.
  expect(exit("branch.seen.ack", "payloadSchema", { projectId: "p", branch: "main", receipt: "r" })).toBe("Success");
  expect(exit("branch.seen.ack", "payloadSchema", { projectId: "p", branch: "main", receipt: "" })).toBe("Failure");
  expect(Object.keys((FinRpcs.requests.get("branch.seen.ack")!.payloadSchema as unknown as { fields: object }).fields).sort()).toEqual(["branch", "projectId", "receipt"]);
  const notice = { rev: 3, author: "agent:editor:s1", txId: "t3", ids: Array.from({ length: SEEN_IDS_MAX }, (_, i) => `c${i}`), idsTotal: 40 };
  const answer = { kept: true, from: 2, through: 3, generation, others: [notice], more: 0, receipt: "r" };
  expect(exit("branch.seen", "successSchema", answer)).toBe("Success");
  expect(exit("branch.seen", "successSchema", { ...answer, others: [{ ...notice, ids: [...notice.ids, "x"] }] })).toBe("Failure");
  expect(exit("branch.seen", "successSchema", { ...answer, others: Array(SEEN_NOTICES_MAX + 1).fill(notice) })).toBe("Failure");
  expect(exit("branch.seen.ack", "successSchema", { moved: false })).toBe("Success");
  // Reads of a resolved branch, with the reader's `project.read`.
  for (const tag of ["branch.seen", "branch.seen.ack"] as const) expect(ruleOf(tag)).toMatchObject({ scopes: ["project.read"], resolve: ["project", "branch"] });
  // Announced once the store judges it (schema 9, plan Task 3), not before.
  expect(TX_SEEN_REV_CAPABILITY).toBe("tx.seenRev");
  expect(SERVER_FEATURES).not.toContain(TX_SEEN_REV_CAPABILITY);
});

test("snapshot_generation_is_required (NODE-8): protocol 2 commits and subscribes with it", () => {
  const decode = (payload: unknown) => Schema.decodeUnknownExit(FinRpcs.requests.get("snapshot.get")!.successSchema as Schema.Codec<unknown>)(payload)._tag;
  expect(decode({ rev: 3, project: {} })).toBe("Failure");
  expect(decode({ rev: 3, project: {}, generation: { incarnation: "i", n: 0 } })).toBe("Success");
});

test("the group exposes exactly the protocol 2 RPC tags", () => {
  expect([...FinRpcs.requests.keys()].sort()).toEqual(
    [
      "agent.account.confirm",
      "agent.approval.answer",
      "agent.approval.list",
      "agent.approval.wait",
      "agent.context",
      "agent.guide",
      "agent.hooks.list",
      "agent.key.list",
      "agent.key.remove",
      "agent.key.set",
      "agent.local.remove",
      "agent.local.set",
      "agent.local.show",
      "agent.local.test",
      "agent.note",
      "agent.project.trust",
      "agent.providers",
      "agent.rules.add",
      "agent.rules.list",
      "agent.rules.remove",
      "agent.savedPrompt.list",
      "agent.savedPrompt.run",
      "agent.self",
      "agent.self.try",
      "agent.session.delete",
      "agent.session.end",
      "agent.session.get",
      "agent.session.interrupt",
      "agent.session.list",
      "agent.session.prompt",
      "agent.session.resume",
      "agent.session.rollback",
      "agent.session.start",
      "agent.session.steer",
      "agent.session.wait",
      "agent.watch",
      "asset.hash",
      "asset.probe",
      "asset.relink",
      "asset.reprobe",
      "auth.audit.list",
      "auth.audit.purge",
      "auth.credential.list",
      "auth.credential.mint",
      "auth.credential.revoke",
      "auth.credential.rotateMaster",
      "auth.device.list",
      "auth.device.rename",
      "auth.device.revoke",
      "auth.devices.watch",
      "auth.pair.approve",
      "auth.pair.offer",
      "auth.pair.pending",
      "auth.pair.reject",
      "auth.prove",
      "auth.revokeSelf",
      "auth.ticket",
      "auth.whoami",
      "branch.create",
      "branch.list",
      "branch.seen",
      "branch.seen.ack",
      "branch.set",
      "console.challenge",
      "diagnostics.consent",
      "diagnostics.export",
      "diagnostics.project",
      "diagnostics.purge",
      "diagnostics.record",
      "diagnostics.status",
      "env.adopt",
      "env.describe",
      "env.name",
      "env.reset",
      "env.rotateIdentity",
      "eval.audio",
      "eval.frame",
      "fonts.catalog",
      "fonts.fetch",
      "fonts.plan",
      "fonts.status",
      "fonts.url",
      "history.cherryPick",
      "history.drop",
      "history.checkpoint",
      "history.merge",
      "history.redo",
      "history.revert",
      "history.undo",
      "jobs.cancel",
      "jobs.get",
      "jobs.list",
      "jobs.pause",
      "jobs.resume",
      "jobs.submit",
      "jobs.wait",
      "jobs.watch",
      "jobs.workers",
      "library.add",
      "library.file",
      "library.files",
      "library.list",
      "library.lookup",
      "library.remove",
      "library.scan",
      "library.search",
      "library.set",
      "library.status",
      "library.watch",
      "media.cache.gc",
      "media.cache.status",
      "media.capabilities",
      "media.folder.map",
      "media.listen",
      "media.frames",
      "media.look",
      "media.matte.encode",
      "media.pcm",
      "media.previewFrames",
      "media.probeDeep",
      "media.proxy",
      "media.proxy.status",
      "media.render",
      "media.svgVerdict",
      "media.templates",
      "media.thumbs",
      "media.url",
      "media.waveform",
      "models.fetch",
      "models.list",
      "models.rm",
      "models.watch",
      "ops.subscribe",
      "patches.subscribe",
      "plugin.command.run",
      "plugin.commands",
      "plugin.content.get",
      "plugin.disable",
      "plugin.discard",
      "plugin.enable",
      "plugin.info",
      "plugin.install",
      "plugin.list",
      "plugin.plan",
      "plugin.remove",
      "plugin.search",
      "plugin.suggest",
      "project.acknowledgeRewind",
      "project.acknowledgeSalvage",
      "project.close",
      "project.compact",
      "project.create",
      "project.events",
      "project.list",
      "project.open",
      "project.rebuild",
      "project.recover",
      "project.status",
      "project.takeover",
      "project.verify",
      "registry.add",
      "registry.forget",
      "registry.list",
      "registry.refresh",
      "registry.remove",
      "registry.status",
      "review.close",
      "review.comment",
      "review.decide",
      "review.get",
      "review.list",
      "review.merge",
      "review.policy",
      "review.policy.get",
      "review.refresh",
      "review.request",
      "review.watch",
      "server.hello",
      "server.status",
      "server.stop",
      "settings.write",
      "snapshot.get",
      "training.closedTargets.get",
      "training.closedTargets.set",
      "tx.commit",
      "tx.get",
      "workspace.gc",
      "workspace.list",
      "history.log",
    ].sort(),
  );
});

test("ops.subscribe, project.events, the watches and auth.pair.pending are streaming rpcs and the others are not", () => {
  const streams = new Set(["ops.subscribe", "patches.subscribe", "project.events", "jobs.watch", "library.watch", "agent.watch", "auth.pair.pending", "auth.devices.watch", "review.watch", "models.watch"]);
  for (const [tag, rpc] of FinRpcs.requests) {
    expect(RpcSchema.isStreamSchema(rpc.successSchema), tag).toBe(streams.has(tag));
  }
});

test("rpc_stats_excludes_streams: STREAM_RPCS is exactly the streaming rpcs", () => {
  const streams = [...FinRpcs.requests].filter(([, rpc]) => RpcSchema.isStreamSchema(rpc.successSchema)).map(([tag]) => tag);
  expect([...STREAM_RPCS].sort()).toEqual(streams.sort());
});

/** The RPC schemas here use no services; `Schema.Top` leaves the requirements open. */
type PlainSchema = Schema.Codec<unknown, unknown, never, never>;

test("tx.get encodes a committed tx, a set-aside record and null", async () => {
  const success = FinRpcs.requests.get("tx.get")!.successSchema;
  const encode = (v: unknown) => Effect.runPromise(Schema.encodeUnknownEffect(success as PlainSchema)(v));
  const setAside = { setAside: { txId: "t", branch: "main", reason: "SUPERSEDED", origin: "local" } };
  expect(await encode(setAside)).toEqual(setAside);
  const committed = { rev: 1, tx: { txId: "t" }, bindings: {}, diff: {} };
  expect(await encode(committed)).toEqual(committed);
  expect(await encode(null)).toBeNull();
});

test("project.events items keep every field of each event kind", async () => {
  const success = FinRpcs.requests.get("project.events")!.successSchema;
  const item = RpcSchema.isStreamSchema(success) ? success.success : success;
  const encode = (v: unknown) => Effect.runPromise(Schema.encodeUnknownEffect(item as PlainSchema)(v));
  const rewound = { type: "rewound", branch: "main", fromRev: 3, quarantined: 2, own: false, generation: 1, incarnation: "i" };
  expect(await encode(rewound)).toEqual(rewound);
  const status = {
    projectId: "p",
    storage: "sync:dropbox",
    storageWarning: null,
    lease: { state: "heldElsewhere", holder: "h", epoch: 2, ageServerMs: null },
    leaseCheck: null,
    readOnly: { reason: "LEASE_HELD", fix: "wait" },
    branches: [{ branch: "main", name: "main", parent: null, forkSeq: 0, state: "active", head: 3, exportedThrough: 3, generation: 0 }],
    lastExportMs: null,
    exportError: null,
    importError: { code: "IO_ERROR", message: "m", details: { path: "x" } },
    quarantine: { count: 1, origins: ["folder"], reasons: { STALE_EPOCH: 1 } },
    foreign: [],
    waiting: [],
    pending: [],
    unknownBranches: [],
    warnings: [{ code: "QUARANTINE", message: "m" }, { code: "FONT_MISSING", message: "m", details: { key: "k" }, fix: "f" }],
    incarnation: "i",
    compaction: { pending: [], lastRunMs: null, lastError: null },
    fonts: { missing: [{ key: "k", sha256: "s", reason: "offline" }], fetching: [], failed: [] },
  };
  expect(await encode({ type: "status", status })).toEqual({ type: "status", status });
  // A status that is not one is refused, not passed on.
  await expect(encode({ type: "status", status: { lease: { state: "held" } } })).rejects.toThrow();
  expect(await encode({ type: "rebuilt", incarnation: "i2" })).toEqual({ type: "rebuilt", incarnation: "i2" });
});

test("history payloads decode what finisherd needs and the results are not streams", async () => {
  const decode = (tag: string, v: unknown) =>
    Effect.runPromise(Schema.decodeUnknownEffect(FinRpcs.requests.get(tag)!.payloadSchema as PlainSchema)(v));
  expect(await decode("branch.create", { projectId: "p", txId: "t", author: "a", from: "main", at: { checkpoint: "v1" } })).toEqual({
    projectId: "p",
    txId: "t",
    author: "a",
    from: "main",
    at: { checkpoint: "v1" },
  });
  expect(await decode("history.undo", { projectId: "p", txId: "t", author: "a", branch: "main", to: "v1", dryRun: true })).toMatchObject({
    to: "v1",
    dryRun: true,
  });
  await expect(decode("history.merge", { projectId: "p", txId: "t", author: "a", from: "x" })).rejects.toThrow();
  // A limited merge (plan 5E Decision 6): `include` bounded, `sourceUpTo` a seq.
  const merge = { projectId: "p", txId: "t", author: "a", from: "x", into: "main" };
  expect(await decode("history.merge", { ...merge, include: [], sourceUpTo: 7 })).toMatchObject({ include: [], sourceUpTo: 7 });
  const many = Array.from({ length: MERGE_INCLUDE_MAX + 1 }, (_, n) => `t${n}`);
  await expect(decode("history.merge", { ...merge, include: many })).rejects.toThrow();
  await expect(decode("history.merge", { ...merge, sourceUpTo: -1 })).rejects.toThrow();
  await expect(decode("history.merge", { ...merge, sourceUpTo: 1.5 })).rejects.toThrow();
  await expect(decode("history.merge", { ...merge, sourceUpTo: 2 ** 53 })).rejects.toThrow();
  await expect(decode("history.merge", { ...merge, include: ["x".repeat(257)] })).rejects.toThrow();
  expect(await decode("history.merge", { ...merge, include: ["x".repeat(256)], sourceUpTo: Number.MAX_SAFE_INTEGER })).toBeTruthy();
  // `project.recover` lists with just the project.
  expect(await decode("project.recover", { projectId: "p" })).toEqual({ projectId: "p" });
});

test("FinError round-trips through encode/decode", async () => {
  const err = new FinError({
    code: "ASSET_NOT_FOUND",
    message: "no such file",
    details: { path: "/tmp/x" },
    fix: "check the path",
  });
  const encoded = await Effect.runPromise(Schema.encodeEffect(FinError)(err));
  expect(encoded).toEqual({
    _tag: "FinError",
    code: "ASSET_NOT_FOUND",
    message: "no such file",
    details: { path: "/tmp/x" },
    fix: "check the path",
  });
  const decoded = await Effect.runPromise(Schema.decodeUnknownEffect(FinError)(encoded));
  expect(decoded).toBeInstanceOf(FinError);
  expect(decoded.code).toBe("ASSET_NOT_FOUND");
  expect(decoded.fix).toBe("check the path");
});
