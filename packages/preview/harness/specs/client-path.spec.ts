// The headless client-path run, stage 1 (#317, arch D49): a browser page connects to the server
// over the wire `fin` speaks (`ws-client.ts`), opens a project by id, follows it (ops and patches),
// edits it, and checks what it holds against the server. The steps are `gate-steps.json`'s, in
// its order, each a `test.step`; the run fails unless every one of them ran. Nothing here skips:
// a step that cannot run where the spec runs fails. The frame step's second half (stage 2, Task 3)
// mounts the shipped player on the run's session and reads its canvas back: the frame drawn at
// each time is `fin look`'s, by the frame id the clip carries, and the edit step's trim reached it.
// The `pending` step (#321, arch D50) edits through the page's `PendingQueue` while the page holds
// the commit's reply and its record: the edit shows in the plan hash and on the canvas first.
// The `presence` step (#321, plan Task 9) opens a second page for another person: its drag is
// drawn on this page's canvas and reverts on the drop, its playhead and selection are listed here,
// so is the scripted agent at work on its own branch, and the server stores nothing of it.
import { randomUUID } from "node:crypto";
import { readFileSync, rmSync, writeFileSync } from "node:fs";
import { isAbsolute, join, relative } from "node:path";
import { CLIENT_PROTOCOL } from "../../src/rpc/wire.ts";
import type { DrawnReport, Readback } from "../client-frame.ts";
import type {} from "../harness.ts";
import type { PresenceRow } from "../client-presence.ts";
import { expect, type Opened, openHarness, type RunningHarness, type Shell, test } from "../fixtures.ts";
import { AGENT_FILE, filesHolding } from "../presence-agent.ts";
import { CLIP, headOf, makeProxies, seedProject, type Seeded } from "../project.ts";

const STEPS = (JSON.parse(readFileSync(new URL("../gate-steps.json", import.meta.url), "utf8")) as Record<string, string[]>)["specs/client-path.spec.ts"]!;

/** Timeline times the frame step compares (all inside the edited clip). */
const FRAME_TIMES = ["0", "1/10", "1/5"];
/** The time whose picture is read before and after the edit step's trim (one of `FRAME_TIMES`). */
const TRIMMED = "1/10";
/** The trim: the clip's start edge, rippled, two frames (the source moves by as much). */
const TRIM = { delta: "1/15", frames: 2 };
/** The player canvas's long side; the short one keeps the timeline's aspect. */
const CANVAS_LONG = 640;

/** The frame-id reader the e2e look scenarios use (`scripts/e2e/look-lib.mjs`): untyped `.mjs`. */
interface Picture {
  width: number;
  height: number;
  rgba: Uint8Array;
}
interface LookLib {
  readPng(path: string): Picture;
  readFrameId(p: Picture, place: (cx: number, cy: number) => [number, number], scale: number): number | undefined;
}
const LOOK_LIB: string = "../../../../scripts/e2e/look-lib.mjs";
const lookLib = (): Promise<LookLib> => import(new URL(LOOK_LIB, import.meta.url).href) as Promise<LookLib>;

const pictureOf = (r: Readback): Picture => ({ width: r.width, height: r.height, rgba: new Uint8Array(Buffer.from(r.rgba, "base64")) });

/** The clip's frame id in `p`: its coded 960×540 grid contained, centred, in the picture (the clip is 16:9). */
function frameIdOf(lib: LookLib, p: Picture): number | undefined {
  const scale = Math.min(p.width / 960, p.height / 540);
  const [x0, y0] = [(p.width - 960 * scale) / 2, (p.height - 540 * scale) / 2];
  return lib.readFrameId(p, (cx, cy) => [x0 + scale * cx, y0 + scale * cy], scale);
}

/** The clip's source frame at timeline time `t` after the trim (`t` a multiple of 1/30). */
function sourceFrame(t: string): number {
  const [n, d = "1"] = t.split("/");
  return TRIM.frames + (30 * Number(n)) / Number(d);
}

/** Whether every pixel of `p` is one colour (a canvas left at its clear colour is). */
function uniform(p: Picture): boolean {
  for (let i = 4; i < p.rgba.length; i++) if (p.rgba[i] !== p.rgba[i % 4]) return false;
  return true;
}

