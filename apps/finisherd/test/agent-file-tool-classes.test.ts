// The file/non-file boundary of remembered lifts fails safe (N-5 of the 317f7eb1 re-check,
// `path-rules.ts` `liftClass`): every tool a CLI is launched with or asks for is either a file
// tool (lifted by its resolved targets, searches never) or an explicitly non-file one (lifted by
// its text); a tool the CLI-home guard reads paths of that is neither is never lifted.
import { describe, expect, test } from "vitest";
import { CLI_TOOLS, SKILL_TOOL } from "../src/agent/claude/launch.ts";
import { guarded } from "../src/agent/cli-paths.ts";
import { CLI_HOME_TOOLS, SHELL_TOOLS, WRITE_TOOLS } from "../src/agent/permissions.ts";
import { liftClass, NON_FILE_TOOLS, READ_TOOLS, SEARCH_TOOLS } from "../src/agent/path-rules.ts";

describe("every asked or launched tool is classified (N-5)", () => {
  test("Claude's --tools, Codex's tools and the CLI-home guard's tools are each a file tool, an explicit non-file one or a shell", () => {
    // Codex asks for `apply_patch` (a write) and `shell` (#289 nit).
    for (const tool of new Set([...CLI_TOOLS, SKILL_TOOL, ...CLI_HOME_TOOLS, "apply_patch", "shell"])) {
      // A shell (Claude Code's `Bash` since 7D Task 20) is lifted by its command's text.
      if (SHELL_TOOLS.includes(tool)) {
        expect(liftClass(tool, WRITE_TOOLS), tool).toBe("text");
        continue;
      }
      const file = READ_TOOLS.has(tool) || WRITE_TOOLS.has(tool);
      expect(file !== NON_FILE_TOOLS.has(tool), tool).toBe(true);
      expect(liftClass(tool, WRITE_TOOLS), tool).toBe(SEARCH_TOOLS.has(tool) ? "never" : file ? "file" : "text");
    }
    expect([...NON_FILE_TOOLS].sort()).toEqual(["Skill", "WebFetch", "WebSearch"]);
    expect([...SEARCH_TOOLS].sort()).toEqual(["Glob", "Grep", "LS", "workspace_list"]);
  });

  test("Codex's apply_patch and the built-in loop's file tools are file tools", () => {
    for (const tool of ["apply_patch", "workspace_read", "workspace_write"]) expect(liftClass(tool, WRITE_TOOLS), tool).toBe("file");
  });

  test("an unknown tool the CLI-home guard reads paths of gets no text lift", () => {
    const guards = (t: string) => t === "Peek" || guarded(t);
    expect(liftClass("Peek", WRITE_TOOLS, guards)).toBe("never");
    // An unknown tool nothing reads paths of keeps its text lift (a shell, an MCP tool).
    expect(liftClass("Thing", WRITE_TOOLS, guards)).toBe("text");
    expect(liftClass("shell", WRITE_TOOLS, guards)).toBe("text");
  });
});
