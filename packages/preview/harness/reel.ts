// The e2e reel for the harness (6F Task 16's player rows, Task 21's sampling rows): steps 1–4 and
// 6 of `scripts/e2e/reel.mjs` (three clips of an A/V shot with linked audio, one at 3/2, a PNG
// overlay with eased opacity keyframes, a dotLottie graphic with a slot, a WAV music bed, Latin
// and Hebrew captions, a dissolve), its shot and music generated here as decodable media, built
// by `fin` alone against the run's server with font fetching off. Built once per server.
import type { RunningHarness } from "./fixtures.ts";
import { execFileSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

/** The e2e scenarios' id helpers: untyped `.mjs`. */
export interface E2eHelpers {
  /** A fixture of `kind` written by fin-node's `test-hooks` build (`writeFixtureOf` below). */
  writeFixtureOf(kind: string, path: string): Promise<void>;
  tagged(tag: string): (id: string) => string;
  tagOf(value: unknown): string;
}
const E2E: string = "../../../scripts/e2e/";
export async function e2e(): Promise<E2eHelpers> {
  const ids = await import(new URL(`${E2E}ids.mjs`, import.meta.url).href);
  return { ...ids, writeFixtureOf } as E2eHelpers;
}

/**
 * `scripts/e2e/fixture.mjs` `writeFixtureOf`, run in a child process. fin-node reads its binary
 * folder once per process, and the runner's process has usually loaded the production build by
 * now (every RPC of `fixtures.ts` `call` goes through fin-node's credential proof), so importing
 * the `test-hooks` build here would find it already loaded without its hooks.
 */
async function writeFixtureOf(kind: string, path: string): Promise<void> {
  const fixture = new URL(`${E2E}fixture.mjs`, import.meta.url).href;
  const script = "const [m, kind, path] = process.argv.slice(1); await (await import(m)).writeFixtureOf(kind, path);";
  execFileSync(process.execPath, ["--input-type=module", "-e", script, fixture, kind, path], { stdio: ["ignore", "ignore", "inherit"], timeout: 120_000 });
}

const repo = resolve(dirname(fileURLToPath(import.meta.url)), "../../..");
const WORDS = [
  { text: "Morning", start: "0", end: "0.6" },
  { text: "light", start: "0.6", end: "1.2" },
  { text: "on", start: "1.2", end: "1.5" },
  { text: "the", start: "1.5", end: "1.8" },
  { text: "water", start: "1.8", end: "2.6" },
  { text: "שלום", start: "2.8", end: "3.6" },
  { text: "עולם", start: "3.6", end: "4.4" },
  { text: "see", start: "4.6", end: "5.0" },
  { text: "you", start: "5.0", end: "5.4" },
  { text: "soon", start: "5.4", end: "6.2" },
];
/** The reel's golden frame times (`reel.mjs` `FRAME_TIMES`), as rationals. */
export const LOOK_TIMES = ["0", "1/2", "49/10", "49/5", "12", "20", "299/10"];
export const END_FRAME = 30 * 30 - 1;

export interface Reel {
  projectId: string;
  timeline: string;
  dir: string;
  shot: string;
  /** Codes `media.previewFrames` (the look pipeline) skips at the golden times: the ones expected. */
  expected: string[];
}

const reels = new Map<string, Promise<Reel>>();

/** The reel, built once per server. */
export function reel(h: RunningHarness): Promise<Reel> {
  let r = reels.get(h.origin);
  if (r === undefined) reels.set(h.origin, (r = buildReel(h)));
  return r;
}

/** The music bed: 16-bit mono 48 kHz, a 330 Hz tone (the reel's `wav:30` fixture holds no samples). */
function writeMusic(path: string, seconds: number): void {
  const rate = 48_000;
  const frames = seconds * rate;
  const data = Buffer.alloc(frames * 2);
  for (let i = 0; i < frames; i++) data.writeInt16LE(Math.round(0.3 * Math.sin((2 * Math.PI * 330 * i) / rate) * 32767), i * 2);
  const h = Buffer.alloc(44);
  h.write("RIFF", 0);
  h.writeUInt32LE(36 + data.length, 4);
  h.write("WAVEfmt ", 8);
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(1, 22);
  h.writeUInt32LE(rate, 24);
  h.writeUInt32LE(rate * 2, 28);
  h.writeUInt16LE(2, 32);
  h.writeUInt16LE(16, 34);
  h.write("data", 36);
  h.writeUInt32LE(data.length, 40);
  writeFileSync(path, Buffer.concat([h, data]));
}

/**
 * The shot: 15 s of a generated AV1 pattern clip with a stereo tone (`make_fixture --audio`), in
 * place of the reel's H.264 fixture, which no decoder on Linux reads (no proxy, no look frame).
 */
function writeShot(path: string): void {
  const args = ["run", "-q", "--locked", "--release", "-p", "fin-codecs", "--features", "testing", "--example", "make_fixture", "--", path, "--frames", "450", "--size", "320x180", "--rate", "30", "--audio"];
  execFileSync("cargo", args, { cwd: repo, stdio: ["ignore", "ignore", "inherit"], timeout: 900_000 });
}

async function buildReel(h: RunningHarness): Promise<Reel> {
  // No network: background font fetching off (the server re-reads its settings while it runs).
  const settingsPath = join(h.serverData, "settings.json");
  const settings = JSON.parse(readFileSync(settingsPath, "utf8")) as Record<string, unknown>;
  writeFileSync(settingsPath, JSON.stringify({ ...settings, fonts: { autoFetch: false } }));
  const { writeFixtureOf, tagged, tagOf } = await e2e();
  const dir = join(h.projectRoot, "reel");
  h.fin(["project", "create", dir, "--name", "Reel"], { cwd: h.projectRoot });
  const f = (args: string[]) => h.fin(args, { cwd: dir }) as Record<string, any>;
  const tracks = ["audio", "caption", "video"].map((kind) => f(["track", "add", "--kind", kind]).bindings.$track as string);
  const id = tagged(tagOf(tracks[0]));
  writeShot(join(dir, "shot.mp4"));
  await writeFixtureOf("png", join(dir, "logo.png"));
  await writeFixtureOf("dotlottie", join(dir, "title.lottie"));
  writeMusic(join(dir, "music.wav"), 30);
  for (const p of ["shot.mp4", "logo.png", "title.lottie", "music.wav"]) f(["asset", "add", p]);
  for (const a of [["--at", "0", "--dur", "10s"], ["--at", "end", "--in", "2s", "--dur", "6s"], ["--at", "end", "--in", "1s", "--dur", "14s"]]) f(["clip", "insert", "--track", "t1", "--asset", id("a1"), ...a]);
  f(["param", "set", id("c3"), "speed", "3/2"]);
  f(["param", "set", id("c4"), "speed", "3/2"]);
  f(["image", "insert", "--track", id("t5"), "--at", "1s", "--asset", id("a2"), "--dur", "5s"]);
  f(["graphic", "insert", "--track", id("t5"), "--at", "8s", "--template", id("a3"), "--slot", "title=Reel"]);
  f(["clip", "insert", "--track", id("t3"), "--at", "0", "--asset", id("a4"), "--dur", "30s"]);
  f(["param", "set", id("c7"), "audio.gain", "-6dB"]);
  writeFileSync(join(dir, "words.json"), JSON.stringify(WORDS));
  f(["caption", "import", "--track", id("t4"), "--words", "words.json", "--style", "preset:bold"]);
  f(["keyframe", "set", id("img1"), "opacity", "--at", "0", "0", "--interp", "easeOut"]);
  f(["keyframe", "set", id("img1"), "opacity", "--at", "4s", "1"]);
  f(["transition", "set", "--between", id("c1"), id("c3"), "--kind", "dissolve", "--dur", "1s"]);
  const { projects } = await h.call<{ projects: Array<{ projectId: string; dir?: string }> }>("project.list", {});
  const projectId = projects.find((p) => p.dir === dir)?.projectId;
  if (projectId === undefined) throw new Error(`project.list has no project at ${dir}`);
  const snap = await h.call<{ project: { timelines: Array<{ id: string }> } }>("snapshot.get", { projectId, branch: "main" });
  const timeline = snap.project.timelines[0]!.id;
  // The shot's audio and video (Opus in its 540 proxy) and the music's pcm48, made before playing.
  f(["media", "proxy", id("a1")]);
  await h.call("media.pcm", { projectId, asset: id("a4") });
  const look = await h.call<{ skipped?: Array<{ code: string }> }>("media.previewFrames", { projectId, timeline, branch: "main", at: LOOK_TIMES, maxSide: 640 });
  return { projectId, timeline, dir, shot: id("a1"), expected: [...new Set((look.skipped ?? []).map((s) => s.code))].sort() };
}
