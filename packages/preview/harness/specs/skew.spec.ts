// The skew rows (#317, arch D49, D39): a client and a server one model step apart, or a client
// outside the server's protocol range. An older client is never told its history is damaged:
// it keeps working through an additive step (read-only once it skipped something), and reads
// "update needed" once, final, through a breaking one; the server is unharmed either way.
//
// | Row | Client | Server |
// | S1 | the pinned previous client's production modules (`n-1/`), on this page | this tree |
// | S2 | this tree | one synthetic step ahead, additive (`skew-next`) |
// | S3 | this tree | one synthetic step ahead, breaking |
// | S4 | this tree, offering only `finisher.v<max + 1>` | this tree |
// | S5 | one synthetic step ahead, additive (`n+1/`, #720) | this tree |
// | S6 | one synthetic step ahead, breaking (`n+1/`, #720) | this tree |
//
// S1 asserts codes and behaviour only, never wording or details newer than the pin (a frozen
// client); S2 and S3 assert the details too. S2's drawn half (#317): through the partial record the
// client's compositor still draws the clip's frames.
// S1's expectation follows the pin: one from before the tolerant client read (the schema-9 pin)
// is told "update needed" through any step; one with it keeps working through an additive step.
// The strict expectation through an additive step is a one-time exception for 9 → 10 (owner,
// 2026-11-25, #317): no schema-9 build has the tolerant read. From 10 → 11 on S1 must prove it.
// An older client's tx is committed at the server's version, floor unchanged (S2).
// A client ahead (S5, S6) reads and follows the older server's records (upcast, as storage reads
// them). Its writes (#720, owner ruling option 1): through an additive step it sends at its own
// version with its floor; the server meets the floor, reads each edit strictly and stores one that
// uses nothing new at its own version, and refuses one that does (`skew.probe`) as EDIT_TOO_NEW,
// for that edit only: the client stays writable. Through a breaking step it is read-only before
// sending, one final SERVER_TOO_OLD. The server is unharmed.
// Builds: `skew.ts` names the command of any that is missing.
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { SCHEMA_VERSION } from "@finisher/core-types";
import type { Page } from "@playwright/test";
import { CLIENT_PROTOCOL } from "../../src/rpc/wire.ts";
import type { CommitReport, ProbeReport } from "../client-path.ts";
import { CANVAS_LONG, frameIdOf, lookLib, type Picture, pictureOf, uniform } from "../drawn.ts";
import type {} from "../harness.ts";
import { expect, openHarness, type Shell, type Started, test } from "../fixtures.ts";
import { CLIP, makeProxies, seedProject } from "../project.ts";
import { AHEAD, edits, lastStepClass, PREVIOUS, previousClientDist, readPin, readsNewerModels, startSkew, type StepClass } from "../skew.ts";
import { openWriter, type Writer } from "../skew-writer.ts";
import { TOLERANT_READ_SCHEMA } from "../../../../scripts/check-skew-pin.mjs";

const NEXT = SCHEMA_VERSION + 1;
/** Long enough for a re-snapshot loop to show (the session's first back-off is 250 ms). */
const SETTLE_MS = 3_000;
/** Codes that would tell a client its history is damaged. */
const DAMAGE = ["REPLAY_FAILED", "INVALID_FORMAT", "REV_GAP"];

interface Row {
  readonly server: Started;
  readonly page: Page;
  readonly writer: Writer;
  readonly projectId: string;
  readonly timeline: string;
  /** The project's folder, in the server's project root. */
  readonly dir: string;
}

/** Starts the row's server, opens the page on it, connects and makes a project. */
async function withRow(shell: Shell, o: { cls?: StepClass; previous?: string; ahead?: StepClass }, body: (row: Row) => Promise<void>): Promise<void> {
  const server = await startSkew(o);
  try {
    const { opened, close } = await openHarness(shell, server.origin);
    const writer = openWriter(server);
    try {
      const page = opened.page;
      await page.exposeFunction("__finTicket", () => server.ticket());
      await page.evaluate((url) => window.__harness.clientPath.connect(url), wsUrl(server));
      const { created, listed } = await page.evaluate(() => window.__harness.clientPath.open("Skew"));
      const head = await writer.head(created.projectId);
      const timeline = (head.project.timelines as Array<{ id: string }>)[0]!.id;
      if (listed?.dir === undefined) throw new Error("project.list names no folder for the row's project");
      await body({ server, page, writer, projectId: created.projectId, timeline, dir: listed.dir });
    } finally {
      writer.close();
      await close();
    }
  } finally {
    await server.stop();
  }
}

