// 6F Task 16: the provider seam (`provider.ts`) and the server-frames provider
// (`fallback/server-frames.ts`), against a fake RPC and a fake surface.
import { describe, expect, it } from "vitest";
import { chooseProvider, type DrawRequest, type LayerAvailability, PROVIDER_ORDER, skipsFor } from "../src/provider.ts";
import { frameTime, ServerFrames, type ServerFramesRpc, WAIT_MS } from "../src/fallback/server-frames.ts";
import type { CapTarget } from "../src/session/cap-urls.ts";
import { NoticeLog } from "../src/notices.ts";
import { finErr } from "./support/fake-rpc.ts";

const base = { blend: "normal", crop: { top: 0, left: 0, right: 0, bottom: 0 }, opacity: 1, local: "0", transform: {} };

/** The plan `fin look` was given in its own tests: a clip, an SVG image and a caption without layout. */
const PLAN = {
  t: "2",
  timeline: "tl1",
  resolution: { width: 1080, height: 1920 },
  layers: [
    { ...base, item: "c1", kind: "clip", track: "t1", source: { asset: "a1", time: "2" } },
    { ...base, item: "img1", kind: "image", track: "t5", source: { asset: "a5", time: "0" } },
    { ...base, item: "cap1", kind: "caption", track: "t4", caption: { layout: null, unmeasured: { reason: "fontMissing", keys: ["Inter|700|normal"] }, paint: {}, style: "bold", words: [] } },
    { ...base, item: "png1", kind: "image", track: "t5", source: { asset: "a2", time: "0" } },
  ],
};

const avail = (over: Partial<LayerAvailability> = {}): LayerAvailability => ({
  assetKind: (a) => ({ a1: "media", a2: "image", a5: "svg" })[a],
  proxy: () => "making",
  svgVerdict: () => undefined,
  lottieRaster: () => true,
  ...over,
});

describe("skips", () => {
  it("skips_match_look_codes", () => {
    const got = skipsFor(PLAN, avail());
    // The codes and details `fin look` gives these layers (fin-workers `svgs.rs` `unchecked`,
    // `captions_src.rs` `unmeasured`); the browser never reads an original, so a proxy that is
    // not ready is the reused `PROXY_UNAVAILABLE` (6F Global Constraints).
    expect(got).toEqual([
      { at: "2", item: "c1", kind: "clip", code: "PROXY_UNAVAILABLE", details: { asset: "a1", tier: "1080" } },
      { at: "2", item: "img1", kind: "image", code: "LAYER_UNAVAILABLE", details: { reason: "svgUnchecked", asset: "a5", why: "noVerdict", retryable: true } },
      { at: "2", item: "cap1", kind: "caption", code: "CAPTIONS_UNMEASURED", details: { reason: "fontMissing", keys: ["Inter|700|normal"], items: ["cap1"] } },
    ]);
    // A failed check of these bytes lists no passing verdict, which look reports retryably too
    // (`svgs.rs`: `noVerdict` is always retryable; only `otherBytes` is not).
    expect(skipsFor(PLAN, avail({ svgVerdict: () => "fail" })).find((x) => x.item === "img1")?.details).toEqual({ reason: "svgUnchecked", asset: "a5", why: "noVerdict", retryable: true });
    // Everything there: nothing is skipped; a passing verdict draws the SVG.
    expect(skipsFor(PLAN, avail({ proxy: () => "ready", svgVerdict: () => "pass" })).map((s) => s.code)).toEqual(["CAPTIONS_UNMEASURED"]);
  });

  it("nested_layers_and_lottie_rasters_are_reported", () => {
    const plan = {
      ...PLAN,
      layers: [{ ...base, item: "n1", kind: "nested", track: "t1", children: [{ ...base, item: "g1", kind: "graphic", track: "t9", graphic: { asset: "a3", time: "1" } }] }],
    };
    expect(skipsFor(plan, avail({ lottieRaster: () => false }))).toEqual([{ at: "2", item: "g1", kind: "graphic", code: "LAYER_UNAVAILABLE", details: { reason: "lottieUnmeasured", asset: "a3" } }]);
  });
});

