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

/**
 * `enable`: an installed plugin is turned on (console, RPC, a bundled restore). `approve`: an
 * approved plan's placed copy, before its rows are written (the plan may come from another build).
 */
export type CheckMode = "enable" | "approve";

/** Why stored `row` cannot be turned on here, if it cannot. */
export type ManifestCheck = (row: CheckedRow, mode?: CheckMode) => Effect.Effect<void, FinError>;

type Problem = NonNullable<ValidationReport["errors"]>[number];

/**
 * The refusal of `report` for a plugin of `kind`, if any: what this host lacks first (platform,
 * host API and required feature ids, Node); then a manifest this host cannot read (`schema`,
 * e.g. a key of a newer build); then, except for a content pack being enabled, anything else. A
 * damaged file of an installed pack is found when it is served (`content.ts`), as before #300.
 */
export function refusalOf(report: ValidationReport, kind: CheckedRow["kind"], mode: CheckMode): Problem | undefined {
  if (report.ok) return undefined;
  const errors = report.errors ?? [];
  const reason = (x: Problem) => (x.details as { reason?: unknown } | undefined)?.reason;
  return (
    errors.find((x) => x.code !== "PLUGIN_MANIFEST_INVALID") ??
    errors.find((x) => reason(x) === "schema") ??
    (kind === "content" && mode === "enable" ? undefined : errors[0])
  );
}

/** The check over the store of `serverData` (links resolved). */
export function makeManifestCheck(serverData: string): ManifestCheck {
  return (row, mode = "enable") =>
    Effect.gen(function* () {
      const report = yield* attemptJson<ValidationReport>(() => validateManifest(storeDirOf(serverData, row), row.source));
      const first = refusalOf(report, row.kind, mode);
      if (first !== undefined) return yield* Effect.fail(finError(first.code, first.message, { ...first.details, plugin: row.id }));
      // A code plugin's `models` enable when the model licence gate passes: validation above
      // refused a bundled manifest with an off-list model (`MODEL_LICENCE_REFUSED`) and any
      // non-commercial one (`licenceNonCommercial`); a registry or dev one is off-list only as an
      // install-plan warning.
    });
}