const wsUrl = (s: Started): string => `${s.origin.replace(/^http/, "ws")}/rpc`;
const probe = (page: Page): Promise<ProbeReport> => page.evaluate(() => window.__harness.clientPath.probe());
const settle = (): Promise<void> => new Promise((r) => setTimeout(r, SETTLE_MS));

/** The page's subscribe: the error text it was refused with, or `"subscribed"`. */
const subscribe = (page: Page, projectId: string, modules?: string): Promise<string> =>
  page.evaluate(([id, m]) => window.__harness.clientPath.subscribe(id!, m === undefined ? {} : { modules: m }).then(() => "subscribed", (e: unknown) => String(e)), [projectId, modules] as const);

const guarded = (page: Page, ops: unknown[], version = SCHEMA_VERSION): Promise<CommitReport> => page.evaluate(([o, v]) => window.__harness.clientPath.commitGuarded(o, v), [ops, version] as const);

/** `guarded`'s refusal as text, or `"sent"`. */
const refusedGuard = (page: Page, ops: unknown[], version: number): Promise<string> =>
  guarded(page, ops, version).then(
    () => "sent",
    (e: unknown) => String(e),
  );

interface JournalEvent {
  readonly kind: string;
  readonly payload?: { readonly state?: string; readonly outcome?: string };
}

/** The server's journal, flushed first (`diagnostics.status`). */
async function journal(server: Started): Promise<JournalEvent[]> {
  await server.call("diagnostics.status", {});
  const dir = join(server.serverData, "events");
  return existsSync(dir)
    ? readdirSync(dir)
        .filter((n) => n.startsWith("j-") && n.endsWith(".jsonl"))
        .flatMap((n) => readFileSync(join(dir, n), "utf8").split("\n").filter((l) => l.length > 0).map((l) => JSON.parse(l) as JournalEvent))
    : [];
}

/** How many `log.commit` entries of the journal say `accepted` (the journal keys txIds, so an edit is matched by outcome). */
const acceptedCommits = (all: readonly JournalEvent[]): number => all.filter((e) => e.kind === "log.commit" && e.payload?.outcome === "accepted").length;

/**
 * The server met no damage: its journal holds no kind that says it failed (`error.internal`,
 * `error.panic`) and no project made read-only. The same read must hold the row's own edit: the
 * accepted `log.commit` count is exactly one above `acceptedBefore`, read just before that edit,
 * so an empty journal (DO_NOT_TRACK, diagnostics off) or another edit's entry cannot pass for it.
 */
async function assertNoDamageEvents(server: Started, acceptedBefore: number): Promise<void> {
  const all = await journal(server);
  expect(acceptedCommits(all), `the journal logged the row's accepted edit, once (read: ${all.map((e) => e.kind).join(", ")})`).toBe(acceptedBefore + 1);
  const damage = all.filter((e) => e.kind === "error.internal" || e.kind === "error.panic" || (e.kind === "storage.state" && e.payload?.state === "readOnly"));
  expect(damage).toEqual([]);
}

/** The server is unharmed: its head is `rev`, verify passes, and status names no damage. */
async function assertUnharmed(server: Started, projectId: string, rev: number): Promise<void> {
  const head = await server.call<{ rev: number }>("snapshot.get", { projectId, branch: "main" });
  expect(head.rev, "the head did not move").toBe(rev);
  const verify = await server.call<{ ok: boolean; checks: unknown[] }>("project.verify", { projectId });
  expect(verify.ok, JSON.stringify(verify.checks)).toBe(true);
  const status = await server.call<Record<string, unknown>>("project.status", { projectId });
  for (const k of ["readOnly", "importError", "exportError"]) expect(status[k] ?? null, `project.status ${k}`).toBeNull();
  // `main`'s own reason (its lease held elsewhere or lost: U2 stage 3 Task 12) is `branches[].readOnly`.
  expect((status.branches as Array<{ branch: string; readOnly?: unknown }>).find((b) => b.branch === "main")?.readOnly ?? null, "project.status main readOnly").toBeNull();
}

