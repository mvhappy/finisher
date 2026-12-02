// The enable check (sp8b Task 5, Decision 18; #300): an installed plugin's stored manifest is
// validated again against this host before an enable, content packs and code plugins alike, so
// a package an older or other build installed (a `requires` id this host lacks, a host API
// range it is outside of) does not turn on. It needs no code-plugin host: a server that runs
// no code plugins still checks its content packs.
import type { FinError } from "@finisher/contracts";
import type { ValidationReport } from "@finisher/core-types";
import { validateManifest } from "@finisher/fin-node";
import { whatItIs } from "./provenance.ts";
import { Effect } from "effect";
import { attemptJson, finError, finErrorRaw } from "../errors.ts";
import { storeDirOf } from "./host/program.ts";
import type { ManifestCommand } from "./command-names.ts";
import type { InstalledFull } from "./tables.ts";

/** The parts of a stored plugin the check reads. */
export type CheckedRow = Pick<InstalledFull, "id" | "source" | "dir" | "kind">;

/** Why stored `row` cannot be turned on here, if it cannot. */
export type ManifestCheck = (row: CheckedRow) => Effect.Effect<void, FinError>;

type Problem = NonNullable<ValidationReport["errors"]>[number];

/**
 * The refusal of `report`, if any: what this host lacks first (platform, host API and required
 * feature ids, Node), then any other problem. Content packs and code plugins alike: a stored
 * package that does not validate here is not turned on (#300; before, a content pack was not
 * checked at enable at all).
 */
export function refusalOf(report: ValidationReport): Problem | undefined {
  if (report.ok) return undefined;
  const errors = report.errors ?? [];
  return errors.find((x) => x.code !== "PLUGIN_MANIFEST_INVALID") ?? errors[0];
}

/** The check over the store of `serverData` (links resolved). */
export function makeManifestCheck(serverData: string): ManifestCheck {
  return (row) =>
    Effect.gen(function* () {
      const report = yield* attemptJson<ValidationReport>(() => validateManifest(storeDirOf(serverData, row), whatItIs.validateClass(row), serverData));
      const first = refusalOf(report);
      if (first !== undefined) return yield* Effect.fail(finErrorRaw(first.code, first.message, { ...first.details, plugin: row.id }));
      // A code plugin's `models` enable when the model licence gate passes: validation above
      // refused a bundled manifest with an off-list model (`MODEL_LICENCE_REFUSED`) and any
      // non-commercial one (`licenceNonCommercial`); a registry or dev one is off-list only as an
      // install-plan warning.
    });
}

/** The command names of stored `row`'s manifest (#550: what `command-names.ts` records); fails as the check does when it does not validate here. */
export type CommandsOf = (row: CheckedRow) => Effect.Effect<ManifestCommand[], FinError>;

/** [`CommandsOf`] over the store of `serverData` (links resolved). */
export function makeCommandsOf(serverData: string): CommandsOf {
  return (row) =>
    Effect.gen(function* () {
      const report = yield* attemptJson<ValidationReport>(() => validateManifest(storeDirOf(serverData, row), whatItIs.validateClass(row), serverData));
      const first = refusalOf(report);
      if (first !== undefined || report.manifest == null) {
        return yield* Effect.fail(finErrorRaw(first?.code ?? "PLUGIN_MANIFEST_INVALID", first?.message ?? `${row.id}'s manifest does not validate`, { ...first?.details, plugin: row.id }));
      }
      // File commands share the namespace (8L Decision 1): their names join the history, none has aliases.
      const named = (report.manifest.contributes?.commands ?? []).map((c) => ({ name: c.name, ...(c.aliases === undefined ? {} : { aliases: c.aliases }) }));
      return [...named, ...(report.manifest.contributes?.fileCommands ?? []).map((c) => ({ name: c.name }))];
    });
}
