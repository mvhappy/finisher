// The analysis feature (#230; plan 8C Task 17, Decision 20): reading the analysis cache
// (`analysis.get`, `analysis.marks`, `analysis.status`) and making artifacts (`analysis.run`,
// `analysis.runLibrary`, 17-run). Payloads are in `analysis.ts`.
import { Rpc } from "effect/rpc";
import {
  AnalysisGetPayload,
  AnalysisGetSuccess,
  AnalysisMarksPayload,
  AnalysisMarksSuccess,
  AnalysisRunLibraryPayload,
  AnalysisRunLibrarySuccess,
  AnalysisRunPayload,
  AnalysisRunSuccess,
  AnalysisStatusPayload,
  AnalysisStatusSuccess,
} from "../analysis.ts";
import { FinError } from "../errors.ts";
import type { ResolverName, RulesFor } from "./rule.ts";

export const RPCS = [
  Rpc.make("analysis.get", { payload: AnalysisGetPayload, success: AnalysisGetSuccess, error: FinError }),
  Rpc.make("analysis.marks", { payload: AnalysisMarksPayload, success: AnalysisMarksSuccess, error: FinError }),
  Rpc.make("analysis.run", { payload: AnalysisRunPayload, success: AnalysisRunSuccess, error: FinError }),
  Rpc.make("analysis.runLibrary", { payload: AnalysisRunLibraryPayload, success: AnalysisRunLibrarySuccess, error: FinError }),
  Rpc.make("analysis.status", { payload: AnalysisStatusPayload, success: AnalysisStatusSuccess, error: FinError }),
] as const;

const BRANCH: ReadonlyArray<ResolverName> = ["project", "branch"];

// No new scope (Decision 20): reading a project's artifacts is `project.read`, reach is the
// project's; the server-wide status reads what every library's files made (`library.read`) and
// is only for a principal that reaches every project. Making one submits a job: `analysis.run`
// is `project.read` + `jobs.submit` on the project and branch, `analysis.runLibrary`
// `library.read` + `jobs.submit` (the library's reach is the handler's, `libraryOf`).
export const RULES: RulesFor<typeof RPCS> = {
  "analysis.get": { branchDefault: "main", scopes: ["project.read"], resolve: BRANCH },
  "analysis.marks": { scopes: ["project.read"], resolve: ["project"] },
  "analysis.run": { branchDefault: "main", scopes: ["project.read", "jobs.submit"], resolve: BRANCH },
  "analysis.runLibrary": { scopes: ["library.read", "jobs.submit"] },
  "analysis.status": {
    branchDefault: "main",
    scopes: ["project.read"],
    resolve: BRANCH,
    escalate: (p) => (p.projectId === undefined ? ["library.read"] : []),
    allProjects: (p) => p.projectId === undefined,
  },
};

export const STREAMS: ReadonlyArray<(typeof RPCS)[number]["_tag"]> = [];
