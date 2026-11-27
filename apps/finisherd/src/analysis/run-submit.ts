// The submit of an analysis an RPC starts (plan 8C Task 17-run): `plugin.analyze` through the
// analyzer's plugin (`via`), with the rights the caller computed (invoker ∩ the plugin's grants;
// `libraryOnlyRights` for a library file's), at `normal` priority (Decision 13: requests),
// deduped by the artifact id (the kind's `dedupe`), on the project when it has one.
import type { AnalyzeRun, JobRights } from "@finisher/core-types";
import type { SubmitSpec } from "../jobs/api.ts";
import { ANALYZE_KIND } from "../jobs/kinds/analyze.ts";
import type { AnalyzerRow } from "./choose.ts";

export function analyzeSubmitAs(row: AnalyzerRow, run: AnalyzeRun, rights: JobRights, projectId: string | undefined): SubmitSpec {
  return {
    kind: ANALYZE_KIND,
    params: run,
    via: { plugin: `${row.plugin.id}@${row.plugin.version}` },
    rights,
    priority: "normal",
    ...(projectId === undefined ? {} : { project: projectId }),
  };
}