/**
 * The drawn half's set-up: a generated clip, added and placed at 0 by this client (at its own
 * version, which the server accepts), its proxy made, and the player mounted on the row's session
 * (the compositor only, `client-frame.ts`) with a first frame drawn at 0.
 */
async function clipOnPlayer(row: Row): Promise<void> {
  const { server, page, projectId, dir } = row;
  const seeded = await seedProject(server, { projectId, dir });
  // Sent at this client's own version (`guarded`), not the snapshot's: the row's older-client
  // write path, which a commit at the server's version would bypass.
  const sentBefore = (await probe(page)).txCommitSchemas.length;
  const added = await guarded(page, [{ ...seeded.assetAdd, id: "$a" }]);
  const asset = added.bindings["$a"]!;
  expect(asset, "asset.add bound the asset").toBeDefined();
  await guarded(page, [{ op: "item.insert", id: "$c", track: seeded.track, at: "0", duration: CLIP.duration, mode: "overwrite", kind: "clip", asset, sourceIn: "0" }]);
  expect((await probe(page)).txCommitSchemas.slice(sentBefore), "the set-up's edits, at the client's own version").toEqual([SCHEMA_VERSION, SCHEMA_VERSION]);
  makeProxies(server, dir, asset);
  const timelines = (await row.writer.head(projectId)).project.timelines as Array<{ id: string; resolution: { width: number; height: number } }>;
  const { resolution } = timelines.find((t) => t.id === row.timeline)!;
  const k = CANVAS_LONG / Math.max(resolution.width, resolution.height);
  const mounted = await page.evaluate((size) => window.__harness.clientPath.mountPlayer(size), { width: Math.round(resolution.width * k), height: Math.round(resolution.height * k) });
  expect(mounted.mode).toBe("engine");
  // Not 0: frame id 0 is all-dark sample blocks, which a wrong dark picture reads as too.
  await assertDrawn(row, "1/30", 1, pictureOf(mounted.clear));
}

/**
 * The compositor drew a new frame at `t`, the clip's source frame `id` (the clip starts at 0, its
 * source at 0), and not `clear` (the canvas before the first draw) when given.
 */
async function assertDrawn(row: Row, t: string, id: number, clear?: Picture): Promise<void> {
  const d = await row.page.evaluate((at) => window.__harness.clientPath.drawAt(at), t);
  expect([d.mode, d.provider], `the provider that drew ${t}`).toEqual(["engine", "compositor"]);
  expect(d.drawnAfter, `the presented-frame counter at ${t}`).toBeGreaterThan(d.drawnBefore);
  expect(d.shown, `the frame shown at ${t}`).toMatchObject({ time: t });
  expect(d.shown?.stale ?? false).toBe(false);
  const p = pictureOf(d.picture);
  expect(uniform(p), `the canvas at ${t} is not one colour`).toBe(false);
  if (clear !== undefined) expect(Buffer.from(p.rgba).equals(Buffer.from(clear.rgba)), `the canvas at ${t} is not the clear one`).toBe(false);
  expect(frameIdOf(await lookLib(), p), `the frame id drawn at ${t}`).toBe(id);
}

/** The final error of a refused first read, and that nothing looped. */
async function assertUpdateNeededOnce(page: Page): Promise<ProbeReport> {
  await settle();
  const p = await probe(page);
  expect(p.events).toEqual({ snapshot: 0, applied: 0, error: 1 });
  expect(p.error?.code).toBe("NEWER_FORMAT");
  expect(p.snapshotGets, "snapshot.get once: no re-snapshot loop").toBe(1);
  return p;
}

