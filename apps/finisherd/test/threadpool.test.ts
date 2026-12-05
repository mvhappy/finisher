// fin-node's libuv pool (readiness audit NODE-3, D4): finisherd sizes it from the budget table
// before anything uses it.
import { spawnSync } from "node:child_process";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { BUDGETS } from "@finisher/contracts/budgets";
import { describe, expect, test } from "vitest";
import { sizeThreadpool } from "../src/threadpool.ts";

const SRC = join(import.meta.dirname, "..", "src");

describe("UV_THREADPOOL_SIZE (NODE-3)", () => {
  test("set from the budget table when unset or not a positive integer; a set value is kept", () => {
    const env: Record<string, string | undefined> = {};
    expect(sizeThreadpool(env)).toBe(BUDGETS.finNodeThreadpoolSize);
    expect(env.UV_THREADPOOL_SIZE).toBe(String(BUDGETS.finNodeThreadpoolSize));
    expect(BUDGETS.finNodeThreadpoolSize).toBeGreaterThan(4);
    for (const bad of ["", " ", "0", "-3", "abc", "2.5"]) {
      const e: Record<string, string | undefined> = { UV_THREADPOOL_SIZE: bad };
      expect(sizeThreadpool(e)).toBe(BUDGETS.finNodeThreadpoolSize);
    }
    const kept: Record<string, string | undefined> = { UV_THREADPOOL_SIZE: "32" };
    expect(sizeThreadpool(kept)).toBe(32);
    expect(kept.UV_THREADPOOL_SIZE).toBe("32");
  });

  // `main.ts` is the entry; `server.ts` is imported by it only to serve, and by tests directly.
  test.each(["main.ts", "server.ts"])("%s imports it before anything else", (file) => {
    const first = readFileSync(join(SRC, file), "utf8")
      .split("\n")
      .find((l) => l.startsWith("import "));
    expect(first).toMatch(/^import "\.\/threadpool\.ts";/);
  });

  test.runIf(process.platform === "linux")("a process that imports it first runs that many pool threads", () => {
    const script = [
      `await import(${JSON.stringify(new URL("../src/threadpool.ts", import.meta.url).href)});`,
      `const { pbkdf2 } = await import("node:crypto");`,
      `const { readdirSync, readFileSync } = await import("node:fs");`,
      `await Promise.all(Array.from({ length: 64 }, () => new Promise((r) => pbkdf2("a", "b", 1000, 32, "sha256", r))));`,
      `console.log(readdirSync("/proc/self/task").filter((t) => readFileSync("/proc/self/task/" + t + "/comm", "utf8").trim() === "libuv-worker").length);`,
    ].join("\n");
    const env = { ...process.env };
    delete env.UV_THREADPOOL_SIZE;
    const out = spawnSync(process.execPath, ["--input-type=module", "-e", script], { cwd: join(SRC, ".."), env, encoding: "utf8" });
    expect(out.stderr).toBe("");
    expect(Number(out.stdout.trim())).toBe(BUDGETS.finNodeThreadpoolSize);
  }, 60_000);
});
