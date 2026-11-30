// The run's folders and the `fin` the client-path run calls (#317), kept apart from the Playwright
// fixtures so the unit tests can check them without a browser.
import { mkdirSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

type Env = Record<string, string | undefined>;

export interface RunRoot {
  readonly root: string;
  readonly serverData: string;
  readonly projectRoot: string;
}

/** The longest Unix socket path in bytes, as finisherd's `maxSocketPathBytes` (`socket-path.ts`). */
const maxSocketPathBytes = (platform: NodeJS.Platform): number => (platform === "linux" ? 107 : 103);

/**
 * A fresh folder under `base` holding the server's only project root, and a server data folder
 * of its own under `shortBase` (the OS temp dir): the server's socket is
 * `<server data>/run/fin.sock`, which must fit `sun_path`, and a deep `FIN_PREVIEW_TARGET` would
 * not (#593: macOS allows 103 bytes). The paths are canonical (`realpath`), as the server
 * canonicalises a project's folder (`project-place.ts`): a temp dir behind a link (macOS `/var`
 * → `/private/var`, a Windows 8.3 short TEMP) would otherwise never compare equal to what the
 * server reports. The native realpath, as the server's (`fs/promises` `realpath`): only it
 * expands 8.3 names. The caller removes `root` and `serverData`; a throw here leaves neither.
 */
export function makeRunRoot(base: string, shortBase = tmpdir(), platform = process.platform): RunRoot {
  const serverData = realpathSync.native(mkdtempSync(join(shortBase, "fin-sd-")));
  let root: string | undefined;
  try {
    const socket = join(serverData, "run", "fin.sock");
    if (platform !== "win32" && Buffer.byteLength(socket) > maxSocketPathBytes(platform)) {
      throw new Error(`the server's socket ${socket} is ${Buffer.byteLength(socket)} bytes; this OS allows ${maxSocketPathBytes(platform)}: set TMPDIR to a shorter folder`);
    }
    root = realpathSync.native(mkdtempSync(join(base, "fin-harness-")));
    const projectRoot = join(root, "projects");
    mkdirSync(projectRoot);
    return { root, serverData, projectRoot };
  } catch (e) {
    failAfterRemoving(e, [serverData, root]);
  }
}

type Rm = (path: string, opts: { recursive: true; force: true; maxRetries: number; retryDelay: number }) => void;

/**
 * Removes the run's folders (#593). On Windows the server's workers and SQLite handles close a
 * moment after the server exits (a stopped server's files can stay locked briefly), and a remove then fails EPERM or EBUSY: Node's `rm` retries
 * those only when asked. Every folder is tried; the first failure is thrown after the rest.
 */
export function removeRunDirs(dirs: ReadonlyArray<string | undefined>, rm: Rm = rmSync): void {
  let failed: unknown;
  for (const d of dirs) {
    if (d === undefined) continue;
    try {
      rm(d, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
    } catch (e) {
      failed ??= e;
    }
  }
  if (failed !== undefined) throw failed;
}

/**
 * On an error path: removes `dirs` and throws `error`; if the removal fails too, both, the
 * original first (an `AggregateError` with its message), so the reason the run failed survives.
 */
export function failAfterRemoving(error: unknown, dirs: ReadonlyArray<string | undefined>, rm: Rm = rmSync): never {
  try {
    removeRunDirs(dirs, rm);
  } catch (cleanup) {
    throw new AggregateError([error, cleanup], String(error instanceof Error ? error.message : error));
  }
  throw error;
}

/** The command that builds the `fin` the run uses (`finBinary`): the profile CI builds too. */
export const FIN_BUILD = "cargo build --release -p fin";

/**
 * The `fin` that `FIN_BUILD` makes: the release profile of `CARGO_TARGET_DIR` (else the checkout's
 * `target/`) only, so a stale build of another profile or target dir is never picked.
 */
export function finBinary(repo: string, env: Env = process.env, platform = process.platform): string {
  return join(resolve(repo, env.CARGO_TARGET_DIR || "target"), "release", platform === "win32" ? "fin.exe" : "fin");
}

/**
 * A harness finisherd's environment: the caller's, the run's `extra`, the fin-node build it loads
 * (`FIN_NODE_BINARY_DIR`), and always `FIN_SECRETS=file`. In `auto` a server stores its data key in
 * the OS keychain (Windows' Credential Manager, the macOS Keychain) and nothing removes it when the
 * run's folders go; on Windows hundreds of runs filled the store until no entry could be added
 * (6F Task 25). The file store lives in the server data, which the run removes.
 */
export function serverEnv(env: Env, extra: Readonly<Record<string, string>> = {}, binaryDir?: string): Env {
  return { ...env, ...extra, ...(binaryDir === undefined ? {} : { FIN_NODE_BINARY_DIR: binaryDir }), FIN_SECRETS: "file" };
}

/** Variables `fin` reads that must not leak in from the caller (as `crates/fin/tests/support/mod.rs` `fin_cmd` clears them). */
const SCRUBBED = [
  "FIN_SERVER",
  "FIN_OFFLINE_SNAPSHOT",
  "FIN_TEST_COMMIT_GATE",
  "FIN_DEADLINE_S",
  "DO_NOT_TRACK",
  "FIN_DIAGNOSTICS",
  "FIN_SESSION",
  "FIN_CALL",
  "FIN_CALL_IDEM",
  "FIN_TEST_PANIC",
  "FIN_CREDENTIAL",
  "FIN_PROJECT_DIR",
  "FIN_TEST_AUTH_GATE",
  "FIN_TEST_ALIASES",
  "FIN_TEST_OUTPUT_FIXTURE",
] as const;

/** `fin`'s environment for this run's server: the caller's, scrubbed as the CLI tests do, every answer checked against its declared output. */
export function finEnv(serverData: string, env: Env = process.env): Env {
  const out: Env = { ...env, FIN_SERVER_DATA: serverData, FIN_SECRETS: "file", FIN_TEST_CHECK_OUTPUT: "1" };
  for (const name of SCRUBBED) delete out[name];
  return out;
}

/**
 * The flags that give WebGPU on a box with no GPU: the SwiftShader adapter of Task 2's findings.
 * A WebGPU canvas also needs Vulkan and ANGLE on SwiftShader there (6F Task 9, measured on the
 * pinned headless shell): without both, `getCurrentTexture()` on a WebGPU `OffscreenCanvas` throws
 * "A valid external Instance reference no longer exists" (and the device is lost); without
 * `--use-vulkan=swiftshader` the page never shows it (a screenshot or `drawImage` reads nothing).
 */
export function gpuArgs(platform: string = process.platform, env: Env = process.env): string[] {
  const args = ["--enable-unsafe-webgpu", "--autoplay-policy=no-user-gesture-required"];
  if (platform === "linux" || env.FIN_HARNESS_SWIFTSHADER === "1") args.push("--use-webgpu-adapter=swiftshader", "--enable-features=Vulkan", "--use-angle=swiftshader", "--use-vulkan=swiftshader");
  // macOS and Windows: the headless shell keeps its GPU off unless it is enabled (WebGPU falls
  // back to SwiftShader on macOS and has no adapter on Windows); with `--enable-gpu` the adapter is
  // the machine's own (Metal, 6F Task 24; D3D12, Task 25).
  else if (platform === "darwin") args.push("--enable-gpu");
  // Windows: the headless shell ships no dxcompiler.dll (Chrome and Electron do), so Dawn's D3D12
  // device fails to open (`DynamicLib.Open: dxcompiler.dll`) unless it compiles with the OS's FXC
  // (`D3DCompiler_47.dll`). Task 25.
  else if (platform === "win32") args.push("--enable-gpu", "--disable-dawn-features=use_dxc");
  return args;
}

/** What a harness finisherd is spawned as: the checkout's `main.ts` on the run's server data, serving `dist`, with `serverEnv`'s environment. */
export function serverLaunch(
  repo: string,
  o: { serverData: string; dist: string; binaryDir?: string | undefined; extra?: Readonly<Record<string, string>> | undefined },
  env: Env = process.env,
  node: string = process.execPath,
): { command: string; args: string[]; env: Env } {
  return { command: node, args: [join(repo, "apps/finisherd/src/main.ts"), "--server-data", o.serverData, "--preview-harness", o.dist], env: serverEnv(env, o.extra ?? {}, o.binaryDir) };
}
