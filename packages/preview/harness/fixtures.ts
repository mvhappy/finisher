// What every harness spec starts from (6F Task 20): `finisherd --preview-harness <dist>` on a
// loopback port with a throwaway server-data folder, a way to mint a WebSocket ticket for it, and
// the harness page open in the shell the project names (Chromium, Electron, Electron with the
// open-codecs ffmpeg). The server's project root is a folder of the run's own (`projectRoot`), so a
// project created without a folder (#318) never lands in the user's; `fin(args)` runs the freshly
// built `fin` against this server and `call` makes one RPC as `fin` does (the fixture project of
// `project.ts`, #317).
import { type ChildProcess, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { _electron, chromium, type ElectronApplication, expect, type Page, test as base } from "@playwright/test";
import { swappedElectron } from "../../../scripts/fetch-electron-ffmpeg.mjs";
import { agentSettings, fakeAgentScripts } from "./presence-agent.ts";
import { FIN_BUILD, failAfterRemoving, finBinary, finEnv, makeRunRoot, removeRunDirs } from "./run-env.ts";

export type Shell = "chromium" | "electron" | "electron-open-codecs";
export interface HarnessOptions {
  shell: Shell;
  /** The server runs the scripted agent (`StartOptions.fakeAgent`); the client-path spec's `presence` step needs it. */
  fakeAgent: boolean;
}

const here = dirname(fileURLToPath(import.meta.url));
const repo = resolve(here, "../../..");
/** The package's own build, served at `/harness/` unless a row names another folder. */
export const PACKAGE_DIST = resolve(here, "../dist");

export interface RunningHarness {
  readonly origin: string;
  readonly serverData: string;
  /** The server's only project root (`server.projectRoots`), in the run's folder; `serverData` is a short temp folder of its own (#593). Both go on stop. */
  readonly projectRoot: string;
  /** A one-time WebSocket ticket (`auth.ticket`) for the server of this run. */
  ticket(): Promise<string>;
  /** One RPC over the server's socket, as `fin` makes it; its value, or a throw with the error. */
  call<T = unknown>(tag: string, payload: unknown): Promise<T>;
  /** Runs the checkout's release `fin` (`finBinary`) against this server, its environment scrubbed (`finEnv`); its JSON answer, or a throw. */
  fin(args: readonly string[], opts?: { cwd?: string }): unknown;
}

/**
 * The flags that give WebGPU on a box with no GPU: the SwiftShader adapter of Task 2's findings.
 * A WebGPU canvas also needs Vulkan and ANGLE on SwiftShader there (6F Task 9, measured on the
 * pinned headless shell): without both, `getCurrentTexture()` on a WebGPU `OffscreenCanvas` throws
 * "A valid external Instance reference no longer exists" (and the device is lost); without
 * `--use-vulkan=swiftshader` the page never shows it (a screenshot or `drawImage` reads nothing).
 */
export function gpuArgs(platform = process.platform, env = process.env): string[] {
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

/** A Linux box with no display server (CI without xvfb) runs Electron on Ozone's headless platform; it must be a command-line flag, Chromium reads it before any script runs. */
export function displayArgs(platform = process.platform, env = process.env): string[] {
  if (platform !== "linux" || env.DISPLAY || env.WAYLAND_DISPLAY) return [];
  return ["--ozone-platform=headless", "--use-angle=swiftshader"];
}

/**
 * What a harness server is started with (#317, the skew rows): `dist`, the folder served at
 * `/harness/` (default the package's `dist/`); `binaryDir`, the fin-node build the server loads
 * (`FIN_NODE_BINARY_DIR`, with `fin-workers` beside it; default the package's own). Every other
 * variable is the runner's.
 */
export interface StartOptions {
  readonly dist?: string;
  readonly binaryDir?: string;
  /**
   * The scripted `fake` agent harness (#321, plan Task 9, `presence-agent.ts`): the test-hooks
   * fin-node (`pnpm --filter @finisher/fin-node build:test`, unless `binaryDir` names one),
   * `FIN_TEST_HOOKS=1`, its script in `FIN_TEST_FAKE_SCRIPTS`, and `fin` for its sessions.
   */
  readonly fakeAgent?: boolean;
}

/** The test-hooks fin-node build `build:test` makes. */
export const TEST_NATIVE_DIR = resolve(repo, "packages/fin-node/test/native");

export interface Started extends RunningHarness {
  stop(): Promise<void>;
}

export async function startHarness(o: StartOptions = {}): Promise<Started> {
  const dist = o.dist ?? PACKAGE_DIST;
  if (!existsSync(join(dist, "harness.js"))) throw new Error(`${dist}/harness.js is missing: run \`pnpm --filter @finisher/preview build\` (it builds the harness page too)`);
  if (!existsSync(join(dist, "wasm", "fin_wasm_bg.wasm"))) throw new Error(`${dist}/wasm is missing: run \`pnpm --filter @finisher/preview build\` (Task 3's wasm builds)`);
  const { root, serverData, projectRoot } = makeRunRoot(process.env.FIN_PREVIEW_TARGET ?? tmpdir());
  try {
    // The server's settings: its first (only) project root is the run's own folder.
    const fin = finBinary(repo);
    const agents = o.fakeAgent === true ? { agents: agentSettings(fin) } : {};
    writeFileSync(join(serverData, "settings.json"), JSON.stringify({ server: { projectRoots: [projectRoot] }, ...agents }));
    let env: Record<string, string> = {};
    let binaryDir = o.binaryDir;
    if (o.fakeAgent === true) {
      binaryDir ??= TEST_NATIVE_DIR;
      if (!existsSync(binaryDir)) throw new Error(`${binaryDir} is missing: run \`pnpm --filter @finisher/fin-node build:test\` (the presence step's scripted agent needs the test-hooks build)`);
      const scripts = join(root, "fake-scripts.json");
      writeFileSync(scripts, JSON.stringify(fakeAgentScripts(fin)));
      env = { FIN_TEST_HOOKS: "1", FIN_TEST_FAKE_SCRIPTS: scripts };
    }
    return await launchServer({ root, serverData, projectRoot, dist, binaryDir, env });
  } catch (e) {
    failAfterRemoving(e, [root, serverData]);
  }
}

/** `fin`'s answer: its one JSON document on stdout; a non-zero exit throws with what it said. */
function runFin(serverData: string, args: readonly string[], cwd: string): unknown {
  const exe = finBinary(repo);
  if (!existsSync(exe)) throw new Error(`${exe} is missing: build it with \`${FIN_BUILD}\` (the client-path run needs it)`);
  const r = spawnSync(exe, args, { cwd, env: finEnv(serverData), encoding: "utf8", timeout: 120_000 });
  if (r.error) throw r.error;
  if (r.status !== 0) throw new Error(`fin ${args.join(" ")} exited ${r.status}: ${r.stdout}${r.stderr}`);
  return JSON.parse(r.stdout);
}

interface Launch {
  readonly root: string;
  readonly serverData: string;
  readonly projectRoot: string;
  readonly dist: string;
  readonly binaryDir: string | undefined;
  /** Variables beside the runner's. */
  readonly env: Readonly<Record<string, string>>;
}

async function launchServer({ root, serverData, projectRoot, dist, binaryDir, env: extra }: Launch): Promise<Started> {
  if (binaryDir !== undefined && !existsSync(binaryDir)) throw new Error(`the fin-node build ${binaryDir} is missing`);
  const env = { ...process.env, ...extra, ...(binaryDir === undefined ? {} : { FIN_NODE_BINARY_DIR: binaryDir }) };
  const child: ChildProcess = spawn(process.execPath, [join(repo, "apps/finisherd/src/main.ts"), "--server-data", serverData, "--preview-harness", dist], { stdio: ["ignore", "pipe", "pipe"], env });
  let stderr = "";
  child.stderr?.setEncoding("utf8").on("data", (d: string) => (stderr += d));
  child.stdout?.resume();
  const file = join(serverData, "finisherd.json");
  // Loading the server takes a CPU-second or two, and a minute on a loaded machine.
  const deadline = Date.now() + 120_000;
  interface Info {
    pid: number;
    wsPort: number;
    socket: string;
  }
  let found: Info | undefined;
  while (found === undefined) {
    if (child.exitCode !== null) throw new Error(`finisherd exited ${child.exitCode}: ${stderr}`);
    if (Date.now() > deadline) {
      child.kill("SIGKILL");
      throw new Error(`finisherd did not start in time: ${stderr}`);
    }
    if (existsSync(file)) {
      try {
        const parsed = JSON.parse(readFileSync(file, "utf8")) as Info;
        if (parsed.pid === child.pid) found = parsed;
      } catch {
        // partially written; retry
      }
    }
    if (found === undefined) await new Promise((r) => setTimeout(r, 100));
  }
  const exited = new Promise<void>((done) => child.once("exit", () => done()));
  const info = found;
  const { wsPort } = info;
  // The same handshake `fin` does, through the server's own test client (loaded on demand).
  const call = async <T>(tag: string, payload: unknown): Promise<T> => {
    const { connectProved, ok } = await import("../../../apps/finisherd/test/support/ndjson-client.ts");
    const client = await connectProved({ info: info as never, serverData });
    try {
      return ok<T>(await client.call(tag, payload));
    } finally {
      client.close();
    }
  };
  return {
    origin: `http://127.0.0.1:${wsPort}`,
    serverData,
    projectRoot,
    async ticket() {
      return (await call<{ ticket: string }>("auth.ticket", {})).ticket;
    },
    call,
    fin: (args, opts) => runFin(serverData, args, opts?.cwd ?? projectRoot),
    async stop() {
      child.kill("SIGTERM");
      // A server that ignores SIGTERM is killed after a bounded wait.
      const killer = setTimeout(() => child.kill("SIGKILL"), 10_000);
      await exited;
      clearTimeout(killer);
      removeRunDirs([root, serverData]);
    },
  };
}

export interface Opened {
  readonly page: Page;
  readonly app?: ElectronApplication;
}

async function electronExecutable(shell: Shell): Promise<string> {
  const require = createRequire(join(repo, "packages/preview/package.json"));
  const exe = require("electron") as string; // the package exports the executable's path
  if (shell === "electron") return exe;
  return swappedElectron({ exe, root: repo });
}

async function open(shell: Shell, url: string): Promise<{ opened: Opened; close(): Promise<void> }> {
  if (shell === "chromium") {
    const browser = await chromium.launch({ headless: true, args: gpuArgs() });
    try {
      const page = await browser.newPage();
      await page.goto(url);
      return { opened: { page }, close: () => browser.close() };
    } catch (e) {
      await browser.close().catch(() => undefined);
      throw e;
    }
  }
  const executablePath = await electronExecutable(shell);
  // Each launch has its own profile (GPU and code caches never carry between runs), removed with it.
  const userData = mkdtempSync(join(process.env.FIN_PREVIEW_TARGET ?? tmpdir(), "fin-electron-"));
  const cleanUp = () => removeRunDirs([userData]);
  // Playwright's Electron launch handshake sometimes never completes on a heavily loaded machine
  // (the app itself is up); a failed launch kills the process, so it is tried again with more time.
  // The attempts (60 + 90 + 120 s of launch, 30 s for the window each) fit the test's timeout.
  for (let attempt = 1; ; attempt++) {
    let app: ElectronApplication | undefined;
    try {
      app = await _electron.launch({
        executablePath,
        args: ["--no-sandbox", ...displayArgs(), join(here, "electron-main.mjs")],
        env: { ...(process.env as Record<string, string>), FIN_HARNESS_URL: url, FIN_HARNESS_USER_DATA: userData },
        timeout: 30_000 + attempt * 30_000,
      });
      const page = await app.firstWindow({ timeout: 30_000 });
      const launched = app;
      return {
        opened: { page, app: launched },
        close: async () => {
          await launched.close().catch(() => undefined);
          cleanUp();
        },
      };
    } catch (e) {
      await app?.close().catch(() => undefined);
      if (attempt === 3) failAfterRemoving(e, [userData]);
    }
  }
}

/** The harness page of the server at `origin` in `shell`, once its `window.__harness` is up. */
export async function openHarness(shell: Shell, origin: string): Promise<{ opened: Opened; close(): Promise<void> }> {
  const o = await open(shell, `${origin}/harness/`);
  try {
    await o.opened.page.waitForFunction(() => (window as unknown as { __harness?: unknown }).__harness !== undefined);
    return o;
  } catch (e) {
    await o.close();
    throw e;
  }
}

export const test = base.extend<{ opened: Opened }, HarnessOptions & { harness: RunningHarness }>({
  shell: ["chromium", { option: true, scope: "worker" }],
  fakeAgent: [false, { option: true, scope: "worker" }],
  harness: [
    async ({ fakeAgent }, use) => {
      const started = await startHarness({ fakeAgent });
      try {
        await use(started);
      } finally {
        await started.stop();
      }
    },
    { scope: "worker", timeout: 180_000 },
  ],
  opened: async ({ harness, shell }, use) => {
    const { opened, close } = await openHarness(shell, harness.origin);
    try {
      await use(opened);
    } finally {
      await close();
    }
  },
});

export { expect };
