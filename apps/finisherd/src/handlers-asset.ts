// `asset.probe` (split from `handlers.ts`, 6D Task 14). Protocol 2: the probe is for `projectId`
// (opened on demand, `PROJECT_NOT_FOUND` otherwise). For a principal with roots the file is opened
// beneath its project's folder, through no symlink (`probe.ts`). `as: "matte"` probes a video file
// as a matte asset (6D Decision 22). An SVG (6D Decision 13, owner decision 2026-11-15) is only
// sniffed and staged in-process (fin-node parses no SVG); `media.svgCheck` sanitises, converts and
// draws it in a cold, single-use worker (the verdict cached by the staged bytes' BLAKE3, so a
// re-add is instant): a refusal, crash, hang or memory blow-up there is `SVG_UNSAFE`/`SVG_INVALID`, a check
// that cannot run `SVG_UNCHECKED`. The check's size is the answer's `image` and its font families
// the answer's `svgFonts`; a family the project does not pin is refused, `FONT_UNPINNED`: the
// worker draws SVG text with pinned faces only. A Lottie template (6D Decisions 17 and 27) is
// staged by the probe (its whole dotLottie) and loaded and drawn by `media.templateCheck` in the
// same kind of throwaway worker: a refusal, crash or hang there is `TEMPLATE_INVALID`, a check
// that cannot run `TEMPLATE_UNCHECKED` (the commit gate asks the same kept verdict).
import type { FinError, Principal, Probe } from "@finisher/contracts";
import { Effect } from "effect";
import type { ChainProjects } from "./chain/resolve.ts";
import { finError } from "./errors.ts";
import { requireAbsolute } from "./paths.ts";
import type { SvgChecks } from "./media/svg-check.ts";
import { type TemplateChecks, templateUnchecked } from "./media/template-check.ts";
import type { VettedOriginals } from "./media/vetted.ts";
import { probeFor } from "./probe.ts";
import type { ProjectRegistryShape } from "./projects.ts";

/** What `asset.probe` needs: the registry (to open the project and read its pins) and the chain's view of projects. */
export interface AssetProbeDeps {
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "snapshot">;
  readonly projects: ChainProjects;
  /** The probe itself (tests swap it); `probeFor` by default. */
  readonly probe?: typeof probeFor;
  /** `media.svgCheck`'s verdicts; absent: an SVG is `SVG_UNCHECKED {reason: workerUnavailable}`. */
  readonly svgChecks?: Pick<SvgChecks, "stagePath" | "discard" | "check">;
  /** `media.templateCheck`'s verdicts; absent: a Lottie template is `TEMPLATE_UNCHECKED {reason: workerUnavailable}`. */
  readonly templateChecks?: Pick<TemplateChecks, "stagePath" | "discard" | "check">;
  /** 6E Task 25: a probe that passed the chain joins the vetted-originals ledger; absent: none. */
  readonly vetted?: Pick<VettedOriginals, "noteProbe">;
}

const noChecks = (fingerprint: string): FinError =>
  finError("SVG_UNCHECKED", "the SVG could not be checked (workerUnavailable)", { fingerprint, reason: "workerUnavailable" }, "add the SVG again when media workers are available (fin status)");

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
 * principal, then an SVG's font families checked against the project's pins on `branch`, the
 * branch the asset will be added on (`fin` sends its target branch; default `main`).
 */
export function assetProbe(
  deps: AssetProbeDeps,
  principal: Principal | undefined,
  projectId: string,
  path: string,
  as?: "matte",
  branch?: string,
): Effect.Effect<Probe, FinError> {
  const probe = deps.probe ?? probeFor;
  const checks = deps.svgChecks;
  const templates = deps.templateChecks;
  // One stage for whichever kind the file turns out to be (the probe keeps an SVG's or a
  // template's bytes there, nothing for another kind); either checker's path will do.
  const stager = checks ?? templates;
  const stage = as === "matte" ? undefined : stager?.stagePath();
  const checked = (probed: Probe): Effect.Effect<Probe, FinError> => {
    if (probed.kind === "lottieTemplate") {
      if (templates === undefined || stage === undefined) return Effect.fail(templateUnchecked(probed.fingerprint, "workerUnavailable"));
      return Effect.as(templates.check(probed.fingerprint, stage), probed);
    }
    if (probed.kind !== "svg") return Effect.succeed(probed);
    if (checks === undefined || stage === undefined) return Effect.fail(noChecks(probed.fingerprint));
    return Effect.map(checks.check(probed.fingerprint, stage), (r) => ({
      ...probed,
      image: { width: r.size.width, height: r.size.height },
      ...(r.fonts.length === 0 ? {} : { svgFonts: r.fonts }),
    }));
  };
  const probed = Effect.andThen(
    deps.registry.ensure(projectId),
    Effect.flatMap(requireAbsolute("path", path), (p) =>
      Effect.flatMap(Effect.flatMap(probe(principal, deps.projects, projectId, p, as, stage), checked), (probed) => {
        if (probed.kind !== "svg" || (probed.svgFonts ?? []).length === 0) return Effect.succeed(probed);
        return Effect.flatMap(deps.registry.snapshot(projectId, branch ?? "main"), ({ project }) => {
          const missing = unpinnedSvgFonts(probed, project);
          return missing.length === 0 ? Effect.succeed(probed) : Effect.fail(svgFontsUnpinned(missing));
        });
      }).pipe(Effect.tap((probed) => deps.vetted?.noteProbe(principal, projectId, p, probed.fingerprint) ?? Effect.void)),
    ),
  );
  return stage === undefined || stager === undefined ? probed : Effect.ensuring(probed, Effect.promise(() => stager.discard(stage)));
}
