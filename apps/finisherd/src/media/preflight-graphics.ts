// The export preflight's graphic checks (6E Task 19; sub-project 6 spec §11.1, #238): what a
// render would refuse mid-job about a Lottie template or an SVG, decided before it is submitted.
//
// - **Templates.** Each `lottieTemplate` the range reaches whose original is the model's (the
//   others are refused by the originals checks) is staged from its original (`probe`, under the
//   originals' limiter) and checked directly, never behind looks: the base check
//   (`TemplateChecks.check`), then, when its layers' largest raster in this export
//   (`exportTemplateSides`: the facts' `fit × S` bound with the export's output, the ladder and
//   `template_size_class`) is above the base side, `checkSized` at that class. A refusal is
//   `TEMPLATE_INVALID {asset, reason}` (`side` too when the sized check refused); a check that
//   cannot run or does not end in time `TEMPLATE_UNCHECKED`. The worker's question to the host
//   (`media.templateSizeCheck`, answered directly for a render) stays the backstop when a frame
//   needs a class this bound missed.
// - **SVGs.** An `svg` original without a kept pass of its fingerprint (`SvgChecks.passing`) is
//   staged and checked (`SvgChecks.check`, faceless) under the same deadline: its refusal is the
//   check's own code (`SVG_UNSAFE`, `SVG_INVALID`); a check that cannot run or ends late is
//   `LAYER_UNAVAILABLE {reason: svgUnchecked, asset, retryable}`. A pass converted with other
//   faces than the project pins (`otherFaces`, `faceMissing`, `facesRefused`) is left to the
//   worker's skip, which still refuses the export.
// - **One deadline** (`TEMPLATE_CHECK_WAIT_MS` unless given) over every check, so the preflight
//   never waits the sum of them.
import type { FinError } from "@finisher/contracts";
import type { FormatTemplate, LayerFact, RenderFacts } from "@finisher/core-types";
import { exportTemplateSides, probe } from "@finisher/fin-node";
import { Effect } from "effect";
import { toFinError } from "../errors.ts";
import { type Deadline, deadlineIn, within } from "./deadline.ts";
import { ORIGINAL_FS } from "./original-fs.ts";
import { type RootsSource, assetPath, rootsOfProject } from "./roots.ts";
import type { SvgChecks } from "./svg-check.ts";
import { TEMPLATE_CHECK_WAIT_MS, type TemplateChecks, templateUnchecked } from "./template-check.ts";
import { TEMPLATE_BASE_SIDE } from "./template-size-check.ts";

export interface PreflightGraphicsDeps {
  readonly templateChecks?: Pick<TemplateChecks, "stagePath" | "discard" | "check" | "checkSized">;
  readonly svgChecks?: Pick<SvgChecks, "stagePath" | "discard" | "check" | "passing">;
  /** The one deadline over every check (`TEMPLATE_CHECK_WAIT_MS`; tests shorten it). */
  readonly waitMs?: number;
  /** Stages an original's bytes (`probe(path, stage)`; tests stub it). */
  readonly stage?: (path: string, stage: string) => Promise<string>;
}

export interface PreflightGraphicsRequest {
  readonly projectId: string;
  /** The project's asset records at the rev the facts were read at. */
  readonly assets: Readonly<Record<string, unknown>>;
  readonly render: RenderFacts;
  readonly template: FormatTemplate;
}

/** The originals of `kind` the range reaches whose file is the model's. */
function checkable(render: RenderFacts, kind: string): string[] {
  return render.originals.filter((o) => o.kind === kind && o.state === "ok" && o.fingerprintMatches === true).map((o) => o.asset);
}

/** The range's items reading `asset`, in id order. */
const itemsOf = (render: RenderFacts, asset: string): string[] =>
  render.refs.items
    .filter((i) => i.assets.includes(asset))
    .map((i) => i.item)
    .sort();

const fingerprintOf = (a: unknown): string | undefined => {
  const fp = (a as { fingerprint?: unknown } | null)?.fingerprint;
  return typeof fp === "string" ? fp : undefined;
};

/** A verdict as the facts' row for `asset`, naming its first item and every one. */
function fact(code: string, asset: string, items: ReadonlyArray<string>, details: object): LayerFact {
  return { code, asset, ...(items[0] === undefined ? {} : { item: items[0] }), details: { ...details, asset, ...(items.length > 1 ? { items } : {}) } };
}

