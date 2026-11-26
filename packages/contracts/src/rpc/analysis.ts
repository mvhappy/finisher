// The analysis feature (#230): reading the analysis cache (plan 8C Task 17, read half; Decision
// 20): `analysis.get`, `analysis.marks`, `analysis.status`. Payloads are in `analysis.ts`; the
// run half (`analysis.run`, `analysis.runLibrary`) comes with 17-run.
import { Rpc } from "effect/rpc";
import { AnalysisGetPayload, AnalysisGetSuccess, AnalysisMarksPayload, AnalysisMarksSuccess, AnalysisStatusPayload, AnalysisStatusSuccess } from "../analysis.ts";
import { FinError } from "../errors.ts";
import type { ResolverName, RulesFor } from "./rule.ts";

export const RPCS = [
  Rpc.make("analysis.get", { payload: AnalysisGetPayload, success: AnalysisGetSuccess, error: FinError }),
  Rpc.make("analysis.marks", { payload: AnalysisMarksPayload, success: AnalysisMarksSuccess, error: FinError }),
  Rpc.make("analysis.status", { payload: AnalysisStatusPayload, success: AnalysisStatusSuccess, error: FinError }),
] as const;

const BRANCH: ReadonlyArray<ResolverName> = ["project", "branch"];

// No new scope (Decision 20): reading a project's artifacts is `project.read`, reach is the
// project's; the server-wide status reads what every library's files made (`library.read`) and
// is only for a principal that reaches every project.
export const RULES: RulesFor<typeof RPCS> = {
  "analysis.get": { branchDefault: "main", scopes: ["project.read"], resolve: BRANCH },
  "analysis.marks": { scopes: ["project.read"], resolve: ["project"] },
  "analysis.status": {
    branchDefault: "main",
    scopes: ["project.read"],
    resolve: BRANCH,
    escalate: (p) => (p.projectId === undefined ? ["library.read"] : []),
    allProjects: (p) => p.projectId === undefined,
  },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = [];
