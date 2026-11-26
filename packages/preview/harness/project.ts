// The client-path run's fixture project (#317, arch D49), made by another writer than the page:
// over the server's socket as `fin` talks to it (`RunningHarness.call`). The page creates the
// project; this seeds it with a video track and a generated source clip in its folder, probed by
// the server (`asset.probe`), whose `asset.add` the page then commits itself. The clip is made at
// run time (`fin-codecs`' `make_fixture`, as the e2e scenarios and the server tests make theirs;
// nothing is committed). When 6F Task 13's fixture generator lands, this uses it instead.
import { execFileSync } from "node:child_process";
import { randomUUID } from "node:crypto";
import { mkdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { RunningHarness } from "./fixtures.ts";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");

/** The clip: 12 frames of 160×90 at 30 fps (2/5 s), AV1 in MP4. */
export const CLIP = { frames: 12, size: "160x90", rate: "30", duration: "2/5" } as const;

export interface Generation {
  readonly incarnation: string;
  readonly n: number;
}

export interface Seeded {
  /** The project's first timeline (every new project has one). */
  readonly timeline: string;
  /** The video track the fixture added to it. */
  readonly track: string;
  /** The clip's absolute path, inside the project's folder. */
  readonly clip: string;
  /** `asset.add` of the clip (no `id`): the server's probe, as `fin asset add` commits it. */
  readonly assetAdd: Record<string, unknown>;
}

interface Snapshot {
  readonly rev: number;
  readonly generation: Generation;
  readonly project: { readonly schemaVersion: number; readonly timelines: ReadonlyArray<{ readonly id: string }> };
}

/** `main`'s head as the server holds it. */
export async function headOf(h: RunningHarness, projectId: string): Promise<{ rev: number; generation: Generation }> {
  const s = await h.call<Snapshot>("snapshot.get", { projectId, branch: "main" });
  return { rev: s.rev, generation: s.generation };
}

/** Writes the clip to `out` (`make_fixture`, built by `cargo run` where no build is current). */
export function makeClip(out: string): void {
  mkdirSync(dirname(out), { recursive: true });
  const args = ["run", "-q", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture", "--", out];
  execFileSync("cargo", [...args, "--frames", String(CLIP.frames), "--size", CLIP.size, "--rate", CLIP.rate], { cwd: repo, stdio: ["ignore", "ignore", "inherit"], timeout: 900_000 });
}

/** Seeds the project the page created in `dir`: a video track and a probed clip for the page to add. */
export async function seedProject(h: RunningHarness, p: { projectId: string; dir: string }): Promise<Seeded> {
  const clip = join(p.dir, "media", "clip.mp4");
  makeClip(clip);
  const probe = await h.call<Record<string, unknown> & { kind: string; fingerprint: string }>("asset.probe", { projectId: p.projectId, path: clip });
  if (probe.kind !== "media" || probe.video === undefined) throw new Error(`the generated clip probed as ${JSON.stringify(probe)}`);
  const snap = await h.call<Snapshot>("snapshot.get", { projectId: p.projectId, branch: "main" });
  const timeline = snap.project.timelines[0]?.id;
  if (timeline === undefined) throw new Error("the new project has no timeline");
  const tx = { txId: randomUUID(), author: "harness-fixture", branch: "main", baseRev: snap.rev, schemaVersion: snap.project.schemaVersion, ops: [{ op: "track.add", id: "$v", timeline, kind: "video" }] };
  const committed = await h.call<{ bindings: Record<string, string> }>("tx.commit", { projectId: p.projectId, tx, generation: snap.generation });
  const track = committed.bindings.$v;
  if (track === undefined) throw new Error(`track.add bound no track: ${JSON.stringify(committed)}`);
  // What `fin asset add` commits of a probe (`Probed::into_asset_add`): the media's own fields only,
  // under the model's key names (below).
  // Schema 9 (arch D40): the file by the location the probe answered, and its whole-file hash.
  const assetAdd: Record<string, unknown> = { op: "asset.add", kind: probe.kind, location: probe.location, fingerprint: probe.fingerprint };
  for (const k of ["contentHash", "duration", "video", "audio"] as const) if (probe[k] !== undefined) assetAdd[k] = probe[k];
  // The answer names the record's keys as the wire does (#571): `video.displaySize` is the
  // model's `display`, renamed back as `fin` does (`probed.rs` `wire::video`, #784).
  if (isRecord(assetAdd.video) && "displaySize" in assetAdd.video) {
    const { displaySize, ...video } = assetAdd.video;
    assetAdd.video = { ...video, display: displaySize };
  }
  return { timeline, track, clip, assetAdd };
}

/** The 540 proxy of `asset` (`fin media proxy`, the route 6F names), waited for. */
export function makeProxies(h: RunningHarness, dir: string, asset: string): void {
  const r = h.fin(["media", "proxy", asset], { cwd: dir }) as { state?: string };
  if (r.state !== "ready") throw new Error(`fin media proxy ${asset} answered ${JSON.stringify(r)}`);
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === "object" && v !== null && !Array.isArray(v);
}