/** The verdicts of the range's templates and SVGs for this export (module docs); none when every one passes. */
export function graphicFacts(deps: PreflightGraphicsDeps, roots: RootsSource, req: PreflightGraphicsRequest): Effect.Effect<LayerFact[]> {
  return Effect.gen(function* () {
    const templates = checkable(req.render, "lottieTemplate");
    const svgs = checkable(req.render, "svg");
    if (templates.length === 0 && svgs.length === 0) return [];
    const deadline = deadlineIn(deps.waitMs ?? TEMPLATE_CHECK_WAIT_MS);
    const projectRoots = rootsOfProject(roots, req.projectId);
    const stageFrom = deps.stage ?? probe;
    /** `asset`'s bytes staged at a fresh path of `stagePath`, and the probe's fingerprint and kind. */
    const staged = (asset: string, stagePath: () => string | undefined): Effect.Effect<{ stage: string; kind?: string; fingerprint?: string } | undefined> =>
      Effect.promise(async () => {
        const path = assetPath(req.assets[asset], projectRoots);
        const stage = stagePath();
        if (path === undefined || stage === undefined) return undefined;
        const probed = await ORIGINAL_FS.call(path, () => stageFrom(path, stage), { kind: "probe" }).then(
          (text) => JSON.parse(text) as { kind?: string; fingerprint?: string },
          () => undefined,
        );
        return probed === undefined ? { stage } : { stage, ...probed };
      });
    const out: LayerFact[] = [];
    const checks = deps.templateChecks;
    const sides = templates.length === 0 ? [] : exportTemplateSides(req.render, req.template);
    for (const asset of templates) {
      const fingerprint = fingerprintOf(req.assets[asset]);
      if (fingerprint === undefined) continue;
      const side = sides.find((s) => s.asset === asset)?.side ?? TEMPLATE_BASE_SIDE;
      const items = sides.find((s) => s.asset === asset)?.items ?? itemsOf(req.render, asset);
      const at = side > TEMPLATE_BASE_SIDE ? { side } : {};
      const failed = yield* templateVerdict(checks, staged, asset, fingerprint, side, deadline);
      if (failed !== undefined) {
        const d = (failed.details ?? {}) as Record<string, unknown>;
        const keep = failed.code === "TEMPLATE_INVALID" ? { reason: d.reason, ...(d.side === undefined ? {} : { side: d.side }) } : { reason: d.reason, ...at, retryable: true };
        out.push(fact(failed.code, asset, items, { fingerprint, ...keep }));
      }
    }
    const svg = deps.svgChecks;
    for (const asset of svgs) {
      const fingerprint = fingerprintOf(req.assets[asset]);
      if (fingerprint === undefined) continue;
      const items = itemsOf(req.render, asset);
      const unchecked = () => fact("LAYER_UNAVAILABLE", asset, items, { reason: "svgUnchecked", retryable: true });
      if (svg === undefined) {
        out.push(unchecked());
        continue;
      }
      if ((yield* Effect.promise(() => svg.passing(fingerprint).catch(() => undefined))) !== undefined) continue;
      const s = yield* staged(asset, () => svg.stagePath());
      if (s?.fingerprint !== fingerprint) {
        if (s !== undefined) yield* Effect.promise(() => svg.discard(s.stage));
        out.push(unchecked());
        continue;
      }
      const ended = yield* within(
        Effect.match(svg.check(fingerprint, s.stage), { onSuccess: () => undefined, onFailure: (e: FinError) => e }),
        deadline,
        () => Effect.succeed("late" as const),
      ).pipe(Effect.ensuring(Effect.promise(() => svg.discard(s.stage))));
      if (ended === undefined) continue;
      if (ended !== "late" && (ended.code === "SVG_UNSAFE" || ended.code === "SVG_INVALID")) {
        out.push(fact(ended.code, asset, items, { fingerprint, ...((ended.details ?? {}) as object) }));
      } else out.push(unchecked());
    }
    return out;
  });
}

/** The base check, then `checkSized` above the base side, of `asset`'s staged bytes: the failure, or none. */
function templateVerdict(
  checks: PreflightGraphicsDeps["templateChecks"],
  staged: (asset: string, stagePath: () => string | undefined) => Effect.Effect<{ stage: string; kind?: string; fingerprint?: string } | undefined>,
  asset: string,
  fingerprint: string,
  side: number,
  deadline: Deadline,
): Effect.Effect<FinError | undefined> {
  return Effect.gen(function* () {
    if (checks === undefined) return templateUnchecked(fingerprint, "workerUnavailable", undefined, asset);
    const s = yield* staged(asset, () => checks.stagePath());
    if (s === undefined) return templateUnchecked(fingerprint, "workerUnavailable", undefined, asset);
    // Not the bytes the project names (changed since the facts were read): no verdict of them.
    if (s.kind !== "lottieTemplate" || s.fingerprint !== fingerprint) {
      yield* Effect.promise(() => checks.discard(s.stage));
      return templateUnchecked(fingerprint, "failed", undefined, asset);
    }
    const run: Effect.Effect<unknown, FinError> = side > TEMPLATE_BASE_SIDE ? checks.checkSized(fingerprint, s.stage, side, asset, deadline) : checks.check(fingerprint, s.stage, asset, deadline);
    return yield* Effect.match(run, { onSuccess: () => undefined, onFailure: (e: FinError) => e }).pipe(
      Effect.catchDefect((d) => {
        const e = toFinError(d);
        return Effect.succeed(templateUnchecked(fingerprint, "failed", { code: e.code, message: e.message, details: e.details }, asset));
      }),
      Effect.ensuring(Effect.promise(() => checks.discard(s.stage))),
    );
  });
}
