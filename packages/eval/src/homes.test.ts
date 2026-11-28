// The CLI homes and accounts a run used, recorded in run.json (#831, owner decision 2026-11-28).
import { homedir } from "node:os";
import { join } from "node:path";
import { describe, expect, it } from "vitest";
import { homesOf } from "./homes.ts";

const claude = { cli: "claude", harness: "claudeCode" };
const codex = { cli: "codex", harness: "codex" };

describe("homes in run.json", () => {
  it("homes_recorded: each signed-in CLI's home and account, from its environment or the default", () => {
    const homes = homesOf([claude, codex, { cli: "fake", harness: "fake" }], [{ harness: "claudeCode", ok: true, authMethod: "claude.ai", accountHash: "71d87f11" }], { CLAUDE_CONFIG_DIR: join(homedir(), ".claude-eval") });
    expect(homes).toEqual([
      { cli: "claude", harness: "claudeCode", home: "~/.claude-eval", authMethod: "claude.ai", accountHash: "71d87f11" },
      { cli: "codex", harness: "codex", home: "~/.codex" },
    ]);
  });

  it("codex_home_from_env: CODEX_HOME names Codex's home", () => {
    expect(homesOf([codex], [], { CODEX_HOME: join(homedir(), ".codex-eval") })).toEqual([{ cli: "codex", harness: "codex", home: "~/.codex-eval" }]);
  });
});
