// The macOS half of the GPU shader cache (7C Task 21, #876; spec 7 §25.4): Finisher's own Metal
// shader archive, one file that is both a Metal library of the compositor's stage functions and
// a binary archive of its pipelines (`fin_compositor::metal_archive`). `finisherd` records it by
// running the bundled `fin-workers media --metal-archive <file>` itself, unconfined and not as a
// job (`recordMetalArchive`): Metal builds an archive in the user's `com.apple.gpuarchiver`,
// found through `com.apple.bsd.dirhelper`, and the `worker` profile grants neither, which is the
// point. The recorder reads no input and takes no argument but the file, so only Finisher's own
// pipelines reach it. `finisherd` then checks the file (one regular file, never a link, Metal's
// archive header, size capped) and publishes it read-only like Mesa's databases. A media worker gets its path in `FIN_METAL_ARCHIVE` and a read grant on
// that file alone, so it needs none of the user's own Metal shader caches. Apple ships the Metal
// driver with the OS, and wgpu reports no driver strings for it, so the key also holds the
// macOS build: an archive warmed on another build is not handed out and is warmed again.
import { spawn } from "node:child_process";
import { constants, readFileSync } from "node:fs";
import { lstat, open, readdir } from "node:fs/promises";
import { setPriority } from "node:os";
import { join } from "node:path";
import { workersBinaryPath } from "@finisher/fin-node";
import { childEnv } from "../env.ts";
import { adapterPin } from "./caps.ts";

/** The archive's name in the warm job's `out/cache/` and in a generation. */
export const METAL_ARCHIVE = "metal.archive";
/** The variable naming the archive a media worker uses (`fin_compositor::metal_archive::ARCHIVE_ENV`). */
export const METAL_ARCHIVE_ENV = "FIN_METAL_ARCHIVE";
/** How long a recording may run (cold, the compositor's pipelines take seconds). */
export const METAL_RECORD_TIMEOUT_MS = 600_000;
/** What a recorder's output streams keep. */
const OUTPUT_CAP = 64 << 10;

/** Records the archive to `file` (a new file in an existing directory) on the GPU of `answer` (a `media.capabilities` answer); resolves to the recorder's answer (a `ShaderCacheResult`). */
export type MetalRecorder = (file: string, answer: unknown) => Promise<unknown>;

/**
 * `fin-workers media --metal-archive <file>`, unconfined, at background priority, with the
 * child allow-list's environment and the adapter a media worker would get (`FIN_GPU`, and
 * `FIN_GPU_ADAPTER` or the answer's pin); killed after [`METAL_RECORD_TIMEOUT_MS`] or when
 * `finisherd` exits (a `SIGKILL`ed server cannot; the next start sweeps what it recorded).
 */
export const recordMetalArchive: MetalRecorder = (file, answer) =>
  new Promise((resolve, reject) => {
    const env = childEnv();
    for (const k of ["FIN_GPU", "FIN_GPU_ADAPTER"]) {
      const v = process.env[k];
      if (v !== undefined) env[k] = v;
    }
    const pin = env.FIN_GPU_ADAPTER === undefined ? adapterPin(answer) : undefined;
    if (pin !== undefined) env.FIN_GPU_ADAPTER = pin;
    const child = spawn(workersBinaryPath(), ["media", "--metal-archive", file], { env, stdio: ["ignore", "pipe", "pipe"] });
    if (child.pid !== undefined) {
      try {
        setPriority(child.pid, 19);
      } catch {
        // Already gone, or not allowed: it runs at normal priority.
      }
    }
    let out = "";
    let err = "";
    child.stdout.on("data", (b: Buffer) => (out = (out + b.toString("utf8")).slice(0, OUTPUT_CAP)));
    child.stderr.on("data", (b: Buffer) => (err = (err + b.toString("utf8")).slice(-OUTPUT_CAP)));
    const kill = () => child.kill("SIGKILL");
    const timer = setTimeout(kill, METAL_RECORD_TIMEOUT_MS);
    // Killed when `finisherd` exits normally; one that outlives a killed server finds its staging
    // directory swept at the next start, so its archive is never published.
    process.once("exit", kill);
    const done = () => {
      clearTimeout(timer);
      process.off("exit", kill);
    };
    child.on("error", (e) => {
      done();
      reject(e);
    });
    child.on("close", (code, signal) => {
      done();
      if (code !== 0) return reject(new Error(`fin-workers --metal-archive ended ${code ?? signal}: ${err.trim().slice(-500)}`));
      try {
        resolve(JSON.parse(out) as unknown);
      } catch {
        reject(new Error("fin-workers --metal-archive printed no answer"));
      }
    });
  });
/** An archive's size cap (the compositor's ~50 pipelines make under 1 MiB on an M4). */
export const METAL_ARCHIVE_CAP = 64 << 20;
/** The first four bytes Metal writes to a serialised binary archive (macOS 27). */
const HEADER = Buffer.from([0xcb, 0xfe, 0xba, 0xbe]);

/** `ProductBuildVersion` of `/System/Library/CoreServices/SystemVersion.plist` (as `fin_media::frames::gpu::os_build`), `undefined` when it cannot be read. */
export function macosBuild(plist = "/System/Library/CoreServices/SystemVersion.plist"): string | undefined {
  try {
    const m = /<key>ProductBuildVersion<\/key>\s*<string>([^<]{1,32})<\/string>/.exec(readFileSync(plist, "utf8").slice(0, 64 << 10));
    return m?.[1];
  } catch {
    return undefined;
  }
}

/**
 * The archive the warm job left in `dir` (its `out/cache`): its path, `undefined` when there is
 * no `dir` or nothing in it, or `refuse`'s error for anything else (a link, another entry, a
 * file without Metal's header, over the cap).
 */
export async function foundMetalArchive(dir: string, refuse: (why: string, path: string) => unknown): Promise<string | undefined> {
  const top = await lstat(dir).catch(() => undefined);
  if (top === undefined) return undefined;
  if (!top.isDirectory()) throw refuse("not a directory", dir);
  const entries = await readdir(dir);
  if (entries.length === 0) return undefined;
  const other = entries.find((e) => e !== METAL_ARCHIVE);
  if (other !== undefined) throw refuse("an entry that is not the archive", join(dir, other));
  const path = join(dir, METAL_ARCHIVE);
  const h = await open(path, constants.O_RDONLY | constants.O_NOFOLLOW).catch(() => undefined);
  if (h === undefined) throw refuse("a link or a special file", path);
  try {
    const st = await h.stat();
    if (!st.isFile()) throw refuse("a link or a special file", path);
    if (st.size > METAL_ARCHIVE_CAP) throw refuse("over the size cap", path);
    const b = Buffer.alloc(HEADER.length);
    const { bytesRead } = await h.read(b, 0, b.length, 0);
    if (bytesRead !== HEADER.length || !b.equals(HEADER)) throw refuse("not a Metal archive", path);
  } finally {
    await h.close();
  }
  return path;
}