describe("provider choice", () => {
  it("compositor_first_then_server_frames", () => {
    expect(PROVIDER_ORDER).toEqual(["compositor", "serverFrames"]);
    // Before Batch C the render worker has the server-frames provider only.
    expect(chooseProvider(["serverFrames"], new Set())).toBe("serverFrames");
    expect(chooseProvider(["serverFrames", "compositor"], new Set())).toBe("compositor");
    expect(chooseProvider(["serverFrames", "compositor"], new Set(["compositor"]))).toBe("serverFrames");
    expect(chooseProvider([], new Set())).toBeUndefined();
  });
});

// ---- The server-frames provider ----

interface Shown {
  bytes: string;
}

class FakeSurface {
  readonly shown: Shown[] = [];
  width = 640;
  height = 360;
  show(img: unknown): void {
    this.shown.push(img as Shown);
  }
}

type Answer = { frames: Array<{ at: string; key: string; file: string; width: number; height: number; plan: string }>; skipped?: unknown[] };

class FakeFramesRpc implements ServerFramesRpc {
  readonly calls: Array<{ at: string[]; maxSide?: number | undefined }> = [];
  /** Per call: an answer or an error, by the first time asked. */
  answer: (at: string[]) => Answer | Error | { code: string } = (at) => ({
    frames: at.map((t) => ({ at: t, key: `k-${t}`, file: `${t.replace("/", "_")}-640x360-abcdef01.webp`, width: 640, height: 360, plan: `p-${t}` })),
  });
  gate: Promise<void> | undefined;
  async mediaPreviewFrames(p: { at: readonly string[]; maxSide?: number | undefined }): Promise<unknown> {
    this.calls.push({ at: [...p.at], maxSide: p.maxSide });
    if (this.gate !== undefined) await this.gate;
    const a = this.answer([...p.at]);
    if (a instanceof Error || "code" in a) throw a;
    return { timeline: "tl1", rev: 3, ...a };
  }
}

function bytesOf(missing: Set<string> = new Set()) {
  const reads: CapTarget[] = [];
  return {
    reads,
    async readAll(t: CapTarget): Promise<Uint8Array> {
      reads.push(t);
      if ("file" in t && missing.has(t.file)) throw finErr("NOT_FOUND", { file: t.file });
      return new TextEncoder().encode("file" in t ? t.file : "?");
    },
  };
}

const decode = async (b: Uint8Array): Promise<Shown> => ({ bytes: new TextDecoder().decode(b) });

let seq = 0;
const req = (time: string, frame: number, over: Partial<DrawRequest> = {}): DrawRequest => ({ seq: ++seq, tick: seq, time, frame, planJson: "{}", dragging: false, playing: false, ...over });

function serverFrames(rpc: FakeFramesRpc, surface: FakeSurface, bytes = bytesOf(), notices: unknown[] = []) {
  return new ServerFrames({ rpc, bytes, projectId: "p1", branch: "main", timeline: "tl1", fps: "30", surface, decode, onNotice: (n) => notices.push(n) });
}

