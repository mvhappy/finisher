import { readFileSync } from "node:fs";
import { Effect, Schema } from "effect";
import type { CommittedTx } from "@finisher/core-types";
import { RpcSchema } from "effect/rpc";
import { expect, test } from "vitest";
import { ERROR_CLASS, ERROR_DETAILS_SCHEMA } from "./generated/errors.ts";
import { FEATURE_RPCS } from "./generated/rpc-index.ts";
import { checkDetails, type DetailsArgs, detailsOf, type ErrorCode, type ErrorDetails, FinError, FinRpcs, MERGE_INCLUDE_MAX, PLUGIN_COMMAND_SEEN_GENERATION_CAPABILITY, PluginCommandRunPayload, PluginCommandRunSuccess, PROTOCOL_VERSION, ruleOf, SEEN_IDS_MAX, SEEN_NOTICES_MAX, SERVER_FEATURES, STREAM_RPCS, TX_COMMIT_DEDUPED_CAPABILITY, TX_COMMIT_DRY_RUN_CAPABILITY, TX_SEEN_REV_CAPABILITY, TxCommitSuccess } from "./index.ts";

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
  // On the wire `from` is `fromRev` and `more` `moreTotal` (#571).
  const answer = { kept: true, fromRev: 2, through: 3, generation, others: [notice], moreTotal: 0, receipt: "r" };
  expect(exit("branch.seen", "successSchema", answer)).toBe("Success");
  expect(exit("branch.seen", "successSchema", { ...answer, others: [{ ...notice, ids: [...notice.ids, "x"] }] })).toBe("Failure");
  expect(exit("branch.seen", "successSchema", { ...answer, others: Array(SEEN_NOTICES_MAX + 1).fill(notice) })).toBe("Failure");
  expect(exit("branch.seen.ack", "successSchema", { moved: false })).toBe("Success");
  // Reads of a resolved branch, with the reader's `project.read`.
  for (const tag of ["branch.seen", "branch.seen.ack"] as const) expect(ruleOf(tag)).toMatchObject({ scopes: ["project.read"], resolve: ["project", "branch"] });
  // Announced once the store judges it (schema 9, plan Task 3), not before.
  expect(TX_SEEN_REV_CAPABILITY).toBe("tx.seenRev");
  expect(SERVER_FEATURES).toContain(TX_SEEN_REV_CAPABILITY);
  // #690: `plugin.command.run` takes the generation a person's `seenRev` was read at.
  expect(PLUGIN_COMMAND_SEEN_GENERATION_CAPABILITY).toBe("plugin.command.seenGeneration");
  expect(SERVER_FEATURES).toContain(PLUGIN_COMMAND_SEEN_GENERATION_CAPABILITY);
  const run = { projectId: "p", name: "plugin:@a/b/c", seenRev: 3, seenGeneration: { incarnation: "i", n: 1 } };
  expect(Schema.decodeUnknownSync(PluginCommandRunPayload)(run)).toEqual(run);
  expect(() => Schema.decodeUnknownSync(PluginCommandRunPayload)({ ...run, seenGeneration: { n: 1 } })).toThrow();
});

test("snapshot_generation_is_required (NODE-8): protocol 2 commits and subscribes with it", () => {
  const decode = (payload: unknown) => Schema.decodeUnknownExit(FinRpcs.requests.get("snapshot.get")!.successSchema as Schema.Codec<unknown>)(payload)._tag;
  expect(decode({ rev: 3, project: {} })).toBe("Failure");
  expect(decode({ rev: 3, project: {}, generation: { incarnation: "i", n: 0 } })).toBe("Success");
});

// Every RPC is in a feature module (#230, #677): a tag defined in two modules would silently
// replace the first in `FinRpcs.requests` and in the spread rules.
test("every RPC tag is defined once", () => {
  const tags = FEATURE_RPCS.map((r) => r._tag);
  expect(tags.filter((t, i) => tags.indexOf(t) !== i)).toEqual([]);
  expect(FinRpcs.requests.size).toBe(tags.length);
});

// The reviewable tag list is fin-core's generated mirror (#230): a new RPC edits no test here, and a
// removed one still shows as a deleted line of `names_rpc_gen.rs` in review.
test("the group exposes exactly the tags of fin-core's generated RPC_METHODS mirror", () => {
  const mirror = readFileSync(new URL("../../../crates/fin-core/src/events/names_rpc_gen.rs", import.meta.url), "utf8");
  const tags = [...mirror.matchAll(/^ {4}"([^"]+)",$/gm)].map((m) => m[1]);
  expect(tags.length).toBeGreaterThan(100);
  expect([...FinRpcs.requests.keys()].sort()).toEqual(tags);
});

