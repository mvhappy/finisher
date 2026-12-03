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
// that cannot run `TEMPLATE_UNCHECKED` (the commit gate asks the same kept verdict). 7G Task 10:
// the limits come first (`ASSET_TOO_LARGE`, `ASSET_TYPE_UNSUPPORTED`; a placed copy's and a linked
// file's apart, #869), and `place: true` places a
// workspace file into `assets/` (`agent/workspace/place.ts`) instead of linking it. Arch D40: the
// answer names the file's `location` (the root the server chose, `media/vetted.ts` `noteProbe`)
// and echoes its canonical `path` for display; a file name no location can hold fails the probe
// (`INVALID_REQUEST {field: "path"}`: rename the file). Remote ingest (plan 2026-11-28 Task 7): a
// linked file an upload placed, unchanged since (`ingestHash`), answers the upload's hash at any
// size, so its add needs no `media.hash` job.
import { join } from "node:path";
import type { AssetProbeAnswer, FinError, Principal, Probe } from "@finisher/contracts";
import type { LimitUse } from "@finisher/contracts/limits";
import { Effect } from "effect";
import type { ChainProjects } from "./chain/resolve.ts";
import { finError } from "./errors.ts";
import { requireAbsolute } from "./paths.ts";
import type { SvgChecks } from "./media/svg-check.ts";
import { MEDIA_PROBE_WAIT_MS, type MediaProbeWorker } from "./media/probe-worker.ts";
import { deadlineIn } from "./media/deadline.ts";
import { type TemplateChecks, templateUnchecked } from "./media/template-check.ts";
import { locationOf } from "./media/roots.ts";
import type { ProbedFile, VettedOriginals } from "./media/vetted.ts";
import { assetLimits, probeFor, probeLimit } from "./probe.ts";
import { LOCAL } from "./principal.ts";
import { type PlaceDeps, placeDir, placeWorkspaceFile, workspaceTarget } from "./agent/workspace/place.ts";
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
  /** 7G Task 10: placing a workspace file (`place: true`); absent: every file is linked. */
  readonly place?: PlaceDeps;
  /** MEDIAIO-2 part 2: the cold `media.probe` of a file over the in-process sample limit; absent: that limit's `MEDIA_LIMIT` stands. */
  readonly mediaProbes?: MediaProbeWorker;
  /** The deadline of a probe that may hand off (tests); default [`MEDIA_PROBE_WAIT_MS`]. */
  readonly mediaProbeWaitMs?: number;
  /** Remote ingest's hash of a file it placed in the project, while its stat and `fp2` are the placement's (`IngestApi.placedHash`). */
  readonly ingestHash?: (projectId: string, path: string, fingerprint: string) => Promise<string | undefined>;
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
  return finError("FONT_UNPINNED", `the SVG's text uses ${families.join(", ")}, which no font pin of the project provides`, { families: [...families] }, fix);
}

/**
 * The `asset.probe` handler's work: the project opened, the path checked, the limits checked
 * (7G Decision 10, before anything probes or copies the file), the probe for the principal, then
 * an SVG's font families checked against the project's pins on `branch`, the branch the asset
 * will be added on (`fin` sends its target branch; default `main`). With `place` (7G Decision 9)
 * a file under the project's `workspace/` is placed into `assets/` and the staged copy is what is
 * probed and checked (`agent/workspace/place.ts`); any other file is linked where it lies.
 */