/**
 * The reader floor `snapshot.get` serves beside the project (`minModelSchemaVersion`, #637;
 * absent: the project's `schemaVersion`). An older client tells an additive step from a
 * breaking one by it.
 */
async function servedFloor(row: Row): Promise<number> {
  const { project } = await row.writer.head(row.projectId);
  return (project.minModelSchemaVersion ?? project.schemaVersion) as number;
}

test.describe("skew", () => {
  test("s1_real_previous_client", async ({ shell }) => {
    const pin = readPin();
    const last = lastStepClass();
    // The pin is one step behind the tree (check-skew-pin.mjs keeps it so).
    expect(pin.schemaVersion).toBe(last.version - 1);
    const previous = previousClientDist();
    // A pin from before the tolerant client read (`Session.writable`) reads any newer model as
    // a breaking step's: through an additive step too it is told "update needed", once, final.
    // check-skew-pin.mjs keeps every pin at schema 10 or later on the tolerant read.
    const tolerant = readsNewerModels(previous);
    // The exception is 9 → 10 alone (owner, 2026-11-25, #317): every later pin reads newer
    // models, so an additive step takes the tolerant branch below.
    expect(tolerant || pin.schemaVersion < TOLERANT_READ_SCHEMA, `a pin at ${pin.schemaVersion} has the tolerant read`).toBe(true);
    await withRow(shell, { previous }, async (row) => {
      const { page, writer, projectId, timeline } = row;
      const before = await writer.head(projectId);
      if (last.cls === "breaking" || !tolerant) {
        expect(await subscribe(page, projectId, PREVIOUS)).toContain("NEWER_FORMAT");
        const p = await assertUpdateNeededOnce(page);
        expect(DAMAGE).not.toContain(p.failure?.code);
        if (last.cls === "breaking") {
          // A commit it sends, at its own schema, is refused by the server's step.
          const sent = await page.evaluate((o) => window.__harness.clientPath.send(o), { ops: edits(pin.schemaVersion, "plain", timeline), schemaVersion: pin.schemaVersion, baseRev: before.rev, generation: before.generation });
          expect("error" in sent ? sent.error.code : "accepted").toBe("SCHEMA_VERSION");
        }
        expect((await probe(page)).txCommitSchemas, "its own session sent nothing").toEqual(last.cls === "breaking" ? [pin.schemaVersion] : []);
        await assertUnharmed(row.server, projectId, before.rev);
        // A current client opened afterwards on the same project works.
        await page.evaluate(() => window.__harness.clientPath.close());
        await page.evaluate((url) => window.__harness.clientPath.connect(url), wsUrl(row.server));
        await page.evaluate((id) => window.__harness.clientPath.open("", { projectId: id }), projectId);
        expect(await subscribe(page, projectId)).toBe("subscribed");
        const edit = await guarded(page, edits(SCHEMA_VERSION, "plain", timeline));
        expect(edit.rev).toBe(before.rev + 1);
        await assertUnharmed(row.server, projectId, edit.rev);
      } else {
        // The real last step is additive and the pin reads it: it keeps working through it.
        expect(await servedFloor(row), "the served floor: one the pin meets").toBeLessThanOrEqual(pin.schemaVersion);
        await writer.commit(projectId, last.version, edits(last.version, "plain", timeline));
        expect(await subscribe(page, projectId, PREVIOUS)).toBe("subscribed");
        const streamed = await writer.commit(projectId, last.version, edits(last.version, "plain", timeline));
        await page.evaluate((rev) => window.__harness.clientPath.follow(rev, { patches: false }), streamed.rev);
        // It sends at its own version; the server commits it at its own, floor unchanged.
        const at = await writer.head(projectId);
        const plain = await page.evaluate((o) => window.__harness.clientPath.send(o), { ops: edits(pin.schemaVersion, "plain", timeline), schemaVersion: pin.schemaVersion, baseRev: at.rev, generation: at.generation });
        expect("record" in plain, JSON.stringify(plain)).toBe(true);
        if ("record" in plain) expect(plain.record.tx.schemaVersion).toBe(last.version);
        // The first record that uses the new step: it still follows, with no damage and no loop.
        const used = await writer.commit(projectId, last.version, edits(last.version, "new", timeline));
        await page.evaluate((rev) => window.__harness.clientPath.follow(rev, { patches: false }), used.rev);
        await settle();
        const p = await probe(page);
        expect(p.events.error, JSON.stringify(p.error)).toBe(0);
        expect(p.events.snapshot).toBe(1);
        // It skipped what the new step wrote: read-only from that record (codes only).
        expect(p.writable?.ok, "read-only after the new edit").toBe(false);
        expect(p.writable?.ok === false ? p.writable.error.code : undefined).toBe("NEWER_FORMAT");
        await assertUnharmed(row.server, projectId, used.rev);
      }
    });
  });

  test("s2_older_write_committed_at_server_version", async ({ shell }) => {
    await withRow(shell, { cls: "additive" }, async ({ server, page, writer, projectId, timeline }) => {
      // The older client's frame carries its own version; the server accepts it and commits the
      // record at the server's (its envelope, bindings and diff are that version's output).
      const at = await writer.head(projectId);
      const sent = await page.evaluate((o) => window.__harness.clientPath.send(o), { ops: edits(SCHEMA_VERSION, "plain", timeline), schemaVersion: SCHEMA_VERSION, baseRev: at.rev, generation: at.generation });
      expect("record" in sent, JSON.stringify(sent)).toBe(true);
      expect((await probe(page)).txCommitSchemas).toEqual([SCHEMA_VERSION]);
      if (!("record" in sent)) return;
      expect(sent.record.rev).toBe(at.rev + 1);
      expect(sent.record.tx.schemaVersion).toBe(NEXT);
      await assertUnharmed(server, projectId, sent.record.rev);
    });
  });

  test("s2_additive_keeps_working", async ({ shell }) => {
    await withRow(shell, { cls: "additive" }, async (row) => {
      const { page, writer, projectId, timeline } = row;
      expect(await servedFloor(row), "the served floor: one this client meets").toBeLessThanOrEqual(SCHEMA_VERSION);
      // A record the newer server writes that uses nothing new, before and after the client reads.
      await writer.commit(projectId, NEXT, edits(NEXT, "plain", timeline));
      expect(await subscribe(page, projectId)).toBe("subscribed");
      const streamed = await writer.commit(projectId, NEXT, edits(NEXT, "plain", timeline));
      await page.evaluate((rev) => window.__harness.clientPath.follow(rev, { patches: false }), streamed.rev);
      expect((await probe(page)).writable).toEqual({ ok: true });
      // The older client sends at its own version; the server commits it at its own, floor unchanged.
      const own = await guarded(page, edits(SCHEMA_VERSION, "plain", timeline));
      expect((await probe(page)).txCommitSchemas).toEqual([SCHEMA_VERSION]);
      expect(own.rev).toBe(streamed.rev + 1);
      expect(own.schemaVersion).toBe(NEXT);
      expect(own.minSchemaVersion ?? own.schemaVersion, "the record's reader floor").toBeLessThanOrEqual(SCHEMA_VERSION);
      // It read its own echo and stays writable.
      expect((await probe(page)).writable).toEqual({ ok: true });
      const state = await page.evaluate(() => window.__harness.clientPath.state());
      expect(state.hash).toBe(state.freshHash);
      const p = await probe(page);
      expect(p.events.error, JSON.stringify(p.error)).toBe(0);
      expect(p.events.snapshot).toBe(1);
    });
  });

  test("s2_partial_after_unknown_op", async ({ shell }) => {
    await withRow(shell, { cls: "additive" }, async (row) => {
      const { page, writer, projectId, timeline } = row;
      expect(await servedFloor(row), "the served floor: one this client meets").toBeLessThanOrEqual(SCHEMA_VERSION);
      expect(await subscribe(page, projectId)).toBe("subscribed");
      await clipOnPlayer(row);
      const probed = await writer.commit(projectId, NEXT, edits(NEXT, "new", timeline));
      await page.evaluate((rev) => window.__harness.clientPath.follow(rev, { patches: false }), probed.rev);
      // Partial from that record: it follows, and its own core refuses its writes.
      const partial = await probe(page);
      expect(partial.writable?.ok).toBe(false);
      const refusal = partial.writable?.ok === false ? partial.writable.error : undefined;
      expect(refusal?.code).toBe("NEWER_FORMAT");
      expect(refusal?.details).toMatchObject({ class: "additive", schemaVersion: NEXT, supported: SCHEMA_VERSION, sinceRev: probed.rev });
      const refused = await guarded(page, edits(SCHEMA_VERSION, "plain", timeline)).then(
        () => "sent",
        (e: unknown) => String(e),
      );
      expect(refused).toContain("NEWER_FORMAT");
      expect((await probe(page)).txCommitFrames, "nothing was sent after the refusal").toBe(partial.txCommitFrames);
      // Later known ops still apply, and replay equals a fresh snapshot.
      const later = await writer.commit(projectId, NEXT, edits(NEXT, "plain", timeline));
      await page.evaluate((rev) => window.__harness.clientPath.follow(rev, { patches: false }), later.rev);
      const state = await page.evaluate(() => window.__harness.clientPath.state());
      expect(state.hash).toBe(state.freshHash);
      // It still draws: the clip's frame three frames on, composited here from the partial state.
      await assertDrawn(row, "1/10", 3);
      await page.evaluate(() => window.__harness.clientPath.unmountPlayer());
      // Reconnected onto the partial branch, it is read-only again.
      const epoch = await page.evaluate(() => window.__harness.clientPath.epoch());
      await page.evaluate(() => window.__harness.clientPath.holdTickets());
      await page.evaluate(() => window.__harness.clientPath.dropSocket());
      await page.evaluate(() => window.__harness.clientPath.releaseTickets());
      await page.evaluate((e) => window.__harness.clientPath.resnapshot(e), epoch);
      const again = await probe(page);
      expect(again.writable?.ok).toBe(false);
      expect(again.events.error, JSON.stringify(again.error)).toBe(0);
      expect(again.events.snapshot, "one re-snapshot: the reconnect").toBe(2);
      expect(DAMAGE).not.toContain(again.failure?.code);
    });
  });

  test("s3_breaking_is_update_needed_once", async ({ shell }) => {
    await withRow(shell, { cls: "breaking" }, async ({ page, writer, projectId, timeline }) => {
      expect(await subscribe(page, projectId)).toContain("NEWER_FORMAT");
      const p = await assertUpdateNeededOnce(page);
      expect(p.error?.details).toMatchObject({ class: "breaking", schemaVersion: NEXT, supported: SCHEMA_VERSION });
      // A tx at the older version, against the generation a current client read, is refused by the step.
      const sent = await writer.attempt(projectId, SCHEMA_VERSION, edits(SCHEMA_VERSION, "plain", timeline));
      expect("error" in sent ? sent.error.code : "accepted").toBe("SCHEMA_VERSION");
      if ("error" in sent) expect(sent.error.details).toMatchObject({ expected: NEXT, actual: SCHEMA_VERSION });
    });
  });

  test("s3_server_unharmed", async ({ shell }) => {
    await withRow(shell, { cls: "breaking" }, async ({ server, page, writer, projectId, timeline }) => {
      const before = await writer.head(projectId);
      expect(await subscribe(page, projectId)).toContain("NEWER_FORMAT");
      await assertUpdateNeededOnce(page);
      const sent = await writer.attempt(projectId, SCHEMA_VERSION, edits(SCHEMA_VERSION, "plain", timeline));
      expect("error" in sent).toBe(true);
      await assertUnharmed(server, projectId, before.rev);
      // A current client (at the server's version) on the same project works.
      const edit = await writer.commit(projectId, NEXT, edits(NEXT, "plain", timeline));
      expect(edit.rev).toBe(before.rev + 1);
      await assertUnharmed(server, projectId, edit.rev);
    });
  });

  test("s4_protocol_outside_range", async ({ shell }) => {
    const server = await startSkew({});
    try {
      const v = CLIENT_PROTOCOL.max + 1;
      // The plain `/rpc` over HTTP answers 426 with the server's range.
      const res = await fetch(`${server.origin}/rpc`);
      expect(res.status).toBe(426);
      const { protocol } = (await res.json()) as { protocol: { min: number; max: number } };
      const { opened, close } = await openHarness(shell, server.origin);
      try {
        await opened.page.exposeFunction("__finTicket", () => server.ticket());
        const r = await opened.page.evaluate(([url, n]) => window.__harness.clientPath.connect(url!, { protocol: { min: n as number, max: n as number } }).then(() => "connected", (e: unknown) => String(e)), [wsUrl(server), v] as const);
        expect(r).toContain("PROTOCOL_MISMATCH");
        const p = await probe(opened.page);
        expect(p.failure?.code).toBe("PROTOCOL_MISMATCH");
        expect(p.failure?.details).toEqual({ serverRange: protocol, clientRange: { min: v, max: v } });
      } finally {
        await close();
      }
    } finally {
      await server.stop();
    }
  });

  test("s5_ahead_additive_reads_and_follows", async ({ shell }) => {
    await withRow(shell, { ahead: "additive" }, async ({ page, writer, projectId, timeline }) => {
      // Records of the older server, before and after the client ahead reads: it upcasts them.
      await writer.commit(projectId, SCHEMA_VERSION, edits(SCHEMA_VERSION, "plain", timeline));
      expect(await subscribe(page, projectId, AHEAD)).toBe("subscribed");
      expect((await probe(page)).wasmSchema, "the n+1/ client's module is the one subscribed").toBe(NEXT);
      const streamed = await writer.commit(projectId, SCHEMA_VERSION, edits(SCHEMA_VERSION, "plain", timeline));
      // The streamed record replays, or the probe names why (not a follow timeout).
      await expect.poll(async () => {
        const q = await probe(page);
        return q.rev === streamed.rev || q.events.error > 0 || q.failure !== undefined;
      }).toBe(true);
      const early = await probe(page);
      expect(early.failure?.code, JSON.stringify(early.failure)).not.toBe("REPLAY_FAILED");
      expect(early.events.error, JSON.stringify(early.error)).toBe(0);
      await page.evaluate((rev) => window.__harness.clientPath.follow(rev, { patches: false }), streamed.rev);
      await settle();
      const p = await probe(page);
      expect(p.events.error, JSON.stringify(p.error)).toBe(0);
      expect(p.events.snapshot, "exactly one snapshot: no re-snapshot loop").toBe(1);
      expect(p.snapshotGets).toBe(1);
      expect(DAMAGE).not.toContain(p.failure?.code);
      expect(p.rev).toBe(streamed.rev);
      // The server meets the additive client's floor: its own core lets it try.
      expect(p.writable).toEqual({ ok: true });
      const state = await page.evaluate(() => window.__harness.clientPath.state());
      expect(state.hash, "replay equals a fresh snapshot").toBe(state.freshHash);
    });
  });

  test("s5_ahead_plain_edit_stored_at_server_version", async ({ shell }) => {
    await withRow(shell, { ahead: "additive" }, async ({ server, page, writer, projectId, timeline }) => {
      const before = await writer.head(projectId);
      expect(await subscribe(page, projectId, AHEAD)).toBe("subscribed");
      expect((await probe(page)).wasmSchema, "the n+1/ client's module is the one subscribed").toBe(NEXT);
      // Sent at the client's own version with its floor; stored at the server's.
      const plain = await guarded(page, edits(NEXT, "plain", timeline), NEXT);
      expect(plain.rev).toBe(before.rev + 1);
      expect(plain.schemaVersion, "a record carries the version of the code that wrote it").toBe(SCHEMA_VERSION);
      const p = await probe(page);
      expect(p.txCommitSchemas, "one frame, at the client's own version").toEqual([NEXT]);
      expect(p.failure, JSON.stringify(p.failure)).toBeUndefined();
      expect(p.writable).toEqual({ ok: true });
      expect(p.rev, "it follows its own edit").toBe(plain.rev);
      await assertUnharmed(server, projectId, plain.rev);
    });
  });

  test("s5_ahead_new_edit_refused_per_edit", async ({ shell }) => {
    await withRow(shell, { ahead: "additive" }, async ({ server, page, writer, projectId, timeline }) => {
      const before = await writer.head(projectId);
      expect(await subscribe(page, projectId, AHEAD)).toBe("subscribed");
      expect((await probe(page)).wasmSchema, "the n+1/ client's module is the one subscribed").toBe(NEXT);
      // An edit using the newer step: the server cannot read `skew.probe`; that edit is refused.
      expect(await refusedGuard(page, edits(NEXT, "new", timeline), NEXT)).toContain("EDIT_TOO_NEW");
      // The refused edit left the head where it was, and verify passes.
      await assertUnharmed(server, projectId, before.rev);
      const p = await probe(page);
      expect(p.failure?.code).toBe("EDIT_TOO_NEW");
      expect(p.failure?.details).toEqual({ serverSchema: SCHEMA_VERSION, clientSchema: NEXT, op: "skew.probe" });
      expect(p.failure?.message).toContain("server update needed");
      // Per edit, not final: the copy stays writable and its next plain edit is stored.
      expect(p.writable).toEqual({ ok: true });
      const acceptedBefore = acceptedCommits(await journal(server));
      const plain = await guarded(page, edits(NEXT, "plain", timeline), NEXT);
      expect([plain.rev, plain.schemaVersion]).toEqual([before.rev + 1, SCHEMA_VERSION]);
      await settle();
      const after = await probe(page);
      expect(after.txCommitSchemas, "both edits were sent, at the client's version").toEqual([NEXT, NEXT]);
      expect(after.events.error, JSON.stringify(after.error)).toBe(0);
      expect(after.events.snapshot, "no re-snapshot loop").toBe(1);
      expect(after.snapshotGets).toBe(1);
      expect(DAMAGE).not.toContain(after.failure?.code);
      expect(after.rev).toBe(plain.rev);
      const state = await page.evaluate(() => window.__harness.clientPath.state());
      expect(state.hash, "replay equals a fresh snapshot").toBe(state.freshHash);
      await assertUnharmed(server, projectId, plain.rev);
      await assertNoDamageEvents(server, acceptedBefore);
    });
  });

  test("s6_ahead_breaking_read_only", async ({ shell }) => {
    await withRow(shell, { ahead: "breaking" }, async ({ page, writer, projectId, timeline }) => {
      expect(await subscribe(page, projectId, AHEAD)).toBe("subscribed");
      expect((await probe(page)).wasmSchema, "the n+1/ client's module is the one subscribed").toBe(NEXT);
      // It still reads and follows the older server.
      const streamed = await writer.commit(projectId, SCHEMA_VERSION, edits(SCHEMA_VERSION, "plain", timeline));
      await page.evaluate((rev) => window.__harness.clientPath.follow(rev, { patches: false }), streamed.rev);
      const p = await probe(page);
      expect(p.rev, "it follows the older server's record").toBe(streamed.rev);
      const state = await page.evaluate(() => window.__harness.clientPath.state());
      expect(state.hash, "replay equals a fresh snapshot").toBe(state.freshHash);
      expect(p.writable?.ok, "read-only: the server cannot read its edits").toBe(false);
      const refusal = p.writable?.ok === false ? p.writable.error : undefined;
      expect(refusal?.code).toBe("SERVER_TOO_OLD");
      expect(refusal?.details).toEqual({ serverSchema: SCHEMA_VERSION, clientSchema: NEXT });
      expect(await refusedGuard(page, edits(NEXT, "plain", timeline), NEXT)).toContain("SERVER_TOO_OLD");
      await settle();
      const after = await probe(page);
      expect(after.txCommitFrames, "no commit frame is sent").toBe(0);
      expect(after.events.error, JSON.stringify(after.error)).toBe(0);
      expect(after.events.snapshot).toBe(1);
    });
  });
});
