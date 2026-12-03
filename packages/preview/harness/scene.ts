// Spec §14's playback scene for the harness (#860, `specs/scene.spec.ts`): a 1080p timeline (30 fps, or
// 60 for the reference column's 60 fps row, #810) of
// a 1080p clip read from its `1080` proxy, a second instance of it at half opacity over it, a
// PNG, a checked SVG, a dotLottie graphic, and measured captions, built by `fin` alone against
// the run's server. Every fixture is generated: the clip by `fin-codecs`' `make_fixture` (an AV1
// pattern with a stereo tone), the PNG by fin-node's test-hooks fixture writer, the SVG and
// the dotLottie here (a spinning rounded rectangle: shapes only, so no font is asked for; the
// fixtures' sample template has no layers and names two unpinned families), and the captions' face by `fin-testfonts` (`latinBold`, `TestLatin`
// 700), added as a font asset and pinned from it, so `fonts.url` serves it with no catalog and
// no network. Built once per server.
import { execFileSync } from "node:child_process";
import { crc32 } from "node:zlib";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import type { RunningHarness } from "./fixtures.ts";
import { e2e } from "./reel.ts";

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
export const SCENE_SECONDS = 10;
/** The scene's frame rates: 30, and the reference column's 60 (#810). */
export type SceneFps = 30 | 60;

/** The badge: a gradient, a stroked shape and text-free paths (an SVG the check passes). */
const BADGE_SVG = `<svg xmlns="http://www.w3.org/2000/svg" width="480" height="240" viewBox="0 0 480 240">
<defs><linearGradient id="g" x1="0" y1="0" x2="1" y2="1"><stop offset="0" stop-color="#ff7a00"/><stop offset="1" stop-color="#7a00ff"/></linearGradient></defs>
<rect x="8" y="8" width="464" height="224" rx="40" fill="url(#g)" stroke="#ffffff" stroke-width="8"/>
<circle cx="120" cy="120" r="64" fill="#ffffff" fill-opacity="0.85"/>
<path d="M220 80 L420 80 L420 104 L220 104 Z M220 136 L380 136 L380 160 L220 160 Z" fill="#ffffff"/>
</svg>
`;

/** The graphic: a 640×360 Lottie, 3 s at 30 fps, one shape layer turning once. */
const SPINNER = {
  v: "5.7.0", fr: 30, ip: 0, op: 90, w: 640, h: 360, layers: [{
    ty: 4, ind: 1, ip: 0, op: 90, st: 0,
    ks: { o: { a: 0, k: 100 }, r: { a: 1, k: [{ t: 0, s: [0], o: { x: [0.5], y: [0.5] }, i: { x: [0.5], y: [0.5] } }, { t: 90, s: [360] }] }, p: { a: 0, k: [320, 180, 0] }, a: { a: 0, k: [0, 0, 0] }, s: { a: 0, k: [100, 100, 100] } },
    shapes: [{ ty: "gr", it: [
      { ty: "rc", p: { a: 0, k: [0, 0] }, s: { a: 0, k: [240, 140] }, r: { a: 0, k: 28 } },
      { ty: "fl", c: { a: 0, k: [0.1, 0.7, 0.9, 1] }, o: { a: 0, k: 100 } },
      { ty: "tr", p: { a: 0, k: [0, 0] }, a: { a: 0, k: [0, 0] }, s: { a: 0, k: [100, 100] }, r: { a: 0, k: 0 }, o: { a: 0, k: 100 } },
    ] }],
  }],
};

/** A stored (uncompressed) zip of `members`, fixed timestamps: the dotLottie container. */
function storedZip(members: Array<[string, string]>): Buffer {
  const local: Buffer[] = [];
  const central: Buffer[] = [];
  let offset = 0;
  for (const [name, text] of members) {
    const body = Buffer.from(text);
    const n = Buffer.from(name);
    const crc = crc32(body);
    const head = Buffer.alloc(30);
    head.writeUInt32LE(0x04034b50, 0);
    head.writeUInt16LE(20, 4);
    head.writeUInt32LE(crc, 14);
    head.writeUInt32LE(body.length, 18);
    head.writeUInt32LE(body.length, 22);
    head.writeUInt16LE(n.length, 26);
    head.writeUInt16LE(0x21, 12); // 1980-01-01
    const dir = Buffer.alloc(46);
    dir.writeUInt32LE(0x02014b50, 0);
    dir.writeUInt16LE(20, 4);
    dir.writeUInt16LE(20, 6);
    dir.writeUInt16LE(0x21, 14);
    dir.writeUInt32LE(crc, 16);
    dir.writeUInt32LE(body.length, 20);
    dir.writeUInt32LE(body.length, 24);
    dir.writeUInt16LE(n.length, 28);
    dir.writeUInt32LE(offset, 42);
    local.push(head, n, body);
    central.push(dir, n);
    offset += head.length + n.length + body.length;
  }
  const cd = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(members.length, 8);
  end.writeUInt16LE(members.length, 10);
  end.writeUInt32LE(cd.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...local, cd, end]);
}

/** Ten seconds of caption words, one every 0.4 s. */
const WORDS = Array.from({ length: SCENE_SECONDS * 2.5 }, (_, i) => ({ text: ["Morning", "light", "on", "the", "water"][i % 5]!, start: `${(i * 2) / 5}`, end: `${(i * 2 + 2) / 5}` }));

export interface Scene {
  fps: SceneFps;
  projectId: string;
  timeline: string;
  dir: string;
  /** The items that must be drawn: the two clips, the PNG, the SVG, the graphic, the captions. */
  items: { clips: string[]; png: string; svg: string; graphic: string; captions: string[] };
}

const scenes = new Map<string, Promise<Scene>>();

