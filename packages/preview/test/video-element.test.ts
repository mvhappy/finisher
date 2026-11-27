// 6F Task 16 review B3: the fallback's `<video>` playback (`fallback/video-element.ts`). A start
// or a cut still waiting on `media.proxy` must not land over a newer start.
import { describe, expect, it } from "vitest";
import { VideoPlayback } from "../src/fallback/video-element.ts";

function deferred() {
  let resolve!: () => void;
  const promise = new Promise<void>((r) => (resolve = r));
  return { promise, resolve };
}

class FakeVideo {
  src = "";
  currentTime = 0;
  playbackRate = 1;
  paused = true;
  loads = 0;
  readonly style = { display: "none" };
  async play(): Promise<void> {
    this.paused = false;
  }
  pause(): void {
    this.paused = true;
  }
  removeAttribute(name: string): void {
    if (name === "src") this.src = "";
  }
  load(): void {
    this.loads++;
  }
}

/** a1's clip before 3 s, a2's after; each clip's source time is the timeline time. */
const plan = (t: string): string => {
  const [n, d = "1"] = t.split("/");
  const asset = Number(n) / Number(d) < 3 ? "a1" : "a2";
  return JSON.stringify({ t, layers: [{ item: `c-${asset}`, kind: "clip", source: { asset, time: t } }] });
};

function playback(gates: Record<string, Promise<void>>, notices: unknown[] = [], video = new FakeVideo()) {
  const p = new VideoPlayback({
    video,
    rpc: {
      mediaProxy: async (q) => {
        await gates[q.asset];
        return { asset: q.asset, tier: "540", codec: "av1", key: `k-${q.asset}`, state: "ready" };
      },
    },
    caps: { url: async (t) => `/media/${"key" in t ? t.key : "?"}/proxy.mp4` },
    projectId: "p1",
    branch: "main",
    timeline: "tl1",
    fps: "30",
    end: "10",
    plan,
    now: () => 0,
    onNotice: (n) => void notices.push(n),
  });
  return { video, p };
}

describe("video element playback", () => {
  it("an_older_start_waiting_on_its_proxy_never_lands_over_a_newer_one", async () => {
    const slow = deferred();
    const { video, p } = playback({ a1: slow.promise, a2: Promise.resolve() });
    const older = p.start("1");
    p.stop();
    await p.start("5");
    expect([video.src, video.currentTime]).toEqual(["/media/k-a2/proxy.mp4", 5]);
    slow.resolve();
    await older;
    expect([video.src, video.currentTime, video.paused]).toEqual(["/media/k-a2/proxy.mp4", 5, false]);
    expect(p.tick(0).shown).toBe("c-a2");
  });

  it("close_unloads_without_loading_the_page", () => {
    const { video, p } = playback({});
    video.src = "/media/k-a1/proxy.mp4";
    p.close();
    expect(video.src).toBe("");
    expect(video.loads).toBe(1);
  });

  it("start_after_close_does_nothing", async () => {
    const { video, p } = playback({ a1: Promise.resolve() });
    p.close();
    await p.start("1");
    expect([video.src, video.paused, video.style.display]).toEqual(["", true, "none"]);
  });

  it("a_superseded_or_paused_play_is_no_notice", async () => {
    // The element's play() rejects with AbortError when a newer load or a pause interrupts it.
    class AbortingVideo extends FakeVideo {
      readonly pending: Array<(e: unknown) => void> = [];
      override play(): Promise<void> {
        return new Promise((_, no) => this.pending.push(no));
      }
    }
    const video = new AbortingVideo();
    const notices: unknown[] = [];
    const { p } = playback({ a1: Promise.resolve(), a2: Promise.resolve() }, notices, video);
    const first = p.start("1");
    await new Promise((r) => setTimeout(r, 0));
    const second = p.start("5");
    await new Promise((r) => setTimeout(r, 0));
    const abort = Object.assign(new Error("The play() request was interrupted by a new load request."), { name: "AbortError" });
    video.pending[0]!(abort);
    await first;
    p.stop();
    video.pending[1]!(abort);
    await second;
    expect(notices).toEqual([]);
  });
});
