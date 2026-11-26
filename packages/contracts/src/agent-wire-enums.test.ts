// #618: the agent enums the journal writer sends on fin-core's wire forms (`journal.ts`
// `SessionMeta`, `TurnMeta`, `ApprovalMeta`) are fin-core's, generated, never hand-copied: a
// variant added on one side only would fail at runtime, where the journal's guard drops the entry.
import { readFileSync } from "node:fs";
import type * as T from "@finisher/core-types";
import { expect, test } from "vitest";
import { ApprovalDecision, ApprovalKind, CostBasis, Weights } from "./agent.ts";
import { Harness, Mode } from "./agent-events.ts";
import * as Generated from "./generated/schemas.ts";

type Def = { enum?: string[]; const?: string; oneOf?: Def[] };
const defs = JSON.parse(readFileSync(new URL("../../core-types/schema/fin-core.schema.json", import.meta.url), "utf8")).$defs as Record<string, Def>;
/** A string enum's values: `enum`, or a `oneOf` of documented variants (schemars writes one per doc comment). */
const values = (d: Def | undefined): string[] => (d === undefined ? [] : (d.enum ?? (d.const === undefined ? [] : [d.const])).concat((d.oneOf ?? []).flatMap(values)));
const rust = (name: string) => values(defs[name]).sort();
/** A literals schema's values: `Schema.Literals`, or a `Schema.Union` of `Schema.Literal`s (a `oneOf` generated). */
type Lit = { readonly literals?: ReadonlyArray<unknown>; readonly literal?: unknown; readonly members?: ReadonlyArray<Lit> };
const lits = (s: Lit): unknown[] => s.literals?.slice() ?? (s.literal === undefined ? (s.members ?? []).flatMap(lits) : [s.literal]);
const ours = (s: Lit) => lits(s).sort();

test.each([
  ["Harness", Harness, Generated.HarnessSchema],
  ["Weights", Weights, Generated.WeightsSchema],
  ["ApprovalKind", ApprovalKind, Generated.ApprovalKindSchema],
  ["CostBasis", CostBasis, Generated.CostBasisSchema],
  ["AgentMode", Mode, Generated.AgentModeSchema],
] as const)("contracts' %s is fin-core's generated enum", (name, contract, generated) => {
  expect(contract).toBe(generated);
  expect(rust(name)).not.toEqual([]);
  expect(ours(contract)).toEqual(rust(name));
});

// An answer is `allow` or `deny`; `expired` is the journal's, from the approval's status.
type Same<A, B> = [A] extends [B] ? ([B] extends [A] ? true : never) : never;
const decisionIsTheAnswers: Same<ApprovalDecision, Exclude<T.ApprovalDecision, "expired">> = true;

test("contracts' ApprovalDecision is fin-core's less `expired`", () => {
  expect(decisionIsTheAnswers).toBe(true);
  expect(ours(ApprovalDecision)).toEqual(rust("ApprovalDecision").filter((d) => d !== "expired"));
});
