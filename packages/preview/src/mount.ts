/**
 * The player in a page (6F Task 16; Decisions 5, 6, 23): `mount` builds the engine on a canvas
 * (the wasm session on this thread, the canvas and the providers in the render worker, the
 * worklet audio), `mountFallback` the no-WebGPU player (server-frames scrub on the canvas's 2D
 * context, the `540` proxy in a `<video>`). Both hand the pieces to `createPlayer` (`player.ts`).
 */
import type { Asset, Project } from "@finisher/core-types";
import { WorkletAudio } from "./audio/output.ts";
import { pageClock } from "./clock/page-clock.ts";
import { ServerFrames } from "./fallback/server-frames.ts";
import { VideoPlayback, videoBeside } from "./fallback/video-element.ts";
import { missingApis, unsupported } from "./notices.ts";
import { createPlayer, type Player, type PlayerOptions, type SessionLike, type TimelineInfo } from "./player.ts";
import type { AssetInfo } from "./compositor-provider.ts";
import { FontFiles, pinShas } from "./font-files.ts";
import { engineOrder } from "./provider.ts";
import { type AudioTarget, canvasSurface, RenderWorkerClient } from "./render-worker.ts";
import { CapUrls } from "./session/cap-urls.ts";
import { type FetchedFontsLike, type FontsTarget, SessionFonts } from "./session/fonts.ts";
import type { FinErrorLike } from "./session/rpc.ts";
import { PreviewSession } from "./session/snapshot.ts";

interface Glue {
  default(o: { module_or_path: URL }): Promise<unknown>;
  Session: { fromSnapshot(projectJson: string, rev: number, generationJson: string | undefined): SessionHandleOf };
  FetchedFonts: new () => FetchedFontsLike;
}
type SessionHandleOf = ReturnType<SessionLike["current"]> & FontsTarget & { readonly rev: number; readonly generation: string | undefined; apply(json: string): number; free(): void };

/** Not a literal: `dist/wasm/`'s glue, which the type check never sees. */
const WASM_GLUE: string = "./wasm/fin_wasm.js";

/**
 * The wasm session over `snapshot.get` and `ops.subscribe`. With `fonts`, every handle measures
 * captions with the project's pinned font files (`session/fonts.ts`, #860); the fallback, which
 * draws the server's frames, fetches none.
 */
async function session(o: PlayerOptions, onProject: (project: unknown) => void, fonts = true): Promise<SessionLike> {
  const g = (await import(new URL(WASM_GLUE, import.meta.url).href)) as Glue;
  await g.default({ module_or_path: new URL("./wasm/fin_wasm_bg.wasm", import.meta.url) });
  let s: PreviewSession<SessionHandleOf> | undefined;
  const measure = fonts ? new SessionFonts({ files: new FontFiles({ rpc: o.rpc, projectId: o.projectId, branch: o.branch }), fonts: new g.FetchedFonts(), changed: () => s?.changed() }) : undefined;
  s = PreviewSession.start({
    rpc: o.rpc,
    projectId: o.projectId,
    branch: o.branch,
    fromSnapshot: (p, rev, gen) => {
      const project = JSON.parse(p) as { fonts?: unknown };
      onProject(project);
      const h = g.Session.fromSnapshot(p, rev, gen);
      return measure === undefined ? h : measure.track(h, pinShas(project.fonts));
    },
  });
  const started = s;
  return {
    ready: started.ready,
    current: () => started.current(),
    on: (f) => started.on(f),
    // A closed session asks for no font file again (`SessionFonts.close`).
    close: async () => {
      measure?.close();
      await started.close();
    },
  } satisfies SessionLike;
}

/** Each asset's audio as the snapshot holds it (the feeder's routing, `sourcesFor`). */
function audioAssets(project: Project): AudioTarget["assets"] {
  const out: Record<string, { channels: number; video: boolean }> = {};
  for (const [id, a] of Object.entries(project.assets ?? {}) as Array<[string, Asset]>) if (a.audio !== undefined) out[id] = { channels: a.audio.channels, video: a.video !== undefined };
  return out;
}

/** What the compositor provider reads of the project at mount: each asset's kind, a video's display size, an SVG's size, the font pins. */
export function pictureContext(project: Project | undefined): { assets: Record<string, AssetInfo>; fontPins: string } {
  const assets: Record<string, AssetInfo> = {};
  for (const [id, a] of Object.entries(project?.assets ?? {}) as Array<[string, Asset]>) {
    const v = a.video;
    const turned = v?.rotation === 90 || v?.rotation === 270;
    const display = v === undefined ? undefined : (v.display ?? (turned ? { width: v.height, height: v.width } : { width: v.width, height: v.height }));
    const lottie = a.lottie;
    // An SVG's intrinsic size: its raster's effective scale (#860).
    const image = a.kind === "svg" ? a.image : undefined;
    assets[id] = {
      kind: a.kind,
      ...(display === undefined ? {} : { display: { width: display.width, height: display.height } }),
      ...(image === undefined ? {} : { size: { width: image.width, height: image.height } }),
      ...(lottie === undefined ? {} : { size: { width: lottie.width, height: lottie.height }, ...(lottie.fonts === undefined ? {} : { fontFamilies: [...lottie.fonts] }) }),
    };
  }
  return { assets, fontPins: JSON.stringify((project as { fonts?: unknown } | undefined)?.fonts ?? {}) };
}