interface Ctx {
  readonly harness: RunningHarness;
  readonly opened: Opened;
  readonly shell: Shell;
  projectId?: string;
  dir?: string;
  seeded?: Seeded;
  asset?: string;
  item?: string;
  /** The canvas before the player drew anything, and the picture at `TRIMMED` before the trim. */
  clear?: Readback;
  before?: DrawnReport;
  /** The frame step's picture at `TRIMMED` (the pending step's edit changes it). */
  drawnTrimmed?: Picture;
}

const cp = (ctx: Ctx) => ctx.opened.page;

/** The steps, by their names in `gate-steps.json`. */
const STEP: Record<string, (ctx: Ctx) => Promise<void>> = {
  async connect(ctx) {
    await cp(ctx).exposeFunction("__finTicket", () => ctx.harness.ticket());
    const r = await cp(ctx).evaluate((url) => window.__harness.clientPath.connect(url), `${ctx.harness.origin.replace(/^http/, "ws")}/rpc`);
    // The client offered its whole range; the server answered the newest version both speak.
    expect(r.clientRange).toEqual({ min: CLIENT_PROTOCOL.min, max: CLIENT_PROTOCOL.max });
    expect(r.protocolVersion).toBeGreaterThanOrEqual(CLIENT_PROTOCOL.min);
    expect(r.protocolVersion).toBeLessThanOrEqual(CLIENT_PROTOCOL.max);
    expect(r.protocolVersion).toBe(Math.min(CLIENT_PROTOCOL.max, r.protocol?.max ?? r.protocolVersion));
    expect(r.subprotocol).toBe(`finisher.v${r.protocolVersion}`);
    expect(r.capabilities).toEqual(expect.arrayContaining(["patches.subscribe", "project.list"]));
  },

  async open(ctx) {
    const r = await cp(ctx).evaluate(() => window.__harness.clientPath.open("Client path"));
    expect(r.opened.projectId).toBe(r.created.projectId);
    expect(r.listed, "project.list shows the project").toBeDefined();
    expect(r.listed!.open).toBe(true);
    // Created without a folder (#318): in the server's first project root, the run's own.
    const dir = r.listed!.dir!;
    const rel = relative(ctx.harness.projectRoot, dir);
    expect(rel !== "" && !rel.startsWith("..") && !isAbsolute(rel), `${dir} is under ${ctx.harness.projectRoot}`).toBe(true);
    const projectId = r.created.projectId;
    ctx.projectId = projectId;
    ctx.dir = dir;
    // The fixture project (another writer, by RPC): a video track and a generated clip to add.
    ctx.seeded = await seedProject(ctx.harness, { projectId, dir });
  },

  async subscribe(ctx) {
    const r = await cp(ctx).evaluate((id) => window.__harness.clientPath.subscribe(id), ctx.projectId!);
    const head = await headOf(ctx.harness, ctx.projectId!);
    expect(r.epoch).toBe(1);
    expect(r.rev).toBe(head.rev);
    expect(r.generation).toEqual(head.generation);
    // The patch stream opened beside the session, from the same revision and generation.
    expect(r.patches).toEqual({ fromRev: r.rev, generation: r.generation });
    expect(r.timeline).toBe(ctx.seeded!.timeline);
    expect(r.errors).toEqual([]);
  },

  async edit(ctx) {
    const s = ctx.seeded!;
    const page = cp(ctx);
    // Three own edits, each against the session's rev and generation; a later one names an
    // earlier one's new entity by the id its record bound.
    const added = await page.evaluate((op) => window.__harness.clientPath.commit([{ ...op, id: "$a" }]), s.assetAdd);
    expect(added.applied).toEqual({ epoch: 1, rev: added.rev });
    const asset = added.bindings["$a"]!;
    expect(asset).toBeDefined();
    expect(added.patch.upserts).toContainEqual({ kind: "asset", id: asset });
    const inserted = await page.evaluate(
      ({ track, asset, duration }) => window.__harness.clientPath.commit([{ op: "item.insert", id: "$c", track, at: "0", duration, mode: "overwrite", kind: "clip", asset, sourceIn: "0" }]),
      { track: s.track, asset, duration: CLIP.duration },
    );
    expect(inserted.rev).toBe(added.rev + 1);
    const item = inserted.bindings["$c"]!;
    expect(inserted.applied).toEqual({ epoch: 1, rev: inserted.rev });
    expect(inserted.patch.upserts).toContainEqual({ kind: "item", id: item });
    // The frame step's drawn half needs the picture before the trim: the player goes on the run's
    // session now, its media through the proxies (the route 6F names: `fin media proxy`).
    makeProxies(ctx.harness, ctx.dir!, asset);
    const canvas = await canvasSize(ctx);
    const mounted = await page.evaluate((size) => window.__harness.clientPath.mountPlayer(size), canvas);
    expect(mounted.mode).toBe("engine");
    ctx.clear = mounted.clear;
    ctx.before = await page.evaluate((t) => window.__harness.clientPath.drawAt(t), TRIMMED);
    const trimmed = await page.evaluate(({ item, delta }) => window.__harness.clientPath.commit([{ op: "item.trim", item, edge: "start", delta, mode: "ripple" }]), { item, delta: TRIM.delta });
    expect(trimmed.rev).toBe(inserted.rev + 1);
    expect(trimmed.applied).toEqual({ epoch: 1, rev: trimmed.rev });
    expect(trimmed.patch.upserts).toContainEqual({ kind: "item", id: item });
    // A fourth edit by `fin`, another writer: it arrives the same way.
    ctx.harness.fin(["item", "trim", item, "--end", "-1/30"], { cwd: ctx.dir! });
    const head = await headOf(ctx.harness, ctx.projectId!);
    expect(head.rev).toBe(trimmed.rev + 1);
    const followed = await page.evaluate((rev) => window.__harness.clientPath.follow(rev), head.rev);
    expect(followed.applied).toEqual({ epoch: 1, rev: head.rev });
    expect(followed.patch?.upserts).toContainEqual({ kind: "item", id: item });
    ctx.asset = asset;
    ctx.item = item;
  },

  async state(ctx) {
    // Replay equals snapshot: the followed session's hash is a fresh snapshot's.
    const r = await cp(ctx).evaluate(() => window.__harness.clientPath.state());
    expect(r.freshRev).toBe(r.rev);
    expect(r.hash).toMatch(/^[0-9a-f]{64}$/);
    expect(r.hash).toBe(r.freshHash);
  },

  async frame(ctx) {
    // The first half: the plans. The proxies the server's frames read were made by the edit step.
    const r = await cp(ctx).evaluate((times) => window.__harness.clientPath.frames(times), FRAME_TIMES);
    expect(r.serverRev).toBe(r.rev);
    expect(r.frames.map((f) => f.at)).toEqual(FRAME_TIMES);
    for (const f of r.frames) {
      expect(f.local, `the plan at ${f.at}`).toMatch(/^[0-9a-f]{64}$/);
      expect(f.local, `the plan at ${f.at}`).toBe(f.server);
    }
    // Three times, three plans: a comparison that ignored the time would not be one.
    expect(new Set(r.frames.map((f) => f.local)).size).toBe(FRAME_TIMES.length);
    await drawnHalf(ctx);
  },

  async pending(ctx) {
    const page = cp(ctx);
    const lib = await lookLib();
    const start = await page.evaluate((t) => window.__harness.clientPath.pendingState(t), TRIMMED);
    expect(start.rev).toBe((await headOf(ctx.harness, ctx.projectId!)).rev);
    await page.evaluate(() => window.__harness.clientPath.pendingHold());
    // The player away from the time the edit changes, so drawing that time after it is a new picture.
    await page.evaluate(() => window.__harness.clientPath.drawAt("0"));
    // Two more frames off the clip's start: the picture at `TRIMMED` moves on by as many.
    const edit = await page.evaluate(
      ({ item, delta, t }) => window.__harness.clientPath.pendingEdit([{ op: "item.trim", item, edge: "start", delta, mode: "ripple" }], t),
      { item: ctx.item!, delta: TRIM.delta, t: TRIMMED },
    );
    // The hash half: the plan changed while no record was applied; the committed state did not.
    expect(edit.rev).toBe(start.rev);
    expect(edit.stateHash).toBe(start.stateHash);
    expect(edit.speculativeHash).not.toBe(edit.stateHash);
    expect(edit.frameHash).not.toBe(start.frameHash);
    // The server committed it and answered, and its record reached the page, which holds both.
    await expect.poll(async () => (await headOf(ctx.harness, ctx.projectId!)).rev).toBe(start.rev + 1);
    await expect.poll(() => page.evaluate((t) => window.__harness.clientPath.pendingState(t), TRIMMED)).toMatchObject({ replies: 1, heldRecords: 1 });
    // The drawn half: the canvas shows the edit before its record is let through.
    const d = await page.evaluate((t) => window.__harness.clientPath.drawAt(t), TRIMMED);
    expect(d.drawnAfter).toBeGreaterThan(d.drawnBefore);
    const p = pictureOf(d.picture);
    expect(Buffer.from(p.rgba).equals(Buffer.from(ctx.drawnTrimmed!.rgba)), `the picture at ${TRIMMED} changed with the pending edit`).toBe(false);
    expect(frameIdOf(lib, p), `the frame id drawn at ${TRIMMED} with the pending edit`).toBe(frameIdOf(lib, ctx.drawnTrimmed!)! + TRIM.frames);
    // A second edit queues behind the one out: it is drawn too, and not sent.
    const queued = await page.evaluate(
      ({ timeline, t }) => window.__harness.clientPath.pendingEdit([{ op: "marker.add", id: "$q", timeline, at: "1/30", label: "queued" }], t),
      { timeline: ctx.seeded!.timeline, t: TRIMMED },
    );
    expect(queued.speculativeHash).not.toBe(edit.speculativeHash);
    const held = await page.evaluate((t) => window.__harness.clientPath.pendingState(t), TRIMMED);
    expect(held.rev).toBe(start.rev);
    expect(held.rows).toEqual([
      { txId: edit.txId, state: "sent" },
      { txId: queued.txId, state: "queued" },
    ]);
    // Another writer's edit lands in between: the queued edit is rebased over it in the core.
    ctx.harness.fin(["marker", "add", "--at", "0", "--label", "pending"], { cwd: ctx.dir! });
    expect((await headOf(ctx.harness, ctx.projectId!)).rev).toBe(start.rev + 2);
    const done = await page.evaluate((t) => window.__harness.clientPath.pendingRelease(t), TRIMMED);
    expect(done.settled.rev).toBe(start.rev + 1);
    expect(done.all).toEqual([
      { txId: edit.txId, rev: start.rev + 1 },
      { txId: queued.txId, rev: start.rev + 3 },
    ]);
    const own = done.notices.findIndex((n) => n.type === "resolved" && n.txId === edit.txId);
    expect(done.notices[own]).toMatchObject({ rev: start.rev + 1 });
    // After the own record, the only other record before its own is the foreign one.
    expect(done.notices.slice(own + 1)).toContainEqual({ type: "rebased", txId: queued.txId });
    expect(done.notices).toContainEqual(expect.objectContaining({ type: "resolved", txId: queued.txId, rev: start.rev + 3 }));
    expect(done.notices.filter((n) => n.type === "dropped")).toEqual([]);
    expect(done.rows).toEqual([]);
    // The prediction was what the server committed: the plan at `TRIMMED` is the one drawn.
    expect(done.frameHash).toBe(edit.frameHash);
    const head = await headOf(ctx.harness, ctx.projectId!);
    expect(head.rev).toBe(start.rev + 3);
    const followed = await page.evaluate((rev) => window.__harness.clientPath.follow(rev, { patches: false }), head.rev);
    expect(followed.applied.rev).toBe(head.rev);
    // After both, the state equals a fresh snapshot's.
    const r = await page.evaluate(() => window.__harness.clientPath.state());
    expect(r.rev).toBe(head.rev);
    expect(r.hash).toBe(r.freshHash);
    const after = await page.evaluate((t) => window.__harness.clientPath.pendingState(t), TRIMMED);
    expect(after.speculativeHash).toBe(after.stateHash);
    // The player stays up for the presence step, which unmounts it.
  },

  async presence(ctx) {
    const b = cp(ctx);
    const lib = await lookLib();
    const { item, projectId } = { item: ctx.item!, projectId: ctx.projectId! };
    const timeline = ctx.seeded!.timeline;
    /** Kept only by the state sent: if any file of the server holds it afterwards, presence was stored. */
    const probe = `probe-${randomUUID()}`;
    const others = () => b.evaluate(() => window.__harness.clientPath.presenceOthers());
    const frame = () => b.evaluate((t) => window.__harness.clientPath.presenceFrame(t), TRIMMED);
    /** This page's frame id at `TRIMMED`, drawn afresh (the player away and back), and the provider that drew it. */
    const drawn = async () => {
      await b.evaluate(() => window.__harness.clientPath.drawAt("0"));
      const d = await b.evaluate((t) => window.__harness.clientPath.drawAt(t), TRIMMED);
      expect(d.drawnAfter).toBeGreaterThan(d.drawnBefore);
      return { id: frameIdOf(lib, pictureOf(d.picture)), provider: d.provider };
    };
    await b.evaluate(() => window.__harness.clientPath.presenceStart());
    // Page A: another person's client on the same project, its own connection, session and core.
    const other = await openHarness(ctx.shell, ctx.harness.origin);
    let start: Awaited<ReturnType<typeof frame>> | undefined;
    try {
      const a = other.opened.page;
      await a.exposeFunction("__finTicket", () => ctx.harness.ticket());
      await a.evaluate((url) => window.__harness.clientPath.connect(url), `${ctx.harness.origin.replace(/^http/, "ws")}/rpc`);
      await a.evaluate((id) => window.__harness.clientPath.open("", { projectId: id }), projectId);
      const sub = await a.evaluate((id) => window.__harness.clientPath.subscribe(id), projectId);
      expect(sub.rev).toBe((await headOf(ctx.harness, projectId)).rev);
      await a.evaluate(() => window.__harness.clientPath.presenceStart());
      start = await frame();
      expect(start.rev).toBe(sub.rev);
      const idBefore = await drawn();
      // A drags the clip's start edge two frames on: drawn here as an overlay, never committed.
      await a.evaluate(({ item, delta }) => window.__harness.clientPath.presenceDrag([{ op: "item.trim", item, edge: "start", delta, mode: "ripple" }]), { item, delta: TRIM.delta });
      await expect.poll(async () => (await frame()).frameHash, { timeout: 30_000 }).not.toBe(start.frameHash);
      const during = await frame();
      expect([during.rev, during.stateHash, during.speculativeHash]).toEqual([start.rev, start.stateHash, start.speculativeHash]);
      const dragging = (await others()).find((o) => o.drag !== undefined);
      expect(dragging, JSON.stringify(await others())).toMatchObject({ sameBranch: true, stale: false, drag: "drawn", sender: { kind: "local" } });
      // The drawn half: the compositor draws this page's plan, overlays included (6F Task 9); the
      // server-frames provider draws the server's committed state, which no drag ever reaches.
      const under = await drawn();
      if (under.provider === "compositor") expect(under.id, `the frame id drawn at ${TRIMMED} under A's drag`).toBe(idBefore.id! + TRIM.frames);
      else {
        expect(under.id, `the server's frame at ${TRIMMED} is the committed one`).toBe(idBefore.id);
        test.info().annotations.push({ type: "presence drawn half", description: `provider ${String(under.provider)}: the drag is in the plan hash only until the compositor draws (6F Task 9)` });
      }
      // A's playhead and selection reach this page (listed, not drawn); an id it does not know is kept.
      await a.evaluate((tl) => window.__harness.clientPath.presencePlayhead({ timeline: tl, time: "1/10", playing: true, rate: 1 }), timeline);
      const selection = [
        { kind: "item" as const, id: item },
        { kind: "marker" as const, id: probe },
      ];
      await a.evaluate((sel) => window.__harness.clientPath.presenceSelection(sel), selection);
      await expect
        .poll(async () => (await others()).find((o) => o.connection === dragging!.connection)?.selection, { timeout: 30_000 })
        .toEqual(selection);
      const listed = (await others()).find((o) => o.connection === dragging!.connection)!;
      expect(listed).toMatchObject({ timeline, playhead: { time: "1/10", playing: true, rate: 1 } });
      expect(listed.playhead!.timeNow).toBeGreaterThanOrEqual(0.1);
      // The drop: the overlay goes here at once, the picture with it.
      await a.evaluate(() => window.__harness.clientPath.presenceDrag(null));
      await expect.poll(async () => (await frame()).frameHash, { timeout: 30_000 }).toBe(start.frameHash);
      expect((await drawn()).id, `the frame id drawn at ${TRIMMED} after the drop`).toBe(idBefore.id);
      // An agent session of the scripted harness: the server shows it at work on its own branch.
      const file = join(ctx.dir!, AGENT_FILE);
      writeFileSync(file, JSON.stringify({ item }));
      const session = await ctx.harness.call<{ sessionInfo: { id: string } }>("agent.session.start", { projectId, harness: "fake", prompt: "trim the clip" });
      const sessionId = session.sessionInfo.id;
      const agentOf = (rows: PresenceRow[]) => rows.find((o) => o.sender.kind === "agent" && o.sender.sessionId === sessionId);
      try {
        // Its timeline is resolved at most twice a second (Task 8): a first state may name the items only.
        await expect.poll(async () => agentOf(await others())?.focus, { timeout: 120_000 }).toEqual({ items: [item], timeline });
        expect(agentOf(await others())).toMatchObject({ sameBranch: false, stale: false });
      } finally {
        rmSync(file, { force: true });
      }
      // The run ends with the child: the agent leaves.
      await expect.poll(async () => agentOf(await others()), { timeout: 60_000 }).toBeUndefined();
      await ctx.harness.call("agent.session.end", { sessionId });
      // A goes: so does everything of it here.
      const closed = await a.evaluate(() => window.__harness.clientPath.close());
      expect(closed.errors).toEqual([]);
      await expect.poll(async () => (await others()).length, { timeout: 30_000 }).toBe(0);
    } finally {
      await other.close();
    }
    expect(await frame()).toMatchObject({ frameHash: start!.frameHash });
    // Nothing of presence was stored: no file of the server's data or of the project holds the probe.
    // A file the server holds locked cannot be read on Windows: only lock files, which are small.
    const locked: Array<{ path: string; size: number }> = [];
    expect(filesHolding([ctx.harness.serverData, ctx.dir!], probe, locked)).toEqual([]);
    if (locked.length > 0) test.info().annotations.push({ type: "presence locked files", description: JSON.stringify(locked) });
    expect(locked.filter((f) => f.size > 4096), "a locked file too large to be a lock file").toEqual([]);
    await b.evaluate(() => window.__harness.clientPath.unmountPlayer());
  },

  async resync(ctx) {
    const page = cp(ctx);
    const before = await page.evaluate(() => window.__harness.clientPath.epoch());
    // The socket drops under the session; it may reconnect only once both `fin` writes are in.
    await page.evaluate(() => window.__harness.clientPath.holdTickets());
    await page.evaluate(() => window.__harness.clientPath.dropSocket());
    ctx.harness.fin(["undo"], { cwd: ctx.dir! });
    ctx.harness.fin(["marker", "add", "--at", "0", "--label", "while away"], { cwd: ctx.dir! });
    const away = await headOf(ctx.harness, ctx.projectId!);
    await page.evaluate(() => window.__harness.clientPath.releaseTickets());
    const snap = await page.evaluate((epoch) => window.__harness.clientPath.resnapshot(epoch), before);
    expect(snap).toEqual({ type: "snapshot", epoch: before + 1, rev: away.rev, reason: "reconnect" });
    // It follows again: one more `fin` edit arrives as a streamed record on the reopened stream.
    ctx.harness.fin(["marker", "add", "--at", "1/30", "--label", "back"], { cwd: ctx.dir! });
    const head = await headOf(ctx.harness, ctx.projectId!);
    expect(head.rev).toBe(away.rev + 1);
    const followed = await page.evaluate((rev) => window.__harness.clientPath.follow(rev, { patches: false }), head.rev);
    expect(followed.applied).toEqual({ epoch: before + 1, rev: head.rev });
    const r = await page.evaluate(() => window.__harness.clientPath.state());
    expect(r.rev).toBe(head.rev);
    expect(r.hash).toBe(r.freshHash);
  },

  async close(ctx) {
    const r = await cp(ctx).evaluate(() => window.__harness.clientPath.close());
    expect(r.errors).toEqual([]);
    expect(r.skipped).toBe(0);
  },
};

