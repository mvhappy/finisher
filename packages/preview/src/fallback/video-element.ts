/**
 * The fallback's playback (6F Decision 23; spec §12: "without WebGPU the client plays the `540`
 * proxy in a `<video>` element with no compositing"). At each time the element shows the
 * **topmost clip** of the frame plan, from its asset's `540` proxy (`media.proxy {tier: 540,
 * wait: false}`, naming no codec where the element plays H.264 and `av1` where it does not;
 * `proxy.mp4` through a capability URL), at the clip's source time and
 * speed; the timeline time is read back from the element's `currentTime`. A cut to another clip
 * (or asset) loads that one; where no clip is on screen the time runs on the wall clock with the
 * element hidden. The element plays the clip's own audio (the proxy's Opus track), unmixed.
 *
 * Everything else the plan holds is absent; the player reports it (`notices.ts`
 * `absentLayers`). A proxy that is not ready is `PROXY_UNAVAILABLE` (a notice), and that clip is
 * shown as a gap until it is.
 */
import type { CapTarget } from "../session/cap-urls.ts";
import type { FinErrorLike, MediaProxyParams, MediaProxyResult, MediaUrlParams, MediaUrlResult } from "../session/rpc.ts";
import { frameTime } from "./server-frames.ts";

export interface VideoElementLike {
  src: string;
  currentTime: number;
  playbackRate: number;
  readonly style: { display: string };
  play(): Promise<void>;
  pause(): void;
  removeAttribute(name: string): void;
  load(): void;
  /** `HTMLMediaElement.canPlayType`: whether the `540` proxy may be H.264 (else it is asked for as AV1). */
  canPlayType?(type: string): string;
}

/** The H.264 profile the proxies use, as the element is asked about it. */
const H264_MP4 = 'video/mp4; codecs="avc1.640028"';

export interface VideoPlaybackOptions {
  readonly video: VideoElementLike;
  /** Hidden while the element plays (the scrub surface). */
  readonly canvas?: { readonly style: { display: string } } | undefined;
  readonly rpc: { mediaProxy(p: MediaProxyParams): Promise<MediaProxyResult>; mediaUrl?(p: MediaUrlParams): Promise<MediaUrlResult> };
  readonly caps: { url(t: CapTarget): Promise<string> };
  readonly projectId: string;
  readonly branch: string;
  readonly timeline: string;
  readonly fps: string;
  readonly end: string;
  /** The frame plan's JSON at a time (`Session.frame`). */
  readonly plan: (t: string) => string;
  readonly now?: () => number;
  readonly onNotice?: (n: FinErrorLike) => void;
}

interface Segment {
  readonly item: string;
  readonly asset: string;
  /** Timeline and source seconds at its start, and source seconds per timeline second. */
  readonly t0: number;
  readonly s0: number;
  readonly rate: number;
}

interface PlanLayer {
  readonly item: string;
  readonly kind: string;
  readonly source?: { readonly asset: string; readonly time: string };
}

/** The element plays between these rates (Chromium's range); a clip faster or slower is clamped. */
const MIN_RATE = 1 / 16;
const MAX_RATE = 16;
/** A proxy still being made is asked for again at most this often. */
const RETRY_MS = 1_000;

const sec = (r: string): number => {
  const [n, d = "1"] = r.split("/");
  return Number(n) / Number(d);
};

export class VideoPlayback {
  readonly #o: VideoPlaybackOptions;
  readonly #now: () => number;
  readonly #urls = new Map<string, Promise<string | undefined>>();
  readonly #asked = new Map<string, number>();
  #seg: Segment | undefined;
  /** Wall-clock anchor while no clip is shown: timeline seconds at `#wallAt`. */
  #wallT = 0;
  #wallAt = 0;
  #t = 0;
  #playing = false;
  #entering = false;
  /** Bumped by every `#enter`, `stop` and `close`: an older `#enter` back from its awaits gives up. */
  #gen = 0;
  #closed = false;

  constructor(o: VideoPlaybackOptions) {
    this.#o = o;
    this.#now = o.now ?? (() => performance.now());
  }

