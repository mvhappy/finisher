// `asset.probe` (split from `handlers.ts`, 6D Task 14). Protocol 2: the probe is for `projectId`
// (opened on demand, `PROJECT_NOT_FOUND` otherwise). For a principal with roots the file is opened
// beneath its project's folder, through no symlink (`probe.ts`). `as: "matte"` probes a video file
// as a matte asset (6D Decision 22). An SVG whose text names a family the project does not pin is
// refused, `FONT_UNPINNED` (6D Decision 13): the worker draws SVG text with pinned faces only.
import type { FinError, Principal, Probe } from "@finisher/contracts";
import { Effect } from "effect";
import type { ChainProjects } from "./chain/resolve.ts";
import { finError } from "./errors.ts";
import { requireAbsolute } from "./paths.ts";
import { probeFor } from "./probe.ts";
import type { ProjectRegistryShape } from "./projects.ts";

/** What `asset.probe` needs: the registry (to open the project and read its pins) and the chain's view of projects. */
export interface AssetProbeDeps {
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "snapshot">;
  readonly projects: ChainProjects;
  /** The probe itself (tests swap it); `probeFor` by default. */
  readonly probe?: typeof probeFor;
}

const GENERIC = new Set(["serif", "sans-serif", "monospace", "cursive", "fantasy"]);

/** The families of an SVG probe's `svgFonts` no pin of `project` (a snapshot's model) names: generic families always. */
export function unpinnedSvgFonts(probe: Probe, project: unknown): string[] {
  const pins = (project as { fonts?: { pins?: Record<string, { family?: unknown }> } } | null)?.fonts?.pins ?? {};
  const pinned = new Set(Object.values(pins).map((p) => p.family));
  return (probe.svgFonts ?? []).filter((f) => GENERIC.has(f.toLowerCase()) || !pinned.has(f));
}

/** `FONT_UNPINNED` for an SVG's `families`, with the existing fix (`fin fonts pin`). */
export function svgFontsUnpinned(families: readonly string[]): FinError {
  const named = families.find((f) => !GENERIC.has(f.toLowerCase()));
  const fix =
    named === undefined
      ? "give the SVG's text a font-family the project pins (fin fonts ls lists the pins)"
      : `fin fonts pin "${named}" (or change the SVG's text to a family the project pins)`;
  return finError("FONT_UNPINNED", `the SVG's text uses ${families.join(", ")}, which no font pin of the project provides`, { families }, fix);
}

/**
 * The `asset.probe` handler's work: the project opened, the path checked, the probe for the
 * principal, then an SVG's font families checked against the project's pins on `main` (the
 * branch `asset.probe` does not name; pins are plain data, so a pin made on a branch is pinned
 * there too once merged).
 */
export function assetProbe(
  deps: AssetProbeDeps,
  principal: Principal | undefined,
  projectId: string,
  path: string,
  as?: "matte",
): Effect.Effect<Probe, FinError> {
  const probe = deps.probe ?? probeFor;
  return Effect.andThen(
    deps.registry.ensure(projectId),
    Effect.flatMap(requireAbsolute("path", path), (p) =>
      Effect.flatMap(probe(principal, deps.projects, projectId, p, as), (probed) => {
        if (probed.kind !== "svg" || (probed.svgFonts ?? []).length === 0) return Effect.succeed(probed);
        return Effect.flatMap(deps.registry.snapshot(projectId, "main"), ({ project }) => {
          const missing = unpinnedSvgFonts(probed, project);
          return missing.length === 0 ? Effect.succeed(probed) : Effect.fail(svgFontsUnpinned(missing));
        });
      }),
    ),
  );
}
