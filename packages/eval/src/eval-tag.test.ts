// The eval tag's patterns are the contract's (`@finisher/contracts` `EvalTag`), and a variant is
// checked against them, and against what `runs.jsonl` stores, before a run starts (#581).
import { describe, expect, it } from "vitest";
import { EvalTag } from "../../contracts/src/agent.ts";
import { finSuffix, RUN_ID, TASK_ID, VARIANT, variantProblem } from "./eval-tag.ts";

/** The `isPattern` check of one `EvalTag` field, as a RegExp. */
function contractPattern(field: keyof typeof EvalTag.fields): RegExp {
  const patterns = (EvalTag.fields[field].ast.checks ?? []).map((c) => c.annotations?.representation).filter((r) => r?.id === "effect/schema/isPattern");
  expect(patterns, `${field}: one isPattern check`).toHaveLength(1);
  const { source, flags } = patterns[0]!.payload as { source: string; flags: string };
  return new RegExp(source, flags);
}

describe("the eval tag", () => {
  it("keeps the contract's EvalTag patterns", () => {
    for (const [field, ours] of [
      ["runId", RUN_ID],
      ["taskId", TASK_ID],
      ["variant", VARIANT],
    ] as const) {
      const theirs = contractPattern(field);
      expect(ours.source, field).toBe(theirs.source);
      expect(ours.flags, field).toBe(theirs.flags);
    }
  });

  it("a candidate fin's suffix is +fin= and 12 hex digits", () => {
    expect(finSuffix("0123456789abcdef".repeat(4))).toBe("+fin=0123456789ab");
  });

  it("variantProblem passes the variants the harnesses make", () => {
    for (const v of ["fake:oracle", "builtin:qwen2.5-coder:7b", "claudeCode:default", `claudeCode:sonnet${finSuffix("a".repeat(64))}`]) expect(variantProblem(v), v).toBeUndefined();
  });

  it("variantProblem refuses a variant the server's eval tag refuses", () => {
    for (const v of ["builtin:bad model", "builtin:tab\tmodel", `builtin:${"m".repeat(260)}`, "builtin:zero\u200bwidth"]) expect(variantProblem(v), v).toMatch(/eval tag/);
  });

  it("variantProblem refuses a variant runs.jsonl does not store", () => {
    // The tag takes these; a result would be refused at its first append, mid-run.
    for (const v of ["claudeCode:sonnet[1m]", `builtin:${"m".repeat(160)}`, "builtin:modèle"]) {
      expect(VARIANT.test(v), v).toBe(true);
      expect(variantProblem(v), v).toMatch(/runs\.jsonl/);
    }
  });
});