test("ops.subscribe, project.events, the watches and auth.pair.pending are streaming rpcs and the others are not", () => {
  const streams = new Set(["ops.subscribe", "patches.subscribe", "project.events", "jobs.watch", "library.watch", "agent.watch", "auth.pair.pending", "auth.devices.watch", "review.watch", "models.watch", "workspace.watch", "presence.subscribe", "plugin.ui.subscribe"]);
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
  // Tagged on the wire (#571): `committed`, `setAside` or `unseen`.
  const setAside = { setAside: { txId: "t", branch: "main", reason: "SUPERSEDED", origin: "local" } };
  expect(await encode(setAside)).toEqual({ kind: "setAside", ...setAside });
  const committed = { rev: 1, tx: { txId: "t" }, bindings: {}, diff: {} };
  expect(await encode(committed)).toEqual({ kind: "committed", record: committed });
  expect(await encode(null)).toEqual({ kind: "unseen" });
});

test("project.events items keep every field of each event kind", async () => {
  const success = FinRpcs.requests.get("project.events")!.successSchema;
  const item = RpcSchema.isStreamSchema(success) ? success.success : success;
  const encode = (v: unknown) => Effect.runPromise(Schema.encodeUnknownEffect(item as PlainSchema)(v));
  const rewound = { type: "rewound", branch: "main", fromRev: 3, quarantined: 2, own: false, generation: 1, incarnation: "i" };
  // A rewind's count is `rewinds` on the wire (#571).
  const { generation: rewinds, ...rest } = rewound;
  expect(await encode(rewound)).toEqual({ ...rest, rewinds });
  const status = {
    projectId: "p",
    storage: "sync:dropbox",
    storageWarning: null,
    // Per branch (U2 stage 3 Task 12): `leases` by branch id and this server's `beat`.
    leases: { main: { state: "heldElsewhere", holder: "h", epoch: 2, ageServerMs: null }, br1: { state: "held", epoch: 3 } },
    relays: { br1: "d" },
    beat: { ageServerMs: 1200, check: null },
    readOnly: null,
    branches: [
      { branch: "main", name: "main", parent: null, forkSeq: 0, state: "active", head: 3, exportedThrough: 3, rewinds: 0, readOnly: { reason: "LEASE_HELD", scope: "main" } },
      { branch: "br1", name: "b", parent: "main", forkSeq: 3, state: "active", head: 1, exportedThrough: 1, rewinds: 0 },
    ],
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
  // `projectStatus` on the wire (#571).
  expect(await encode({ type: "status", status })).toEqual({ type: "status", projectStatus: status });
  // A status that is not one is refused, not passed on: the old `lease` alone is not one.
  await expect(encode({ type: "status", status: { lease: { state: "held" } } })).rejects.toThrow();
  const { leases: _leases, ...noLeases } = status;
  await expect(encode({ type: "status", status: { ...noLeases, lease: { state: "held", epoch: 1 }, leaseCheck: null } })).rejects.toThrow();
  expect(await encode({ type: "rebuilt", incarnation: "i2" })).toEqual({ type: "rebuilt", incarnation: "i2" });
});

test("project.takeover names its branch, optional (finisherd takes main without one)", async () => {
  const decode = (v: unknown) => Effect.runPromise(Schema.decodeUnknownEffect(FinRpcs.requests.get("project.takeover")!.payloadSchema as PlainSchema)(v));
  expect(await decode({ projectId: "p", confirm: false, branch: "br1" })).toEqual({ projectId: "p", confirm: false, branch: "br1" });
  expect(await decode({ projectId: "p", confirm: true })).toEqual({ projectId: "p", confirm: true });
  await expect(decode({ projectId: "p", confirm: false, branch: 3 })).rejects.toThrow();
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

// Typed details by code (arch D51, #323 Task 3): `code` stays an open string (an older reader
// takes a newer server's code, D39), `details` stays unknown on the wire, typed access narrows.
const typed = <C extends ErrorCode>(code: C, message: string, ...rest: DetailsArgs<C>) => new FinError({ code, message, details: rest[0] ?? {} });

test("an unknown code decodes: the code is an open string", () => {
  const decode = Schema.decodeUnknownExit(FinError);
  const newer = decode({ _tag: "FinError", code: "A_CODE_FROM_A_NEWER_SERVER", message: "m", details: { any: 1 } });
  expect(newer._tag).toBe("Success");
  const e = new FinError({ code: "A_CODE_FROM_A_NEWER_SERVER", message: "m", details: {} });
  expect(detailsOf(e, "LIBRARY_ID_TAKEN")).toBeUndefined();
});

/** A code still untyped (no details schema): D51 types codes one group at a time (#323), so a
 * fixed name goes stale; once none is left, the untyped-code assertions below go too. */
const OPEN_CODE = Object.keys(ERROR_CLASS).find((c) => !Object.hasOwn(ERROR_DETAILS_SCHEMA, c)) as ErrorCode;
test("an untyped code is left for the untyped-code assertions", () => {
  expect(OPEN_CODE, "every code is typed: drop the untyped-code assertions").toBeDefined();
});

test("detailsOf: typed details for a known code, undefined for another code or a mismatch", () => {
  const taken = typed("LIBRARY_ID_TAKEN", "taken", { id: "lib-1" });
  const d: ErrorDetails["LIBRARY_ID_TAKEN"] | undefined = detailsOf(taken, "LIBRARY_ID_TAKEN");
  expect(d).toEqual({ id: "lib-1" });
  // Readers are tolerant: a field they do not know is ignored, not refused.
  expect(detailsOf(new FinError({ code: "LIBRARY_ID_TAKEN", message: "m", details: { id: "x", later: true } }), "LIBRARY_ID_TAKEN")).toEqual({ id: "x" });
  expect(detailsOf(taken, "REV_GAP")).toBeUndefined();
  expect(detailsOf(new FinError({ code: "LIBRARY_ID_TAKEN", message: "m", details: { id: 4 } }), "LIBRARY_ID_TAKEN")).toBeUndefined();
  expect(detailsOf(new FinError({ code: "LIBRARY_ID_TAKEN", message: "m", details: null }), "LIBRARY_ID_TAKEN")).toBeUndefined();
  // An untyped (`Open`) code's details are any object.
  expect(detailsOf(new FinError({ code: OPEN_CODE, message: "m", details: { reason: "x" } }), OPEN_CODE)).toEqual({ reason: "x" });
  expect(detailsOf(new FinError({ code: OPEN_CODE, message: "m", details: [1] }), OPEN_CODE)).toBeUndefined();
  expect(detailsOf({ code: "REV_GAP", details: { have: 3, got: 5 } }, "REV_GAP")).toEqual({ have: 3, got: 5 });
});

test("checkDetails: writers are strict (an undeclared field is refused), unknown codes unchecked", () => {
  expect(checkDetails("LIBRARY_ID_TAKEN", { id: "x" })).toBeUndefined();
  expect(checkDetails("LIBRARY_ID_TAKEN", { id: "x", extra: 1 })).toMatch(/extra/);
  expect(checkDetails("LIBRARY_ID_TAKEN", {})).toMatch(/id/);
  expect(checkDetails("REV_GAP", { have: 1.5, got: 2 })).toBeDefined();
  expect(checkDetails(OPEN_CODE, { anything: [1] })).toBeUndefined();
  expect(checkDetails(OPEN_CODE, null)).toMatch(/object/);
  expect(checkDetails(OPEN_CODE, [1])).toMatch(/object/);
  expect(checkDetails("A_CODE_FROM_A_NEWER_SERVER", { any: 1 })).toBeUndefined();
});

test("finError's details are optional only where the code's schema admits {} (a type test)", () => {
  expect(typed("NOT_FOUND", "gone").details).toEqual({});
  expect(typed("NOT_FOUND", "gone", { path: "x" }).details).toEqual({ path: "x" });
  expect(typed("LIBRARY_ID_TAKEN", "taken", { id: "x" }).code).toBe("LIBRARY_ID_TAKEN");
  // @ts-expect-error LIBRARY_ID_TAKEN's details have a required field.
  typed("LIBRARY_ID_TAKEN", "taken");
  // @ts-expect-error a writer may not send a field the code does not declare.
  typed("LIBRARY_ID_TAKEN", "taken", { id: "x", extra: 1 });
  // @ts-expect-error a code the catalogue does not list goes through `finErrorRaw`.
  typed("NO_SUCH_CODE_EVER", "m");
  const code: FinError["code"] = "ANY_STRING_STILL_FITS";
  expect(code).toBe("ANY_STRING_STILL_FITS");
});

test("a surface write answers plugin.command.run's very result: one schema for the three, no copy (ruling 2026-12-05, #919)", () => {
  const run = FinRpcs.requests.get("plugin.command.run")!.successSchema;
  expect(run).toBe(PluginCommandRunSuccess);
  for (const tag of ["plugin.ui.act", "plugin.ui.confirm"]) expect(FinRpcs.requests.get(tag)!.successSchema).toBe(run);
});
