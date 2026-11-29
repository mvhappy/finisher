// `startServer` on a server that never becomes ready (batch B review): it throws only once the
// child has exited, so a caller's cleanup (`check`'s `removeServerData`) never races a live
// process. The fake server records its pid and waits forever; the start timeout is short.
import { cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, dirname, join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { evalAccountKey } from "./account-key.ts";
import { main } from "./cli.ts";
import { FORMAT, makeRoot } from "./drive.fixtures.ts";
import { startServer } from "./server.ts";

// Read by `scripts/e2e/lib.mjs` when `startServer` first loads it, so set before any start.
process.env.E2E_START_TIMEOUT_MS = "1500";

const roots: string[] = [];
const pids: number[] = [];
afterAll(() => {
  for (const pid of pids) {
    try {
      process.kill(pid, "SIGKILL");
    } catch {
      // gone
    }
  }
  for (const r of roots) rmSync(r, { recursive: true, force: true });
});

const alive = (pid: number): boolean => {
  try {
    process.kill(pid, 0);
    return true;
  } catch {
    return false;
  }
};

describe("a server that never becomes ready", () => {
  it("startServer throws after the child has exited, not before", async () => {
    const root = realpathSync(mkdtempSync(join(realpathSync(existsSync("/tmp") ? "/tmp" : tmpdir()), "fe-start-"))); // no /tmp on Windows
    roots.push(root);
    const dataDir = join(root, "server");
    const fake = `require("node:fs").writeFileSync(require("node:path").join(process.argv[1], "fake.pid"), String(process.pid)); setInterval(() => {}, 1e6);`;
    const prev = process.env.E2E_SERVER_CMD;
    process.env.E2E_SERVER_CMD = JSON.stringify([process.execPath, "-e", fake, "{serverData}"]);
    try {
      await expect(startServer({ dataDir, settings: { finPath: "fin" } })).rejects.toThrow(/finisherd\.json/);
    } finally {
      if (prev === undefined) delete process.env.E2E_SERVER_CMD;
      else process.env.E2E_SERVER_CMD = prev;
    }
    const pid = Number(readFileSync(join(dataDir, "fake.pid"), "utf8"));
    pids.push(pid);
    // Right away: no event-loop turn between the throw and this check reaps a child left running.
    expect(alive(pid)).toBe(false);
  }, 30_000);

  it("the task fonts are in the server's font cache before the server starts (plan 7H Task 12)", async () => {
    const root = realpathSync(mkdtempSync(join(realpathSync(existsSync("/tmp") ? "/tmp" : tmpdir()), "fe-start-")));
    roots.push(root);
    const font = join(root, "font.ttf");
    writeFileSync(font, "font bytes");
    const sha = "ab".repeat(32);
    const dataDir = join(root, "server");
    // The fake server writes what its font cache holds as it starts, then never becomes ready.
    const fake = `const fs = require("node:fs"), p = require("node:path"); fs.writeFileSync(p.join(process.argv[1], "fake.pid"), String(process.pid)); fs.writeFileSync(p.join(process.argv[1], "seen.json"), JSON.stringify(fs.readdirSync(p.join(process.argv[1], "fonts")))); setInterval(() => {}, 1e6);`;
    const prev = process.env.E2E_SERVER_CMD;
    process.env.E2E_SERVER_CMD = JSON.stringify([process.execPath, "-e", fake, "{serverData}"]);
    try {
      await expect(startServer({ dataDir, settings: { finPath: "fin" }, fonts: [{ entry: "sans", sha256: sha, size: 10, path: font }] })).rejects.toThrow(/finisherd\.json/);
    } finally {
      if (prev === undefined) delete process.env.E2E_SERVER_CMD;
      else process.env.E2E_SERVER_CMD = prev;
    }
    pids.push(Number(readFileSync(join(dataDir, "fake.pid"), "utf8")));
    expect(JSON.parse(readFileSync(join(dataDir, "seen.json"), "utf8"))).toEqual([sha]);
    expect(readFileSync(join(dataDir, "fonts", sha), "utf8")).toBe("font bytes");
  }, 30_000);

  it("the server's PATH leads with fin's directory, and its data folder holds the ledger's account key, as it starts (#831)", async () => {
    const root = realpathSync(mkdtempSync(join(realpathSync(existsSync("/tmp") ? "/tmp" : tmpdir()), "fe-start-")));
    roots.push(root);
    const dataDir = join(root, "server");
    const finPath = join(root, "target", "release", "fin");
    const key = evalAccountKey(join(root, "ledger"));
    // The fake server writes the PATH keys it got and its account key as it starts, then never becomes ready.
    const fake = `const fs = require("node:fs"), p = require("node:path"); fs.writeFileSync(p.join(process.argv[1], "fake.pid"), String(process.pid)); fs.writeFileSync(p.join(process.argv[1], "seen.json"), JSON.stringify({ path: Object.entries(process.env).filter(([k]) => k.toUpperCase() === "PATH"), key: fs.readFileSync(p.join(process.argv[1], "auth", "account.key"), "utf8") })); setInterval(() => {}, 1e6);`;
    const prev = process.env.E2E_SERVER_CMD;
    process.env.E2E_SERVER_CMD = JSON.stringify([process.execPath, "-e", fake, "{serverData}"]);
    try {
      await expect(startServer({ dataDir, settings: { finPath }, accountKey: key })).rejects.toThrow(/finisherd\.json/);
    } finally {
      if (prev === undefined) delete process.env.E2E_SERVER_CMD;
      else process.env.E2E_SERVER_CMD = prev;
    }
    pids.push(Number(readFileSync(join(dataDir, "fake.pid"), "utf8")));
    const seen = JSON.parse(readFileSync(join(dataDir, "seen.json"), "utf8")) as { path: Array<[string, string]>; key: string };
    expect(seen.path).toHaveLength(1);
    expect(seen.path[0]![1].split(delimiter)[0]).toBe(dirname(finPath));
    expect(seen.key).toBe(key);
  }, 30_000);

  it("a preflight whose server never starts leaves no server data, also outside archive/ (a checkout too deep for a socket)", async () => {
    const { root, cache, tasksDir } = makeRoot([FORMAT]);
    roots.push(root);
    // `archive/evals/preflight/p-XXXXXX/server/run/fin.sock` under it is over 100 bytes: the
    // preflight's server data goes to a `fin-eval-*` folder in the cache folder, linked from there.
    const deep = join(root, "d".repeat(70));
    mkdirSync(join(deep, "archive"), { recursive: true });
    cpSync(join(root, "evals"), join(deep, "evals"), { recursive: true });
    const xdg = join(root, "xdg");
    const vars: Record<string, string> = { E2E_SERVER_CMD: JSON.stringify([process.execPath, "-e", "setInterval(() => {}, 1e6);", "{serverData}"]), XDG_CACHE_HOME: xdg, FIN_MEDIA_FIXTURES: cache };
    const prev = Object.fromEntries(Object.keys(vars).map((k) => [k, process.env[k]]));
    Object.assign(process.env, vars);
    const errs: string[] = [];
    let code: number;
    try {
      code = await main(["plan", "--cli", "claude", "--claude-path", join(root, "no-claude"), "--root", deep, "--tasks", tasksDir], { log: () => {}, error: (l) => errs.push(l) });
    } finally {
      for (const [k, v] of Object.entries(prev)) {
        if (v === undefined) delete process.env[k];
        else process.env[k] = v;
      }
    }
    expect(code).toBe(1);
    expect(errs.join("\n")).toMatch(/finisherd\.json/);
    const left = (d: string) => (existsSync(d) ? readdirSync(d) : []);
    expect(left(join(xdg, "fin-eval"))).toEqual([]);
    expect(left(join(deep, "archive", "evals", "preflight"))).toEqual([]);
  }, 60_000);
});
