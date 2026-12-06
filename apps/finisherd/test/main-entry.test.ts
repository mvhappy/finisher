// The `finisherd` entry (`main.ts`, `main-cli.ts`) loads the server graph (`server.ts`) only to
// serve: a console command never pays its cold load, and a server graph that fails to load fails
// `serve` loudly (a `finisherd:` line and a non-zero exit), never silently.
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { main } from "../src/main-cli.ts";

const MAIN = fileURLToPath(new URL("../src/main.ts", import.meta.url));

/**
 * Preloaded with `--import`: records every module the process loads, written at exit to the file
 * `FIN_TEST_LOADED` names. Synchronously, to a file: a write to a stderr pipe at exit is cut off
 * once it passes the pipe's buffer (asynchronous on macOS; non-blocking on Linux), and the list
 * is tens of kilobytes in a deep checkout.
 */
const RECORDER = `data:text/javascript,${encodeURIComponent(
  [
    `import { writeFileSync } from "node:fs";`,
    `import { registerHooks } from "node:module";`,
    `const loaded = [];`,
    `registerHooks({ load: (url, context, next) => (loaded.push(url), next(url, context)) });`,
    `process.on("exit", () => writeFileSync(process.env.FIN_TEST_LOADED, JSON.stringify(loaded)));`,
  ].join("\n"),
)}`;

let tmp: string;
let exitCode: typeof process.exitCode;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-entry-"));
  exitCode = process.exitCode;
});

afterEach(() => {
  process.exitCode = exitCode;
  rmSync(tmp, { recursive: true, force: true });
});

/** What `main` writes to stdout and stderr while `run` runs. */
async function captured(run: () => Promise<void>): Promise<{ out: string; err: string }> {
  let out = "";
  let err = "";
  const spies = [
    vi.spyOn(process.stdout, "write").mockImplementation((chunk) => ((out += String(chunk)), true)),
    vi.spyOn(process.stderr, "write").mockImplementation((chunk) => ((err += String(chunk)), true)),
  ];
  try {
    await run();
  } finally {
    for (const spy of spies) spy.mockRestore();
  }
  return { out, err };
}

describe("finisherd's entry", () => {
  test("a console command does not load the server graph", () => {
    // `status` with no server running: the console's dispatch, server-data resolution and connect.
    // Bounded: vitest's timeout cannot end a synchronous spawn, so the child has its own.
    const list = join(tmp, "loaded.json");
    const r = spawnSync(process.execPath, ["--import", RECORDER, MAIN, "status", "--server-data", tmp], { encoding: "utf8", env: { ...process.env, FIN_TEST_LOADED: list }, timeout: 50_000, killSignal: "SIGKILL" });
    expect(r.error).toBeUndefined();
    expect(r.stderr).toContain("SERVER_UNAVAILABLE");
    expect(r.status).not.toBe(0);
    const loaded = (JSON.parse(readFileSync(list, "utf8")) as string[]).filter((u) => u.startsWith("file:"));
    const ofSrc = (p: string) => loaded.some((u) => u.endsWith(`/finisherd/src/${p}`));
    // The recorder sees the entry's own graph, and nothing of the server's.
    expect(ofSrc("main-cli.ts") && ofSrc("console/main.ts"), loaded.join("\n")).toBe(true);
    expect(ofSrc("server.ts"), loaded.join("\n")).toBe(false);
    expect(ofSrc("transport.ts"), loaded.join("\n")).toBe(false);
  }, 60_000);

  test("console commands and refused arguments never call the loader", async () => {
    const load = vi.fn(() => Promise.reject(new Error("not to be loaded")));
    const help = await captured(() => main(["help"], load));
    expect(help.out).toContain("Usage: finisherd");
    expect(process.exitCode).toBe(0);
    const bad = await captured(() => main(["serve", "--no-such-flag"], load));
    expect(bad.err).toBe("finisherd: unknown argument: --no-such-flag\n");
    expect(process.exitCode).toBe(2);
    expect(load).not.toHaveBeenCalled();
  });

  test("a server graph that fails to load fails serve loudly", async () => {
    const load = vi.fn(() => Promise.reject(new Error("Cannot find module './gone.ts'")));
    const r = await captured(() => main(["serve", "--server-data", tmp], load));
    expect(load).toHaveBeenCalledTimes(1);
    expect(r.err).toBe(`finisherd: SERVER_START_FAILED: Cannot find module './gone.ts' {"cause":"Error"}\n`);
    expect(r.out).toBe("");
    expect(process.exitCode).toBe(1);
  });
});
