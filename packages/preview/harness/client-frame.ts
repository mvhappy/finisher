// The client-path run's drawn frame (#317, arch D49, stage 2): the shipped player
// (`mountOnSession`) on the run's own `PreviewSession`, its canvas read back after each seek.
// `client-path.ts` hands it the run's client and session; the spec (`specs/client-path.spec.ts`)
// compares what it reads with `fin look`'s stills. Test tooling, never shipped.
//
// The readback: the player's canvas belongs to the render worker (`transferControlToOffscreen`),
// so the page draws the placeholder canvas, which shows the worker's last committed frame, onto a
// 2D canvas of its own and reads that. It needs no compositing of the page (Electron's hidden
// window composites nothing) and reads whatever the provider drew. The run offers the compositor
// only (#317), so that is its WebGPU context; were it to fall back to server frames, the specs'
// provider checks would fail the step.
import type { Project } from "@finisher/core-types";
import { mountOnSession } from "./mount.ts";
import type { Player, PlayerReport, SessionLike } from "./player.ts";
import type { PreviewRpc } from "./session/rpc.ts";

export interface FrameEvent {
  readonly time: string | null;
  readonly frame: number;
  readonly stale?: boolean;
  readonly provider?: string;
}

/** One readback of the player's canvas: RGBA, base64. */
export interface Readback {
  readonly width: number;
  readonly height: number;
  readonly rgba: string;
}

export interface DrawnReport {
  readonly at: string;
  /** The player's presented-frame counter (`report().frames.drawn`) before the seek and after it. */
  readonly drawnBefore: number;
  readonly drawnAfter: number;
  /** The player's last frame event after the seek. */
  readonly shown: FrameEvent | undefined;
  readonly provider: PlayerReport["provider"];
  readonly mode: PlayerReport["mode"];
  readonly picture: Readback;
  readonly notices: readonly unknown[];
}

export interface MountedReport {
  readonly provider: PlayerReport["provider"];
  readonly mode: PlayerReport["mode"];
  /** The canvas before any draw: the clear colour. */
  readonly clear: Readback;
}

/** What the run lends the player: its wire client and its session (closing the player keeps it). */
export interface RunParts {
  readonly rpc: PreviewRpc;
  readonly session: SessionLike;
  readonly projectId: string;
  readonly branch: string;
  readonly timeline: string;
  /** The project as the run last read it (the feeder's audio routing). */
  readonly project: () => Project;
}

interface Live {
  player: Player;
  canvas: HTMLCanvasElement;
  frames: FrameEvent[];
}

let live: Live | undefined;
const NEW_PICTURE_MS = 2_000;

const need = (): Live => {
  if (live === undefined) throw new Error("no player is mounted on the run's session");
  return live;
};

/** Two rAFs: what the worker drew has been committed to the placeholder canvas. */
const painted = (): Promise<void> => new Promise((r) => requestAnimationFrame(() => requestAnimationFrame(() => r())));

function readback(canvas: HTMLCanvasElement): Readback {
  const out = document.createElement("canvas");
  out.width = canvas.width;
  out.height = canvas.height;
  const g = out.getContext("2d", { willReadFrequently: true });
  if (g === null) throw new Error("no 2D context to read the player's canvas back with");
  g.drawImage(canvas, 0, 0);
  const px = g.getImageData(0, 0, out.width, out.height).data;
  let bin = "";
  for (let i = 0; i < px.length; i += 0x8000) bin += String.fromCharCode(...px.subarray(i, i + 0x8000));
  return { width: out.width, height: out.height, rgba: btoa(bin) };
}

/**
 * The canvas once the worker's draw has reached the placeholder: read back each rAF until it
 * differs from `baseline` (read just before the seek), at most `NEW_PICTURE_MS` (then the last
 * read, which the spec's assertions judge). A fixed wait is a load flake: a committed frame can
 * take longer.
 */
async function newPicture(l: Live, baseline: string): Promise<Readback> {
  const deadline = performance.now() + NEW_PICTURE_MS;
  let p: Readback;
  do {
    await painted();
    p = readback(l.canvas);
  } while (p.rgba === baseline && performance.now() < deadline);
  return p;
}

export async function mountOnRun(run: RunParts, size: { width: number; height: number }): Promise<MountedReport> {
  if (live !== undefined) throw new Error("a player is mounted on the run's session already");
  const canvas = document.createElement("canvas");
  canvas.width = size.width;
  canvas.height = size.height;
  // At its pixel size (one device pixel a canvas pixel at the page's scale 1).
  Object.assign(canvas.style, { position: "fixed", left: "0", top: "0", width: `${size.width}px`, height: `${size.height}px` });
  canvas.id = "client-path-player";
  document.body.append(canvas);
  // The compositor only (#317): the gate is the client drawing the frame itself. Server frames
  // would pass every check of the picture with nothing composited here, so they are not in the
  // engine list (the fallback stays wired; the specs check the provider).
  const opts = { canvas, rpc: run.rpc, projectId: run.projectId, branch: run.branch, timeline: run.timeline, providers: ["compositor"] as const };
  let player: Player;
  try {
    player = await mountOnSession(opts, run.session, run.project);
  } catch (e) {
    canvas.remove();
    throw e;
  }
  const frames: FrameEvent[] = [];
  player.on("frame", (e) => frames.push(e as FrameEvent));
  live = { player, canvas, frames };
  await painted();
  const r = player.report();
  return { provider: r.provider, mode: r.mode, clear: readback(canvas) };
}

export async function drawAt(t: string): Promise<DrawnReport> {
  const l = need();
  const drawnBefore = l.player.report().frames.drawn;
  // The baseline is what the canvas shows now: a background redraw since the last readback is not the seek's picture.
  const baseline = readback(l.canvas).rgba;
  await l.player.seek(t);
  const picture = await newPicture(l, baseline);
  const r = l.player.report();
  return { at: t, drawnBefore, drawnAfter: r.frames.drawn, shown: l.frames.at(-1), provider: r.provider, mode: r.mode, picture, notices: r.notices };
}

export async function unmount(): Promise<void> {
  const l = live;
  live = undefined;
  if (l === undefined) return;
  await l.player.close();
  l.canvas.remove();
}
