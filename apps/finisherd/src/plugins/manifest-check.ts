// The enable check (sp8b Task 5, Decision 18; #300): an installed plugin's stored manifest is
// validated again against this host before an enable, content packs and code plugins alike, so
// a package an older or other build installed (a `requires` id this host lacks, a host API
// range it is outside of) does not turn on. It needs no code-plugin host: a server that runs
// no code plugins still checks its content packs.
import type { FinError } from "@finisher/contracts";
import type { ValidationReport } from "@finisher/core-types";
import { validateManifest } from "@finisher/fin-node";
import { Effect } from "effect";
import { attemptJson, finError } from "../errors.ts";
import { storeDirOf } from "./host/program.ts";
import type { InstalledFull } from "./tables.ts";

/** The parts of a stored plugin the check reads. */
export type CheckedRow = Pick<InstalledFull, "id" | "source" | "dir" | "kind">;

/** Why stored `row` cannot be enabled here, if it cannot. */
export type ManifestCheck = (row: CheckedRow) => Effect.Effect<void, FinError>;

/** The check over the store of `serverData` (links resolved). */
export function makeManifestCheck(serverData: string): ManifestCheck {
  return (row) =>
    Effect.gen(function* () {
      const report = yield* attemptJson<ValidationReport>(() => validateManifest(storeDirOf(serverData, row), row.source));
      // The host-dependent refusals first (platform, host API, Node); then, for a code plugin,
      // anything else. A content pack is refused only for what this host lacks: a damaged file
      // of an enabled pack is found when it is served (`content.ts`), as before #300.
      const errors = report.errors ?? [];
      const hostDependent = errors.find((x) => x.code !== "PLUGIN_MANIFEST_INVALID");
      const first = row.kind === "code" ? (hostDependent ?? errors[0]) : hostDependent;
      if (!report.ok && first !== undefined) return yield* Effect.fail(finError(first.code, first.message, { ...first.details, plugin: row.id }));
      // A code plugin's `models` enable when the model licence gate passes: validation above
      // refused a bundled manifest with an off-list model (`MODEL_LICENCE_REFUSED`) and any
      // non-commercial one (`licenceNonCommercial`); a registry or dev one is off-list only as an
      // install-plan warning.
    });
}
