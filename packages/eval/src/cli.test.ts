import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { describe, expect, it } from "vitest";

const CLI = fileURLToPath(new URL("./cli.ts", import.meta.url));
const run = (...args: string[]) => spawnSync(process.execPath, [CLI, ...args], { encoding: "utf8" });

const COMMANDS = ["plan", "run", "resume", "report", "check", "fixtures"];

describe("pnpm eval", () => {
  it("eval_cli_prints_usage", () => {
    for (const args of [[], ["--help"], ["help"]]) {
      const r = run(...args);
      expect(r.status, `${args.join(" ")}: ${r.stderr}`).toBe(0);
      expect(r.stdout).toMatch(/^usage: pnpm eval /);
      for (const c of COMMANDS) expect(r.stdout).toContain(c);
    }
  });

  it("an unknown command is a usage error", () => {
    const r = run("frobnicate");
    expect(r.status).toBe(2);
    expect(r.stderr).toContain("unknown command `frobnicate`");
    expect(r.stderr).toContain("usage: pnpm eval ");
  });

  it("commands not built yet exit non-zero and say which task builds them", () => {
    for (const c of COMMANDS) {
      const r = run(c);
      expect(r.status, c).toBe(1);
      expect(r.stderr).toMatch(new RegExp(`eval ${c}: not implemented yet \\(plan 7H Task \\d+\\)`));
    }
  });
});