/** The player canvas's size: the timeline's aspect, `CANVAS_LONG` on its long side. */
async function canvasSize(ctx: Ctx): Promise<{ width: number; height: number }> {
  const snap = await ctx.harness.call<{ project: { timelines: Array<{ id: string; resolution: { width: number; height: number } }> } }>("snapshot.get", { projectId: ctx.projectId!, branch: "main" });
  const { width, height } = snap.project.timelines.find((t) => t.id === ctx.seeded!.timeline)!.resolution;
  const k = CANVAS_LONG / Math.max(width, height);
  return { width: Math.round(width * k), height: Math.round(height * k) };
}

/**
 * The frame step's second half: the player on the run's session presents a frame at each time (its
 * presented-frame counter advances and the canvas read back is not the clear colour), the frame
 * id read from it is the one read from `fin look`'s still at that time (and the one the clip puts
 * there: a mapping both shared would pass otherwise), and the picture at `TRIMMED` is not the one
 * the edit step read before its trim. Plan hashes and frame ids alone pass when nothing is drawn.
 */
async function drawnHalf(ctx: Ctx): Promise<void> {
  const page = cp(ctx);
  const lib = await lookLib();
  const clear = pictureOf(ctx.clear!);
  expect(uniform(clear), "the canvas before the first draw is one colour").toBe(true);
  const { width, height } = clear;
  const look = ctx.harness.fin(["look", "--at", FRAME_TIMES.join(","), "--size", `${width}x${height}`], { cwd: ctx.dir! }) as { stills: Array<{ path: string }> };
  expect(look.stills).toHaveLength(FRAME_TIMES.length);
  const lookIds = look.stills.map((s) => frameIdOf(lib, lib.readPng(s.path)));
  // The clip from its third frame on (the trim), at 30 fps: the source frames it puts there.
  expect(lookIds, "fin look's frame ids").toEqual(FRAME_TIMES.map(sourceFrame));
  const drawn: Record<string, Picture> = {};
  for (const [i, t] of FRAME_TIMES.entries()) {
    const d = await page.evaluate((at) => window.__harness.clientPath.drawAt(at), t);
    expect(d.mode).toBe("engine");
    expect(["compositor", "serverFrames"]).toContain(d.provider);
    expect(d.drawnAfter, `the presented-frame counter at ${t}`).toBeGreaterThan(d.drawnBefore);
    expect(d.shown, `the frame shown at ${t}`).toMatchObject({ time: t });
    expect(d.shown?.stale ?? false).toBe(false);
    const p = pictureOf(d.picture);
    expect([p.width, p.height]).toEqual([width, height]);
    expect(uniform(p), `the canvas at ${t} is not one colour`).toBe(false);
    expect(Buffer.from(p.rgba).equals(Buffer.from(clear.rgba)), `the canvas at ${t} is not the clear one`).toBe(false);
    expect(frameIdOf(lib, p), `the frame id drawn at ${t}`).toBe(lookIds[i]);
    drawn[t] = p;
  }
  // The edit reached the picture: before the trim the same time showed two frames earlier.
  const before = pictureOf(ctx.before!.picture);
  expect(ctx.before!.drawnAfter).toBeGreaterThan(ctx.before!.drawnBefore);
  expect(frameIdOf(lib, before), `the frame id drawn at ${TRIMMED} before the trim`).toBe(lookIds[FRAME_TIMES.indexOf(TRIMMED)]! - TRIM.frames);
  expect(Buffer.from(before.rgba).equals(Buffer.from(drawn[TRIMMED]!.rgba)), `the picture at ${TRIMMED} changed with the trim`).toBe(false);
  test.info().annotations.push({ type: "drawn frame", description: JSON.stringify({ provider: ctx.before!.provider, canvas: [width, height], ids: lookIds }) });
  // The player stays mounted for the pending step, which unmounts it.
  ctx.drawnTrimmed = drawn[TRIMMED]!;
}

// The presence step's scripted agent: the server runs the test-hooks fin-node (`fixtures.ts`).
test.use({ fakeAgent: true });

test.describe("client path", () => {
  test("client_path_stage1", async ({ opened, harness, shell }) => {
    const pageErrors: string[] = [];
    opened.page.on("pageerror", (e) => pageErrors.push(String(e)));
    const ctx: Ctx = { harness, opened, shell };
    const ran: string[] = [];
    for (const name of STEPS) {
      const step = STEP[name];
      await test.step(name, async () => {
        if (step === undefined) throw new Error(`gate-steps.json names "${name}", which this spec does not implement`);
        await step(ctx);
        ran.push(name);
      });
    }
    // Every step of the gate list ran, in its order, and nothing in the page failed on the way.
    expect(ran).toEqual(STEPS);
    expect(Object.keys(STEP).sort()).toEqual([...STEPS].sort());
    expect(pageErrors).toEqual([]);
  });
});
