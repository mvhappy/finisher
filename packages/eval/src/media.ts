// Generated media for a task's setup (plan 7H Task 11; sp6 §13.3: no media is committed). A setup
// line `["--generate", <kind>, <path>]` is the runner's, not `fin`'s: it writes a file into the
// project folder with fin-probe's fixture writers (fin-node's `test-hooks` build, the same one the
// `fake` harness runs on), and the setup lines after it import it with `fin asset add <path>`.
//
// Kinds (fin-probe `fixtures.rs`; deterministic, so every attempt sees the same bytes):
// - `mp4:<seconds>`: 320x180 H.264 at 30 fps with stereo 48 kHz AAC (the project rate);
// - `wav:<seconds>`: 48 kHz stereo 16-bit PCM;
// - `dotlottie`: the fixtures' sample template (1920x1080, 3 s, a `title` text slot);
// - `png`: a 64x48 image.
// The writer runs in a child process: fin-node reads `FIN_NODE_BINARY_DIR` once, at its first import,
// and the runner's own process may already hold the production build.
import { spawnSync } from "node:child_process";
import { existsSync } from "node:fs";
import { fileURLToPath, pathToFileURL } from "node:url";

/** The setup directive that generates a file. */
export const GENERATE = "--generate";

const FIN_NODE = pathToFileURL(fileURLToPath(new URL("../../fin-node/index.js", import.meta.url))).href;
const TEST_BINARY = fileURLToPath(new URL("../../fin-node/test/native/", import.meta.url));
const KIND = /^(?:(?:mp4|wav):(?:[1-9]\d?|1[0-1]\d|120)|dotlottie|png)$/;

const WRITER = `
const [mod, kind, path] = process.argv.slice(1);
const { testHooks } = await import(mod);
if (!testHooks) { process.stderr.write("fin-node's test-hooks build is missing (pnpm --filter @finisher/fin-node build:test)"); process.exit(3); }
if (kind.startsWith("mp4:")) testHooks.writeFixtureMp4(path, { seconds: Number(kind.slice(4)), fps: 30, audio: true, sampleRate: 48000 });
else testHooks.writeFixture(kind, path);
`;

/** Whether `kind` is one this directive writes (`mp4:` and `wav:` take 1 to 120 seconds). */
export const mediaKind = (kind: string): boolean => KIND.test(kind);

/** Writes generated media of `kind` to `path` (absolute); `Error` with the writer's message on failure. */
export function generateMedia(kind: string, path: string): void {
  if (!mediaKind(kind)) throw new Error(`no generated media kind ${JSON.stringify(kind)} (mp4:<s>, wav:<s>, dotlottie, png)`);
  const dir = process.env.FIN_NODE_BINARY_DIR ?? TEST_BINARY;
  if (!existsSync(dir)) throw new Error(`fin-node's test-hooks build is missing at ${dir} (pnpm --filter @finisher/fin-node build:test)`);
  const r = spawnSync(process.execPath, ["--input-type=module", "-e", WRITER, FIN_NODE, kind, path], { encoding: "utf8", env: { ...process.env, FIN_NODE_BINARY_DIR: dir }, timeout: 60_000 });
  if (r.status !== 0) throw new Error(`generating ${kind}: ${(r.stderr || r.error?.message || `exit ${r.status}`).trim().slice(0, 300)}`);
}
