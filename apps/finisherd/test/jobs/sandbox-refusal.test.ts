// The one place a sandbox's refusal of a start is recognised (sp8b Task 16, #443): the
// spawner's own (`prepare`), a profile step that failed in the child (Linux `pre_exec`) and a
// grant table the spawner refused (Windows, fin-node's `aclGrants`), all spelled as the job host
// spells a spawner refusal.
import { describe, expect, test } from "vitest";
import { type JobHostExitInfo, refusedBySandbox, sandboxRefusal } from "../../src/jobs/host.ts";

const failed = (what: string): JobHostExitInfo => ({ reason: "spawnFailed", what, stderrTail: "", lifetimeMs: 0 });

describe("a sandbox's refusal of a start", () => {
  test("every_refusal_of_the_sandbox_is_one_and_nothing_else_is", () => {
    const refusals = [
      ["spawner refused: SANDBOX_UNAVAILABLE: the plugin profile needs kernel ≥ 6.2", "plugin"],
      ["spawner refused: SANDBOX_UNAVAILABLE: the plugin profile could not be applied in the child: Operation not permitted (os error 1)", "plugin"],
      ["spawner refused: SANDBOX_UNAVAILABLE: the worker profile: no grant for the job", "worker"],
    ] as const;
    for (const [what, profile] of refusals) {
      expect(refusedBySandbox(failed(what)), what).toBe(true);
      expect(sandboxRefusal(failed(what))).toMatchObject({ code: "SANDBOX_UNAVAILABLE", details: { profile, need: what } });
    }
    for (const what of ["spawn failed: No such file or directory (os error 2)", "spawner refused: the sandbox spawner has no server data directory", "program refused: x"]) {
      expect(refusedBySandbox(failed(what)), what).toBe(false);
    }
  });
});
