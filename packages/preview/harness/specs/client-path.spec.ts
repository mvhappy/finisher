// The headless client-path run, stage 1 (#317, arch D49): a browser page connects to the server
// over the wire `fin` speaks (`ws-client.ts`), opens a project by id, follows it (ops and patches),
// edits it, and checks what it holds against the server. The steps are `gate-steps.json`'s, in
// its order, each a `test.step`; the run fails unless every one of them ran. Nothing here skips:
// a step that cannot run where the spec runs fails. Stage 2 (Task 3) draws the frame.
import { readFileSync } from "node:fs";
import { relative, isAbsolute } from "node:path";
import { CLIENT_PROTOCOL } from "../../src/rpc/wire.ts";
import type {} from "../harness.ts";
import { expect, type Opened, type RunningHarness, test } from "../fixtures.ts";
import { CLIP, headOf, makeProxies, seedProject, type Seeded } from "../project.ts";

const STEPS = (JSON.parse(readFileSync(new URL("../gate-steps.json", import.meta.url), "utf8")) as Record<string, string[]>)["specs/client-path.spec.ts"]!;

/** Timeline times the frame step compares (all inside the edited clip). */
const FRAME_TIMES = ["0", "1/10", "1/5"];

interface Ctx {
  readonly harness: RunningHarness;
  readonly opened: Opened;
  projectId?: string;
  dir?: string;
  seeded?: Seeded;
  asset?: string;
  item?: string;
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
    const trimmed = await page.evaluate((item) => window.__harness.clientPath.commit([{ op: "item.trim", item, edge: "end", delta: "-1/15", mode: "ripple" }]), item);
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
    // The proxies the server's frames read (the route 6F names: `fin media proxy`).
    makeProxies(ctx.harness, ctx.dir!, ctx.asset!);
    const r = await cp(ctx).evaluate((times) => window.__harness.clientPath.frames(times), FRAME_TIMES);
    expect(r.serverRev).toBe(r.rev);
    expect(r.frames.map((f) => f.at)).toEqual(FRAME_TIMES);
    for (const f of r.frames) {
      expect(f.local, `the plan at ${f.at}`).toMatch(/^[0-9a-f]{64}$/);
      expect(f.local, `the plan at ${f.at}`).toBe(f.server);
    }
    // Three times, three plans: a comparison that ignored the time would not be one.
    expect(new Set(r.frames.map((f) => f.local)).size).toBe(FRAME_TIMES.length);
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

test.describe("client path", () => {
  test("client_path_stage1", async ({ opened, harness }) => {
    const pageErrors: string[] = [];
    opened.page.on("pageerror", (e) => pageErrors.push(String(e)));
    const ctx: Ctx = { harness, opened };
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