/** The scene at `fps`, built once per server and rate. */
export function scene(h: RunningHarness, fps: SceneFps = 30): Promise<Scene> {
  const key = `${h.origin} ${fps}`;
  let s = scenes.get(key);
  if (s === undefined) scenes.set(key, (s = buildScene(h, fps)));
  return s;
}

/** The 1080p shot: `make_fixture` (AV1, 1920×1080, at `fps`) with a stereo tone. */
function writeShot(path: string, fps: SceneFps): void {
  const args = ["run", "-q", "--locked", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture", "--", path, "--frames", String(SCENE_SECONDS * fps), "--size", "1920x1080", "--rate", String(fps), "--audio"];
  execFileSync("cargo", args, { cwd: repo, stdio: ["ignore", "ignore", "inherit"], timeout: 900_000 });
}

/** A generated test font (`scripts/e2e/fixture.mjs` `testFont`), written in a child process (the test-hooks fin-node; `reel.ts` says why). */
function writeTestFont(name: string, path: string): void {
  const fixture = new URL("../../../scripts/e2e/fixture.mjs", import.meta.url).href;
  const script = "const [m, name, path] = process.argv.slice(1); const fs = await import('node:fs'); fs.writeFileSync(path, await (await import(m)).testFont(name));";
  execFileSync(process.execPath, ["--input-type=module", "-e", script, fixture, name, path], { stdio: ["ignore", "ignore", "inherit"], timeout: 120_000 });
}

async function buildScene(h: RunningHarness, fps: SceneFps): Promise<Scene> {
  // No network: background font fetching off (the face is the project's own asset).
  const settingsPath = join(h.serverData, "settings.json");
  const settings = JSON.parse(readFileSync(settingsPath, "utf8")) as Record<string, unknown>;
  writeFileSync(settingsPath, JSON.stringify({ ...settings, fonts: { autoFetch: false } }));
  const { writeFixtureOf } = await e2e();
  const dir = join(h.projectRoot, fps === 30 ? "scene" : `scene-${fps}`);
  h.fin(["project", "create", dir, "--name", `Scene ${fps}`, "--rate", String(fps)], { cwd: h.projectRoot });
  const f = (args: string[]) => h.fin(args, { cwd: dir }) as Record<string, any>;
  const tracks = ["caption", "video", "video", "video", "video"].map((kind) => f(["track", "add", "--kind", kind]).bindings.$track as string);
  const [captionTrack, pip, pngTrack, svgTrack, lottieTrack] = tracks as [string, string, string, string, string];
  writeShot(join(dir, "shot.mp4"), fps);
  await writeFixtureOf("png", join(dir, "logo.png"));
  writeFileSync(join(dir, "spinner.lottie"), storedZip([["manifest.json", JSON.stringify({ version: "1.0", generator: "finisher harness", animations: [{ id: "main" }] })], ["animations/main.json", JSON.stringify(SPINNER)]]));
  writeFileSync(join(dir, "badge.svg"), BADGE_SVG);
  writeTestFont("latinBold", join(dir, "latin-bold.ttf"));
  const assets = ["shot.mp4", "logo.png", "spinner.lottie", "badge.svg", "latin-bold.ttf"].map((p) => f(["asset", "add", p]).bindings.$asset as string);
  const [shot, png, lottie, svg, font] = assets as [string, string, string, string, string];
  const dur = `${SCENE_SECONDS}s`;
  const clip1 = f(["clip", "insert", "--track", "t1", "--at", "0", "--asset", shot, "--dur", dur]).bindings.$clip as string;
  const clip2 = f(["clip", "insert", "--track", pip, "--at", "0", "--asset", shot, "--dur", dur]).bindings.$clip as string;
  f(["param", "set", clip2, "opacity", "0.5"]);
  f(["param", "set", clip2, "transform.scale", "0.5,0.5"]);
  const image = f(["image", "insert", "--track", pngTrack, "--at", "0", "--asset", png, "--dur", dur]).bindings.$image as string;
  f(["param", "set", image, "transform.position", "-700,-380"]);
  const badge = f(["image", "insert", "--track", svgTrack, "--at", "0", "--asset", svg, "--dur", dur]).bindings.$image as string;
  f(["param", "set", badge, "transform.position", "640,-360"]);
  const graphic = f(["graphic", "insert", "--track", lottieTrack, "--at", "0", "--template", lottie, "--dur", dur]).bindings.$graphic as string;
  // The captions' face: the generated font as a font asset, pinned from it; a style on it.
  f(["fonts", "pin", "--asset", font, "--weight", "700"]);
  const style = f(["style", "add", "--name", "Scene", "--from", "preset:bold", "--set", "text.family=TestLatin"]).bindings.$style as string;
  writeFileSync(join(dir, "words.json"), JSON.stringify(WORDS));
  const imported = f(["caption", "import", "--track", captionTrack, "--words", "words.json", "--style", style]);
  const { projects } = await h.call<{ projects: Array<{ projectId: string; dir?: string }> }>("project.list", {});
  const projectId = projects.find((p) => p.dir === dir)?.projectId;
  if (projectId === undefined) throw new Error(`project.list has no project at ${dir}`);
  const snap = await h.call<{ project: { timelines: Array<{ id: string }> } }>("snapshot.get", { projectId, branch: "main" });
  const tl = snap.project.timelines[0]!;
  const captions = Object.values((imported.bindings ?? {}) as Record<string, string>);
  if (captions.length === 0) throw new Error(`the caption import made no caption items: ${JSON.stringify(imported)}`);
  // The shot's proxies (the player reads `1080`; its Opus track is the `540`'s), made before playing.
  f(["media", "proxy", shot]);
  return { fps, projectId, timeline: tl.id, dir, items: { clips: [clip1, clip2], png: image, svg: badge, graphic, captions } };
}
