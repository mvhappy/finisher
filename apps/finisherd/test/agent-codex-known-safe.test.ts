// Finisher's copy of Codex's known-safe commands (plan 7E AM-17, Q4(a), Task 9S as asked by the
// owner): which command may complete in manual mode (`read-only` + `untrusted`) with no request
// Finisher saw. Vendored from the pinned 0.167.0 source, which has **no** built-in list: there,
// a command no exec-policy rule matches always prompts under `untrusted`
// (`codex-rs/core/src/exec_policy.rs`, `render_decision_for_unmatched_command_for_platform`:
// `AskForApproval::UnlessTrusted => Decision::Prompt`). Fails closed.
import { describe, expect, test } from "vitest";
import { isKnownSafe, KNOWN_SAFE_0167, knownSafeWith } from "../src/agent/codex/known-safe.ts";

/**
 * Commands from the 0.167.0 source's own tests (`core/src/exec_policy_tests.rs`), each of which
 * prompts under `untrusted` with no rule: `echo hello` (`known_safe_*` cases), `ls` and a
 * `bash -lc` here-document script; plus the old pins' known-safe staples, to pin that they no
 * longer are.
 */
const TABLE_0167: ReadonlyArray<readonly string[]> = [
  ["echo", "hello"],
  ["ls"],
  ["bash", "-lc", "python3 <<'PY'\nprint('hello')\nPY"],
  ["cat", "README.md"],
  ["pwd"],
  ["rg", "TODO"],
  ["git", "status"],
  ["git", "log", "-1"],
  ["bash", "-lc", "ls && cat x"],
  ["sh", "-c", "pwd"],
  ["zsh", "-lc", "git status"],
];

describe("Codex's known-safe commands (AM-17)", () => {
  test("known_safe_table_matches_vendored_source", () => {
    // 0.167.0 has no built-in list: nothing runs unasked under `untrusted` but what a user's
    // exec-policy rule allows (which Finisher cannot see), so nothing is known-safe.
    expect([...KNOWN_SAFE_0167]).toEqual([]);
    for (const argv of TABLE_0167) expect(isKnownSafe(argv), JSON.stringify(argv)).toBe(false);
  });

  test("unclassifiable_command_is_not_safe", () => {
    for (const argv of [[], [""], ["   "], ["bash"], ["bash", "-lc"], ["bash", "-lc", ""], ["/bin/ls"], ["ls", "-la", "/"], ["node", "-e", "1"]]) {
      expect(isKnownSafe(argv), JSON.stringify(argv)).toBe(false);
    }
  });

  test("a_listed_program_is_safe_only_alone", () => {
    // The shape a list would take on a pin that has one: a plain argv of a listed program is
    // safe; a shell wrapper is not (its script is not parsed until a pin needs it: fail closed).
    // The shells are listed too, so only the wrapper rule keeps a script out.
    const safe = knownSafeWith(new Set(["ls", "cat", "bash", "sh", "zsh"]));
    expect(safe(["ls", "-la"])).toBe(true);
    expect(safe(["cat", "x"])).toBe(true);
    expect(safe(["/bin/ls"])).toBe(false);
    expect(safe(["touch", "x"])).toBe(false);
    for (const script of ["ls && cat x", "ls > out", "ls $(pwd)", "ls *", "(ls)"]) {
      for (const shell of ["bash", "sh", "zsh"]) expect(safe([shell, "-lc", script]), `${shell} ${script}`).toBe(false);
    }
  });
});