  async start(t: string): Promise<void> {
    if (this.#closed) return;
    this.#playing = true;
    await this.#enter(sec(t));
  }

  /** The topmost clip of the plan at `t` with a source (the last one: plans are bottom first). */
  #topClip(t: number): { layer: PlanLayer; source: number; next: number } | undefined {
    const at = (x: number) => (JSON.parse(this.#o.plan(frameTime(Math.max(0, Math.floor(x * sec(this.#o.fps) + 1e-9)), this.#o.fps))) as { layers: PlanLayer[] }).layers;
    const layers = at(t);
    const top = [...layers].reverse().find((l) => l.kind === "clip" && l.source !== undefined);
    if (top === undefined) return undefined;
    const step = 1 / sec(this.#o.fps);
    const after = at(t + step).find((l) => l.item === top.item);
    const source = sec(top.source!.time);
    return { layer: top, source, next: after?.source === undefined ? source + step : sec(after.source.time) };
  }

  async #url(asset: string): Promise<string | undefined> {
    const asked = this.#asked.get(asset);
    if (asked !== undefined && this.#now() - asked < RETRY_MS) return this.#urls.get(asset);
    let u = this.#urls.get(asset);
    const known = u === undefined ? undefined : await u;
    if (known !== undefined) return known;
    this.#asked.set(asset, this.#now());
    u = (async () => {
      // Where the element plays H.264, the server's own proxy (H.264 where a hardware encoder made it,
      // 6F Task 24); else AV1, which every engine's element plays. On macOS every shell's element
      // plays H.264, Electron's open-codecs build included (VideoToolbox).
      const codec = (this.#o.video.canPlayType?.(H264_MP4) ?? "") === "" ? { codec: "av1" as const } : {};
      const p = await this.#o.rpc.mediaProxy({ projectId: this.#o.projectId, asset, branch: this.#o.branch, tier: "540", ...codec, wait: false });
      if (p.state !== "ready") {
        this.#o.onNotice?.({ code: "PROXY_UNAVAILABLE", message: `the 540 proxy of asset ${asset} is being made`, details: { asset, tier: "540", ...(p.job ? { job: p.job } : {}) } });
        return undefined;
      }
      return this.#o.caps.url({ key: p.key, file: "proxy.mp4" });
    })().catch((e: unknown) => {
      this.#o.onNotice?.(e as FinErrorLike);
      return undefined;
    });
    this.#urls.set(asset, u);
    return u;
  }

  /** Shows what is on screen at timeline second `t`, unless a newer start, cut or stop came first. */
  async #enter(t: number): Promise<void> {
    const gen = ++this.#gen;
    this.#entering = true;
    try {
      this.#t = t;
      const top = this.#topClip(t);
      const url = top === undefined ? undefined : await this.#url(top.layer.source!.asset);
      if (gen !== this.#gen || !this.#playing) return;
      const v = this.#o.video;
      if (top === undefined || url === undefined) {
        this.#seg = undefined;
        this.#wallT = t;
        this.#wallAt = this.#now();
        v.pause();
        v.style.display = "none";
        if (this.#o.canvas !== undefined) this.#o.canvas.style.display = "";
        return;
      }
      const rate = Math.min(MAX_RATE, Math.max(MIN_RATE, (top.next - top.source) * sec(this.#o.fps) || 1));
      this.#seg = { item: top.layer.item, asset: top.layer.source!.asset, t0: t, s0: top.source, rate };
      const abs = new URL(url, globalThis.location?.href ?? "http://localhost/").href;
      if (v.src !== abs && v.src !== url) v.src = url;
      v.currentTime = top.source;
      v.playbackRate = rate;
      v.style.display = "";
      if (this.#o.canvas !== undefined) this.#o.canvas.style.display = "none";
      // A play a newer load or a pause interrupted rejects with AbortError: no notice for it.
      await v.play().catch((e: unknown) => gen === this.#gen && this.#o.onNotice?.({ code: "MEDIA_FETCH_FAILED", message: `the <video> did not play: ${String((e as Error)?.message ?? e)}`, details: { what: "videoElement", asset: top.layer.source!.asset } }));
    } finally {
      if (gen === this.#gen) this.#entering = false;
    }
  }

  tick(nowMs: number): { time: string; shown: string | null; ended: boolean } {
    const end = sec(this.#o.end);
    if (this.#playing && !this.#entering) {
      const s = this.#seg;
      this.#t = s === undefined ? this.#wallT + (nowMs - this.#wallAt) / 1000 : s.t0 + (this.#o.video.currentTime - s.s0) / s.rate;
      if (this.#t < end) {
        const top = this.#topClip(this.#t);
        if (top?.layer.item !== s?.item || (s === undefined && top !== undefined && (this.#asked.get(top.layer.source!.asset) ?? -Infinity) + RETRY_MS <= nowMs)) void this.#enter(this.#t);
      }
    }
    const last = Math.max(0, Math.ceil(end * sec(this.#o.fps) - 1e-9) - 1);
    const frame = Math.min(last, Math.max(0, Math.floor(this.#t * sec(this.#o.fps) + 1e-9)));
    return { time: frameTime(frame, this.#o.fps), shown: this.#seg?.item ?? null, ended: this.#t >= end };
  }

  stop(): string {
    const at = this.tick(this.#now()).time;
    this.#gen++;
    this.#entering = false;
    this.#playing = false;
    this.#o.video.pause();
    this.#o.video.style.display = "none";
    if (this.#o.canvas !== undefined) this.#o.canvas.style.display = "";
    return at;
  }

  close(): void {
    this.#closed = true;
    this.#gen++;
    this.#playing = false;
    this.#o.video.pause();
    // Not `src = ""`: that makes the element load the page's own URL.
    this.#o.video.removeAttribute("src");
    this.#o.video.load();
  }
}

/** The fallback's `<video>`, hidden, after `canvas` and sized as it is shown. */
export function videoBeside(canvas: HTMLCanvasElement): HTMLVideoElement {
  const v = document.createElement("video");
  v.playsInline = true;
  v.style.display = "none";
  v.style.width = `${canvas.clientWidth || canvas.width}px`;
  v.style.height = `${canvas.clientHeight || canvas.height}px`;
  canvas.after(v);
  return v;
}