describe("server frames", () => {
  it("server_frames_scrub_last_good_kept", async () => {
    const rpc = new FakeFramesRpc();
    const surface = new FakeSurface();
    const notices: Array<{ code: string }> = [];
    const missing = new Set<string>();
    const p = serverFrames(rpc, surface, bytesOf(missing), notices);

    const first = await p.draw(req("1", 30));
    expect(first).toMatchObject({ time: "1", frame: 30, stale: false });
    expect(surface.shown.map((s) => s.bytes)).toEqual(["1-640x360-abcdef01.webp"]);
    expect(rpc.calls[0]).toEqual({ at: ["1"], maxSide: 640 });

    // A refused frame (the server's error): the last good frame stays up, reported stale, a notice.
    rpc.answer = () => finErr("MEDIA_BUSY");
    const refused = await p.draw(req("2", 60));
    expect(refused).toMatchObject({ time: "1", frame: 30, stale: true });
    expect(surface.shown).toHaveLength(1);
    expect(notices.map((n) => n.code)).toEqual(["MEDIA_BUSY"]);

    // A frame whose file is gone (NOT_FOUND through media.url): the same.
    rpc.answer = new FakeFramesRpc().answer;
    missing.add("3-640x360-abcdef01.webp");
    const gone = await p.draw(req("3", 90));
    expect(gone).toMatchObject({ time: "1", stale: true });
    expect(surface.shown).toHaveLength(1);

    // The next good frame replaces it.
    const next = await p.draw(req("4", 120));
    expect(next).toMatchObject({ time: "4", stale: false });
    expect(surface.shown.map((s) => s.bytes)).toEqual(["1-640x360-abcdef01.webp", "4-640x360-abcdef01.webp"]);
  });

  it("newer_seek_wins_older_never_drawn_after", async () => {
    const rpc = new FakeFramesRpc();
    const surface = new FakeSurface();
    const p = serverFrames(rpc, surface);
    let open!: () => void;
    rpc.gate = new Promise((r) => (open = r));
    const a = p.draw(req("1", 30, { dragging: true }));
    const b = p.draw(req("2", 60, { dragging: true }));
    const c = p.draw(req("3", 90, { dragging: true }));
    open();
    rpc.gate = undefined;
    const [ra, rb, rc] = await Promise.all([a, b, c]);
    // One call in flight at a time: `b` was superseded before it was asked, `c` is drawn last.
    expect(rpc.calls.map((x) => x.at[0])).toEqual(["1", "3"]);
    expect(rb).toMatchObject({ stale: true });
    expect(rc).toMatchObject({ time: "3", stale: false });
    expect(ra.seq).toBeLessThan(rc.seq);
    expect(surface.shown.map((s) => s.bytes).at(-1)).toBe("3-640x360-abcdef01.webp");
  });

  it("playing_asks_frames_ahead_and_reuses_them", async () => {
    const rpc = new FakeFramesRpc();
    const surface = new FakeSurface();
    const p = serverFrames(rpc, surface);
    expect(await p.draw(req("1", 30, { playing: true }))).toMatchObject({ time: "1", stale: false });
    // Eight consecutive frames from the frame on (6F Task 24: every frame, not every 4th) ...
    expect(rpc.calls[0]!.at).toEqual(["1", "31/30", "16/15", "11/10", "17/15", "7/6", "6/5", "37/30"]);
    // ... and the next eight asked at once, so a batch stays ahead of the playhead.
    await new Promise((r) => setTimeout(r, 0));
    expect(rpc.calls[1]!.at).toEqual(["19/15", "13/10", "4/3", "41/30", "7/5", "43/30", "22/15", "3/2"]);
    const later = await p.draw(req("7/6", 35, { playing: true }));
    expect(later).toMatchObject({ time: "7/6", stale: false });
    expect(rpc.calls).toHaveLength(2);
    // Past what is held, its batch in flight and slow: after the bounded wait, the latest held
    // frame before it is shown (stale), never a wait on the server.
    let open!: () => void;
    rpc.gate = new Promise((r) => (open = r));
    const t0 = performance.now();
    const past = await p.draw(req("5/3", 50, { playing: true }));
    expect(past).toMatchObject({ frame: 45, stale: true });
    // (A guard against a wait on the gated server, generous for a loaded host.)
    expect(performance.now() - t0).toBeLessThan(WAIT_MS + 2000);
    expect(rpc.calls.at(-1)!.at[0]).toBe("5/3");
    open();
    rpc.gate = undefined;
    await new Promise((r) => setTimeout(r, 0));
    // Once it lands it is held: drawn at once.
    expect(await p.draw(req("5/3", 50, { playing: true }))).toMatchObject({ time: "5/3", stale: false });
  });

  it("a_playing_draw_with_nothing_of_its_state_held_asks_its_batch_once", async () => {
    // A seek in state 1, then a playing draw in state 2 (an edit) with the server slow: nothing of
    // state 2 is held to stand in, so the draw waits for its batch, and that batch is asked once.
    const rpc = new FakeFramesRpc();
    const p = serverFrames(rpc, new FakeSurface());
    await p.draw(req("0", 0, { state: 1 }));
    let open!: () => void;
    rpc.gate = new Promise((r) => (open = r));
    const d = p.draw(req("1/3", 10, { playing: true, state: 2 }));
    await new Promise((r) => setTimeout(r, WAIT_MS * 3));
    open();
    rpc.gate = undefined;
    expect(await d).toMatchObject({ time: "1/3", frame: 10, stale: false });
    // The seek's call, the draw's batch (frames 10–17) once, then the refill ahead of it (18–25).
    expect(rpc.calls.map((c) => c.at[0])).toEqual(["0", "1/3", "3/5"]);
  });

  it("closing_while_a_playing_draw_waits_answers_it_stale", async () => {
    const rpc = new FakeFramesRpc();
    const p = serverFrames(rpc, new FakeSurface());
    rpc.gate = new Promise(() => undefined); // never answers
    const d = p.draw(req("1/3", 10, { playing: true, state: 1 }));
    await new Promise((r) => setTimeout(r, WAIT_MS * 2));
    p.close();
    expect(await d).toMatchObject({ stale: true });
  });

  it("an_evicted_image_is_closed_only_after_its_show", async () => {
    // Every decode waits until the test lets it go; each image records when it was closed.
    const gates = new Map<string, () => void>();
    let gated = false;
    const images: Array<{ file: string; closed: boolean; close(): void }> = [];
    const decode = async (b: Uint8Array) => {
      const file = new TextDecoder().decode(b);
      if (gated) await new Promise<void>((r) => gates.set(file, r));
      const img = { file, closed: false, close: () => void (img.closed = true) };
      images.push(img);
      return img;
    };
    const shown: Array<{ file: string; closedAtShow: boolean }> = [];
    const surface = { width: 640, height: 360, show: (img: unknown) => void shown.push({ file: (img as { file: string }).file, closedAtShow: (img as { closed: boolean }).closed }) };
    const p = new ServerFrames({ rpc: new FakeFramesRpc(), bytes: bytesOf(), projectId: "p1", branch: "main", timeline: "tl1", fps: "30", surface, decode });
    // Frames 1–64 answered (eight batches of eight consecutive frames), drawn at odd frames only,
    // so none of the frames below is decoded yet.
    for (let k = 1; k < 64; k += 8) await p.draw(req(frameTime(k, "30"), k, { playing: true }));
    await new Promise((r) => setTimeout(r, 0));
    gated = true;
    // Frame 4's show waits on its decode while thirteen more shows push it out of the kept images.
    const held = p.draw(req("2/15", 4, { playing: true }));
    const rest = [8, 12, 16, 20, 24, 36, 40, 44, 48, 52, 56, 60].map((k) => p.draw(req(frameTime(k, "30"), k, { playing: true })));
    await new Promise((r) => setTimeout(r, 0));
    const file4 = [...gates.keys()].find((f) => f.startsWith("2_15-"))!;
    gates.get(file4)!();
    expect(await held).toMatchObject({ frame: 4, stale: false });
    expect(shown.at(-1)).toEqual({ file: file4, closedAtShow: false });
    gated = false;
    for (const [f, go] of gates) if (f !== file4) go();
    await Promise.all(rest);
    await new Promise((r) => setTimeout(r, 0));
    // Evicted, it is closed once its show is done.
    expect(images.find((i) => i.file === file4)?.closed).toBe(true);
  });

  it("a_new_plan_at_a_time_asks_again", async () => {
    // An edit changes the plan at a time already answered: the frame held for it is the old state's.
    const rpc = new FakeFramesRpc();
    const surface = new FakeSurface();
    const p = serverFrames(rpc, surface);
    const base = rpc.answer;
    const edited = (at: string[]): Answer => {
      const a = base(at) as Answer;
      return { frames: a.frames.map((f) => ({ ...f, file: `edited-${f.file}` })) };
    };
    await p.draw(req("1", 30, { planJson: "before@1" }));
    await p.draw(req("2", 60, { planJson: "before@2" }));
    expect(await p.draw(req("1", 30, { planJson: "before@1" }))).toMatchObject({ time: "1", stale: false });
    expect(rpc.calls).toHaveLength(2);
    rpc.answer = edited;
    expect(await p.draw(req("1", 30, { planJson: "after@1" }))).toMatchObject({ time: "1", stale: false });
    expect(rpc.calls).toHaveLength(3);
    expect(surface.shown.at(-1)?.bytes).toBe("edited-1-640x360-abcdef01.webp");
    // Every frame held from before the change is the old state's too: asked again on its next draw.
    await p.draw(req("2", 60, { planJson: "after@2" }));
    expect(rpc.calls).toHaveLength(4);
    expect(surface.shown.at(-1)?.bytes).toBe("edited-2-640x360-abcdef01.webp");
  });

  it("an_ahead_frame_first_drawn_after_a_new_state_is_asked_again", async () => {
    // Frames asked ahead hold no plan of their own: the state they were asked in decides.
    const rpc = new FakeFramesRpc();
    const surface = new FakeSurface();
    const p = serverFrames(rpc, surface);
    await p.draw(req("1", 30, { playing: true, state: 1, planJson: "a@1" }));
    await new Promise((r) => setTimeout(r, 0));
    // The draw's batch and the next one ahead of it (frames 30–45).
    expect(rpc.calls).toHaveLength(2);
    // The same state: an ahead frame is shown without a call (also paused).
    await p.draw(req("17/15", 34, { state: 1, planJson: "a@17/15" }));
    expect(rpc.calls).toHaveLength(2);
    // A new state (an edit), a paused seek to another ahead frame: asked again.
    const d = await p.draw(req("19/15", 38, { state: 2, planJson: "b@19/15" }));
    expect(d).toMatchObject({ time: "19/15", stale: false });
    expect(rpc.calls).toHaveLength(3);
    expect(rpc.calls[2]!.at).toEqual(["19/15"]);
  });

  it("an_ask_in_flight_across_a_new_state_restores_nothing_stale", async () => {
    const rpc = new FakeFramesRpc();
    const p = serverFrames(rpc, new FakeSurface());
    await p.draw(req("1", 30, { state: 1, planJson: "a@1" }));
    // Frames ahead of 2 asked in state 1; while that call waits, the state changes (a draw at 1 with a new plan).
    let open!: () => void;
    rpc.gate = new Promise((r) => (open = r));
    const ahead = p.draw(req("2", 60, { playing: true, state: 1, planJson: "a@2" }));
    const after = p.draw(req("1", 30, { state: 2, planJson: "b@1" }));
    open();
    rpc.gate = undefined;
    await Promise.all([ahead, after]);
    const calls = rpc.calls.length;
    // 34/15 was asked ahead in state 1: drawn in state 2 it is asked again.
    await p.draw(req("34/15", 64, { state: 2, planJson: "b@34/15" }));
    expect(rpc.calls).toHaveLength(calls + 1);
    expect(rpc.calls.at(-1)!.at).toEqual(["34/15"]);
  });

  it("a_same_file_re_answer_is_not_decoded_again", async () => {
    // A new state whose picture at a time is the same file (an edit elsewhere): asked again, not decoded again.
    const rpc = new FakeFramesRpc();
    const surface = new FakeSurface();
    let decodes = 0;
    const counted = async (b: Uint8Array): Promise<Shown> => (decodes++, decode(b));
    const p = new ServerFrames({ rpc, bytes: bytesOf(), projectId: "p1", branch: "main", timeline: "tl1", fps: "30", surface, decode: counted });
    await p.draw(req("1", 30, { state: 1, planJson: "a@1" }));
    expect(decodes).toBe(1);
    expect(await p.draw(req("1", 30, { state: 2, planJson: "b@1" }))).toMatchObject({ time: "1", stale: false });
    expect(rpc.calls).toHaveLength(2);
    expect(decodes).toBe(1);
    expect(surface.shown.map((s) => s.bytes)).toEqual(["1-640x360-abcdef01.webp", "1-640x360-abcdef01.webp"]);
  });

  it("skipped_layers_of_the_drawn_time_are_reported", async () => {
    const rpc = new FakeFramesRpc();
    const base = rpc.answer;
    rpc.answer = (at) => ({ ...(base(at) as Answer), skipped: [{ at: "1", item: "cap1", kind: "caption", code: "CAPTIONS_UNMEASURED", details: { reason: "fontMissing", keys: [], items: ["cap1"] } }, { at: "2", item: "x", kind: "clip", code: "X", details: {} }] });
    const p = serverFrames(rpc, new FakeSurface());
    const d = await p.draw(req("1", 30));
    expect(d.skipped.map((s) => [s.item, s.code])).toEqual([["cap1", "CAPTIONS_UNMEASURED"]]);
  });
});

describe("notice log", () => {
  it("internal_errors_from_different_places_are_kept_apart", () => {
    const log = new NoticeLog();
    expect(log.add({ code: "INTERNAL", message: "a", details: { where: "player" } })).toBe(true);
    expect(log.add({ code: "INTERNAL", message: "b", details: { where: "renderWorker" } })).toBe(true);
    expect(log.add({ code: "INTERNAL", message: "c", details: { where: "player" } })).toBe(false);
    expect(log.list().map((n) => n.details.where)).toEqual(["player", "renderWorker"]);
  });
});