/**
 * The engine on `o.canvas`: refuses with `PREVIEW_UNSUPPORTED {missing}` where an API it needs
 * is missing (the page then mounts the fallback). The canvas goes to the render worker.
 */
export async function mount(o: PlayerOptions): Promise<Player> {
  const missing = missingApis();
  if (missing.length > 0) throw unsupported(missing);
  let assets: AudioTarget["assets"] = {};
  let project: Project | undefined;
  const s = await session(o, (p) => {
    project = p as Project;
    assets = audioAssets(project);
  });
  try {
    await s.ready;
  } catch (e) {
    await s.close();
    throw e;
  }
  return mountEngine(o, s, () => assets, () => project);
}

/**
 * The engine on a session the caller made and keeps (the harness's client-path run, #317: the
 * player on the run's own `PreviewSession`); `project` gives the snapshot whose assets' audio the
 * feeder routes. Closing the player leaves the session open. Refuses as `mount` does.
 */
export async function mountOnSession(o: PlayerOptions, s: SessionLike, project: () => Project): Promise<Player> {
  const missing = missingApis();
  if (missing.length > 0) throw unsupported(missing);
  await s.ready;
  const kept: SessionLike = { ready: s.ready, current: () => s.current(), on: (f) => s.on(f), close: async () => undefined };
  return mountEngine(o, kept, () => audioAssets(project()), project);
}

/** The render worker, its providers and the worklet audio on `o.canvas`, over the ready session `s`. */
async function mountEngine(o: PlayerOptions, s: SessionLike, assets: () => AudioTarget["assets"], project: () => Project | undefined): Promise<Player> {
  const worker = new Worker(new URL("./render-worker.js", import.meta.url), { type: "module" });
  const client = new RenderWorkerClient(worker as never, o.rpc);
  let audio: WorkletAudio | undefined;
  let video: HTMLVideoElement | undefined;
  try {
    await client.canvas(o.canvas.transferControlToOffscreen());
    const names = await client.providers();
    const info = JSON.parse(s.current().timelineJson(o.timeline)) as TimelineInfo;
    const ctx = { projectId: o.projectId, branch: o.branch, timeline: o.timeline, fps: info.rate, end: info.end, ...pictureContext(project()), ...(o.gpuTiming === true ? { gpuTiming: true } : {}) };
    const engine = engineOrder(names, o.providers).map((n) => () => client.provider(n, ctx));
    audio = await WorkletAudio.open({ client, target: () => ({ projectId: o.projectId, branch: o.branch, assets: assets() }) });
    const el = (video = videoBeside(o.canvas));
    const caps = new CapUrls({ rpc: o.rpc, baseUrl: location.origin });
    let add: ((n: FinErrorLike) => void) | undefined;
    const notice = (n: FinErrorLike): void => add?.(n);
    client.onNotice = notice;
    let redraw: (() => void) | undefined;
    client.onChanged = () => redraw?.();
    audio.onNotice = notice;
    const out = audio;
    return await createPlayer({
      ...o,
      ...pageClock(),
      session: s,
      engine,
      audio: out,
      serverFrames: () => client.provider("serverFrames", ctx),
      video: () => new VideoPlayback({ video: el, canvas: o.canvas, rpc: o.rpc, caps, projectId: o.projectId, branch: o.branch, timeline: o.timeline, fps: info.rate, end: info.end, plan: (t) => s.current().frameJson(o.timeline, t), onNotice: notice }),
      connect: (a) => (add = a),
      invalidate: (f) => (redraw = f),
      onClose: () => {
        client.close();
        worker.terminate();
        el.remove();
      },
    });
  } catch (e) {
    video?.remove();
    audio?.close();
    client.close();
    worker.terminate();
    await s.close();
    throw e;
  }
}

/**
 * The no-WebGPU player (Decision 23): scrub frames from the server on `o.canvas` (its 2D
 * context, on this thread), playback of the `540` proxy in a `<video>` beside it, no compositing.
 * `reason` is the refusal that led here (`PREVIEW_UNSUPPORTED`), kept as the first notice.
 */
export async function mountFallback(o: PlayerOptions & { reason?: FinErrorLike }): Promise<Player> {
  const s = await session(o, () => undefined, false);
  let video: HTMLVideoElement | undefined;
  try {
    await s.ready;
    const info = JSON.parse(s.current().timelineJson(o.timeline)) as TimelineInfo;
    const caps = new CapUrls({ rpc: o.rpc, baseUrl: location.origin });
    const surface = canvasSurface(o.canvas as never);
    const el = (video = videoBeside(o.canvas));
    let add: ((n: FinErrorLike) => void) | undefined;
    const notice = (n: FinErrorLike): void => add?.(n);
    return await createPlayer({
      ...o,
      ...pageClock(),
      session: s,
      serverFrames: async () => new ServerFrames({ rpc: o.rpc, bytes: caps, projectId: o.projectId, branch: o.branch, timeline: o.timeline, fps: info.rate, end: info.end, surface, onNotice: notice }),
      video: () => new VideoPlayback({ video: el, canvas: o.canvas, rpc: o.rpc, caps, projectId: o.projectId, branch: o.branch, timeline: o.timeline, fps: info.rate, end: info.end, plan: (t) => s.current().frameJson(o.timeline, t), onNotice: notice }),
      notices: o.reason === undefined ? [] : [o.reason],
      connect: (a) => (add = a),
      onClose: () => el.remove(),
    });
  } catch (e) {
    video?.remove();
    await s.close();
    throw e;
  }
}
