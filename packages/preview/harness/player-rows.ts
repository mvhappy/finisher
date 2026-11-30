// The player rows' page side (6F Task 16, `specs/player.spec.ts`): the shipped player (`mount`,
// `mountFallback`) on a canvas of the page, over the wire client on a ticketed WebSocket. The page
// keeps what the player told it (frame events, notices) for the spec to read. Test tooling,
// never shipped.
import { mount, mountFallback } from "./mount.ts";
import type { Player, PlayerReport } from "./player.ts";
import { connect, type WireClient } from "./rpc/ws-client.ts";

export interface MountOptions {
  ws: string;
  projectId: string;
  timeline: string;
  /** The canvas's pixel size (the reel is vertical: 360 × 640). */
  width: number;
  height: number;
  /** Mount the no-WebGPU player directly. */
  fallback?: boolean;
  /** The providers to try (`PlayerOptions.providers`; default the player's). */
  providers?: Array<"compositor" | "serverFrames">;
}

export interface FrameSeen {
  time: string | null;
  frame: number;
  stale?: boolean;
  /** Drawn after its due time on the glass (6F Task 22). */
  late?: boolean;
  /** A playing draw's due time on the glass (the scheduler's `displayAtMs`, performance ms). */
  due?: number;
  /** A playing draw's rAF timestamp (performance ms). */
  raf?: number;
  /** A playing draw's hold (`Tick.holdUntilMs`, performance ms), on a platform whose canvas lags (spec 6 §30.7). */
  holdUntil?: number;
  provider?: string;
  shown?: string | null;
  /** `performance.now()` when the event came. */
  at: number;
}

export interface VideoState {
  src: string;
  currentTime: number;
  paused: boolean;
  display: string;
  canvasDisplay: string;
}

interface Live {
  client: WireClient;
  player: Player;
  canvas: HTMLCanvasElement;
  frames: FrameSeen[];
  notices: unknown[];
}

let live: Live | undefined;

const need = (): Live => {
  if (live === undefined) throw new Error("no player is mounted");
  return live;
};

async function mountPlayer(o: MountOptions): Promise<PlayerReport> {
  if (live !== undefined) throw new Error("a player is mounted already");
  const ticket = window.__finTicket;
  if (ticket === undefined) throw new Error("the spec exposes __finTicket");
  const client = connect({ url: o.ws, ticket: () => ticket() });
  const canvas = document.createElement("canvas");
  canvas.width = o.width;
  canvas.height = o.height;
  // Shown at half size, pinned to the top-left: inside the smallest window a shell opens.
  Object.assign(canvas.style, { position: "fixed", left: "0", top: "0", width: `${o.width / 2}px`, height: `${o.height / 2}px` });
  canvas.id = "player";
  document.body.append(canvas);
  const opts = { canvas, rpc: client, projectId: o.projectId, branch: "main", timeline: o.timeline, ...(o.providers === undefined ? {} : { providers: o.providers }) };
  const player = o.fallback === true ? await mountFallback(opts) : await mount(opts);
  const frames: FrameSeen[] = [];
  const notices: unknown[] = [];
  player.on("frame", (e) => frames.push({ ...(e as Omit<FrameSeen, "at">), at: performance.now() }));
  player.on("notice", (n) => notices.push(n));
  live = { client, player, canvas, frames, notices };
  return player.report();
}

/** Two rAFs: what the last draw put on the canvas has reached the compositor. */
const painted = (): Promise<void> => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r())));

async function seek(t: string, dragging = false): Promise<PlayerReport> {
  await need().player.seek(t, { dragging });
  await painted();
  return need().player.report();
}

/** Seeks `times` one after another without waiting (a drag), then waits for the last. */
async function drag(times: string[]): Promise<PlayerReport> {
  const p = need().player;
  const all = times.map((t) => p.seek(t, { dragging: true }));
  await Promise.all(all);
  await painted();
  return p.report();
}

function play(): void {
  need().player.play();
}

function pause(): PlayerReport {
  need().player.pause();
  return need().player.report();
}

/** Waits until the player's state is `state` (or `timeoutMs` passes); its report. */
async function until(state: PlayerReport["state"], timeoutMs: number): Promise<PlayerReport> {
  const deadline = performance.now() + timeoutMs;
  for (;;) {
    const r = need().player.report();
    if (r.state === state || performance.now() > deadline) return r;
    await new Promise((x) => setTimeout(x, 100));
  }
}

function seen(): { frames: FrameSeen[]; notices: unknown[]; report: PlayerReport } {
  const l = need();
  return { frames: [...l.frames], notices: [...l.notices], report: l.player.report() };
}

function video(): VideoState | null {
  const v = need().canvas.nextElementSibling as HTMLVideoElement | null;
  if (v === null || v.tagName !== "VIDEO") return null;
  return { src: v.currentSrc || v.src, currentTime: v.currentTime, paused: v.paused, display: v.style.display, canvasDisplay: need().canvas.style.display };
}

async function close(): Promise<void> {
  const l = live;
  live = undefined;
  if (l === undefined) return;
  await l.player.close();
  l.client.close();
  l.canvas.remove();
}

export const playerRows = { mount: mountPlayer, seek, drag, play, pause, until, seen, video, close };
export type PlayerRows = typeof playerRows;