export function assetProbe(
  deps: AssetProbeDeps,
  principal: Principal | undefined,
  projectId: string,
  path: string,
  as?: "matte",
  branch?: string,
  place?: true,
): Effect.Effect<AssetProbeAnswer, FinError> {
  const probe = deps.probe ?? probeFor;
  const checks = deps.svgChecks;
  const templates = deps.templateChecks;
  // One stage for whichever kind the file turns out to be (the probe keeps an SVG's or a
  // template's bytes there, nothing for another kind); either checker's path will do.
  const stager = checks ?? templates;
  const checked = (probed: Probe, stage: string | undefined, at: string, use: LimitUse): Effect.Effect<Probe, FinError> => {
    const over = probeLimit(probed, at, use);
    if (over !== undefined) return Effect.fail(over);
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
  const pinned = (probed: Probe): Effect.Effect<Probe, FinError> => {
    if (probed.kind !== "svg" || (probed.svgFonts ?? []).length === 0) return Effect.succeed(probed);
    return Effect.flatMap(deps.registry.snapshot(projectId, branch ?? "main"), ({ project }) => {
      const missing = unpinnedSvgFonts(probed, project);
      return missing.length === 0 ? Effect.succeed(probed) : Effect.fail(svgFontsUnpinned(missing));
    });
  };
  // The probe of `file` for `who`, with a stage of its own for the check workers, within the
  // limits of a placed copy or a linked file (`use`, #869).
  const probedWithStage = (who: Principal | undefined, file: string, use: LimitUse): Effect.Effect<Probe, FinError> => {
    const stage = as === "matte" ? undefined : stager?.stagePath();
    // One deadline over the in-process probe (its wait for a parse permit) and a worker probe
    // after it (review S2): the wait `fin` reads `asset.probe` with.
    const worker = deps.mediaProbes === undefined ? undefined : { probes: deps.mediaProbes, deadline: deadlineIn(deps.mediaProbeWaitMs ?? MEDIA_PROBE_WAIT_MS) };
    const run = Effect.flatMap(Effect.flatMap(probe(who, deps.projects, projectId, file, as, stage, worker), (p) => checked(p, stage, file, use)), pinned);
    return stage === undefined || stager === undefined ? run : Effect.ensuring(run, Effect.promise(() => stager.discard(stage)));
  };
  // A file an upload placed takes its hash (the probe reads whole only files of at most 256 MiB).
  const ingestHash = deps.ingestHash;
  const uploaded = (probed: Probe, p: string): Effect.Effect<Probe> =>
    ingestHash === undefined || probed.contentHash !== undefined
      ? Effect.succeed(probed)
      : Effect.map(Effect.promise(() => ingestHash(projectId, p, probed.fingerprint).catch(() => undefined)), (h) => (h === undefined ? probed : { ...probed, contentHash: h }));
  // The probe joins the ledger, and its answer names where the file is (arch D40).
  const located = <A extends AssetProbeAnswer>(probed: A, p: string): Effect.Effect<AssetProbeAnswer, FinError> =>
    Effect.map(deps.vetted?.noteProbe(principal, projectId, p, probed.fingerprint) ?? Effect.succeed<ProbedFile | undefined>(undefined), (f) =>
      f === undefined ? probed : { ...probed, path: f.path, location: locationOf(f.root) },
    );
  return Effect.andThen(
    deps.registry.ensure(projectId),
    Effect.flatMap(requireAbsolute("path", path), (p) =>
      Effect.flatMap(Effect.promise(async () => {
        const dir = place === true && deps.place !== undefined ? await placeDir(deps.place, projectId) : undefined;
        return dir === undefined ? undefined : { dir, target: await workspaceTarget(dir, p) };
      }), (w): Effect.Effect<AssetProbeAnswer, FinError> => {
        if (w?.target !== undefined && deps.place !== undefined) {
          // The staged copy is the server's own file: probed as the server (no roots), never the workspace file.
          const placing = placeWorkspaceFile(deps.place, projectId, w.dir, w.target, (staged) => probedWithStage(LOCAL, staged, "placed"));
          return Effect.flatMap(placing, (a) => located(a, join(w.dir, a.placed!.path)));
        }
        // Suspended: no stage is made and nothing probes the file until the limits pass.
        const linked = Effect.andThen(assetLimits(principal, deps.projects, projectId, p), Effect.suspend(() => probedWithStage(principal, p, "linked")));
        return Effect.flatMap(Effect.flatMap(linked, (probed) => uploaded(probed, p)), (probed) => located(probed, p));
      }),
    ),
  );
}
