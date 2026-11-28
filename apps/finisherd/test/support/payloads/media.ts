// Sample payloads of the `media.*` RPCs; the mapped type makes a missing one a type error here.
import { type FinRpcTag, P, W } from "./shared.ts";

export const MEDIA_PAYLOADS: { readonly [T in Extract<FinRpcTag, `media.${string}`>]: Record<string, unknown> } = {
  "media.look": { projectId: P, at: ["0"] },
  "media.capabilities": {},
  "media.cache.status": {},
  "media.cache.gc": {},
  "media.folder.map": { id: "01jf0000000000000000000007", root: "/nowhere/folder" },
  "media.probeDeep": { projectId: P, asset: "a1" },
  "media.proxy": { projectId: P, asset: "a1" },
  "media.proxy.status": { projectId: P, asset: "a1" },
  "media.thumbs": { projectId: P, asset: "a1", at: ["0"] },
  "media.frames": { projectId: P, asset: "a1", sample: { stride: { everyFrames: 1 } } },
  "media.previewFrames": { projectId: P, timeline: "tl1", at: ["0"] },
  "media.pcm": { projectId: P, asset: "a1" },
  "media.waveform": { projectId: P, asset: "a1" },
  "media.listen": { projectId: P },
  "media.render": { projectId: P, dryRun: true },
  "media.refresh": { projectId: P, branch: "main", asset: "a1", dryRun: true },
  "media.templates": {},
  "media.matte.encode": { ...W, source: "a1", branch: "main" },
  "media.svgVerdict": { projectId: P, asset: "a1" },
  "media.templateVerdict": { projectId: P, asset: "a1" },
  "media.url": { key: "0".repeat(64), file: "proxy.mp4" },
};
