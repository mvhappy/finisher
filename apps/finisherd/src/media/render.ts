// `media.render` (6E plan Task 14; Decisions 9, 17, 19, 21; owner answers 6 (b), 10, 12): the RPC
// behind `fin render`. It reads the branch head once (the rev and the timelines), or takes the
// head the chain's policy read to measure the render's minutes (`ChainOptions.read`, #20: an
// agent's `where.minutesOver`, `agent/render-minutes.ts`), so a commit since cannot lengthen what
// the rule measured: that snapshot is the one rendered. It resolves
// - the timeline: the named one, else the project's first (its main timeline, as looks and
//   listens take it); a time that is not a rational is `INVALID_TIME`;
// - the template: a content pack's `@pub/pack:name` (`content.templateByRef`, copied into the
//   params with its pack, so the job replays without the pack), or a bare name through the
//   bundled-name step (P0 Task 8, `plugins/template-names.ts`: `@finisher/formats`' templates); with none
//   named, the timeline's aspect picks (9:16 → `social-9x16-1080p`, else `master-16x9-1080p`) and,
//   when this machine cannot produce that one (`EXPORT_TEMPLATE_UNSUPPORTED`), `av1-web`, each
//   through the same step (`pickTemplate`: none resolves, `NAME_UNQUALIFIED {reason: noDefault}`);
//   the answer says which it took and why (`picked`), by its qualified id as the report and the
//   hooks name it (Decided here 4). A named template is never switched (Decision 5);
// then runs the preflight at that rev (`media/preflight.ts`, the media cache naming the proxies
// of the missing originals, by the fingerprints of that snapshot). An agent's or an MCP
// principal's export is confined (review B1): its destination's real folder must lie inside the
// project's real folder, at the preflight and again at the commit (`confine: project`). A dry run answers `{preflight}` and fires nothing. A refusal fails
// with the first refusal's code (its exit code) and every refusal in `details.refusals`. Else
// `PreRender` fires (blocking; for every principal; `names: ["media.render"]`): a block, or a
// hook that times out or fails (it fails closed, `hooks/engine.ts`), is `HOOK_BLOCKED` and no job
// is submitted; its context reaches the caller's session. Then the job is submitted with the rev
// and the facts' digest the preflight checked (the kind's `prepare` re-checks them there), and
// the RPC answers `{job}` (`wait: false`, how `fin render` follows it) or waits for the export
// report. The params carry the timeline's resolution from the facts (the kind sizes its memory
// by it; `prepare` refuses one that is not the timeline's). `PostRender` is the kind's (`jobs/kinds/media.render.ts`).
import { actsForAgent, type FinError, isAgentSession, type JobOwner, type JobView, type Principal, type Session } from "@finisher/contracts";
import type { FormatTemplate, PreflightReport, RenderParams, RenderPurpose } from "@finisher/core-types";
import { renderFactsDigest } from "@finisher/fin-node";
import { Effect } from "effect";
import type { HeadRead } from "../chain/policy.ts";
import { finError, finErrorRaw } from "../errors.ts";
import { type HookAt, type HookEngine, hookBlockedError, type SessionNotices } from "../hooks/engine.ts";
import type { JobEngine } from "../jobs/api.ts";
import { MEDIA_RENDER } from "../jobs/kinds/media.render.ts";
import type { ProjectRegistryShape } from "../projects.ts";
import { type ExportPreflight, type ExportPreflightDeps, exportPreflightOf, type PackTemplates, type ResolvedTemplate, resolveTemplateRef } from "./preflight.ts";
import { extent, rational, show, type TimelineJson as TimelineItems } from "./look.ts";
import { renderWire } from "./wire-names.ts";
import { type BareTemplates, noDefault } from "../plugins/template-names.ts";
import { mixItems, renderReaders } from "./audio-readers.ts";
import { exportTables, sourceTables, tablesHost, withReaders } from "./table-memory.ts";

export type { PackTemplate } from "./preflight.ts";

/** How long a waiting call waits for the export (`fin render` does not wait: it follows the job). */
export const RENDER_WAIT_MS = 30 * 60_000;

/** The templates a bare `fin render` picks from (owner answer 12), by their bare names (fc §4.4 step 5). */
export const PICK_TALL = "social-9x16-1080p";
export const PICK_WIDE = "master-16x9-1080p";
export const PICK_FALLBACK = "av1-web";

export interface RenderRequest {
  readonly projectId: string;
  readonly branch?: string | undefined;
  readonly timeline?: string | undefined;
  readonly from?: string | undefined;
  readonly to?: string | undefined;
  readonly template?: string | undefined;
  readonly purpose?: RenderPurpose | undefined;
  readonly out?: string | undefined;
  readonly overwrite?: boolean | undefined;
  readonly dryRun?: boolean | undefined;
  readonly wait?: boolean | undefined;
}

/** `PreRender`'s side: the hook engine, the session port its context goes to, the agent sessions. */
export interface RenderHookPort {
  readonly engine: Pick<HookEngine, "fire">;
  readonly notices?: Pick<SessionNotices, "deliver">;
  readonly sessions?: { get(id: string): Session | undefined };
}

export interface RenderRpcDeps extends Omit<ExportPreflightDeps, "projects"> {
  readonly registry: Pick<ProjectRegistryShape, "ensure" | "resolveBranch" | "snapshot" | "onBranch" | "dirOf" | "rootsOf">;
  readonly engine: Pick<JobEngine, "submit" | "wait">;
  /** `@pub/pack:name` templates (`content.templateByRef`); absent: none. */
  readonly packs?: PackTemplates;
  /** The bundled-name step for bare template names (`plugins/template-names.ts`); absent: a bare name resolves to nothing. */
  readonly bare?: BareTemplates;
  /** Absent: no hooks (a server without the agent runtime). */
  readonly hooks?: RenderHookPort;
  /** The media cache's proxies, asked about the assets whose original is gone (named in the refusal, never used). */
  readonly proxyOf?: ProxyOf;
}

export interface RenderCaller {
  readonly owner: JobOwner;
  readonly principal: Principal;
}

/** Which template a request that named none took, and why (owner answer 12). */
export interface TemplatePick {
  readonly template: string;
  /** The aspect's template. */
  readonly wanted: string;
  /** `aspect`: the aspect's template is produced here; `unsupported`: it is not, so `av1-web`. */
  readonly reason: "aspect" | "unsupported";
  readonly aspect: "9:16" | "other";
  readonly why: string;
}

interface TimelineJson {
  readonly id: string;
  readonly resolution?: { readonly width: number; readonly height: number } | readonly [number, number];
}

/** A timeline's size, as either spelling of the model's `resolution`. */
function sizeOf(tl: TimelineJson): { width: number; height: number } | undefined {
  const r = tl.resolution;
  if (r === undefined) return undefined;
  return Array.isArray(r) ? { width: r[0] as number, height: r[1] as number } : (r as { width: number; height: number });
}

/** 9:16 to within one pixel (`|w − h·9/16| ≤ 1`), as the frame fit counts equal aspects. */
export const isTall = (s: { width: number; height: number } | undefined): boolean => s !== undefined && Math.abs(16 * s.width - 9 * s.height) <= 16;

/** The template as the report and the hooks name it: its pack's `@pub/pack:name` (a bare name only for a template with no pack). */
export const templateName = (r: ResolvedTemplate): string => (r.pack === undefined ? r.template.name : `${r.pack.id}:${r.template.name}`);

/** What [`pickTemplate`] needs: the timeline's aspect, the resolver and the preflight of a candidate. */
export interface PickRequest {
  readonly tall: boolean;
  readonly timeline: string;
  readonly resolve: (name: string) => Effect.Effect<ResolvedTemplate, FinError>;
  readonly preflightOf: (template: FormatTemplate) => Effect.Effect<ExportPreflight, FinError>;
}

/**
 * The template a request that named none takes (owner answer 12): the aspect's, else `av1-web`
 * when this machine cannot produce it, each resolved through the bundled-name step. A default
 * that does not resolve (the pack disabled) is `NAME_UNQUALIFIED {kind, reason: noDefault}` with
 * the step's fix: no kernel template stands in (fc §2.5).
 */
export function pickTemplate(req: PickRequest): Effect.Effect<{ resolved: ResolvedTemplate; pf: ExportPreflight; picked: TemplatePick }, FinError> {
  return Effect.gen(function* () {
    const take = (name: string) => Effect.mapError(req.resolve(name), (e) => noDefault(e, name));
    const aspect = req.tall ? "9:16" : "other";
    const named = req.tall ? "9:16" : "not 9:16";
    let resolved = yield* take(req.tall ? PICK_TALL : PICK_WIDE);
    const wanted = templateName(resolved);
    let pf = yield* req.preflightOf(resolved.template);
    const unsupported = pf.report.refusals.some((r) => r.code === "EXPORT_TEMPLATE_UNSUPPORTED");
    if (unsupported) {
      resolved = yield* take(PICK_FALLBACK);
      pf = yield* req.preflightOf(resolved.template);
    }
    const template = templateName(resolved);
    const picked: TemplatePick = unsupported
      ? { template, wanted, reason: "unsupported", aspect, why: `no template named: timeline ${req.timeline} is ${named}, so ${wanted}, which this machine cannot produce (it needs the codec plugin), so ${template}` }
      : { template, wanted, reason: "aspect", aspect, why: `no template named: timeline ${req.timeline} is ${named}, so ${wanted}` };
    return { resolved, pf, picked };
  });
}

/** Every refusal of `report` as one error: the first's code, message and fix, all of them listed. */
export function refusalError(report: PreflightReport): FinError {
  const [first, ...rest] = report.refusals;
  if (first === undefined) return finError("INTERNAL", "a preflight refusal without a refusal", {});
  const more = rest.length === 0 ? "" : ` (and ${rest.length} more: ${rest.map((r) => r.code).join(", ")})`;
  const details = typeof first.details === "object" && first.details !== null ? first.details : {};
  return finErrorRaw(first.code, `${first.message}${more}`, { ...details, refusals: report.refusals, warnings: report.warnings }, first.fix);
}

/** Whether the media cache holds a current `1080` proxy of an asset's content (by its model fingerprint), serving `projectId`. */
export type ProxyOf = (projectId: string, fingerprint: string) => Effect.Effect<boolean, FinError>;

/** [`ProxyOf`] over the media cache (`currentProxy`); a failed lookup names none. */
export function cacheProxyOf(cache: () => { currentProxy(fingerprint: string, projects: ReadonlyArray<string>): Promise<unknown> } | undefined): ProxyOf {
  return (projectId, fingerprint) => Effect.promise(async () => (await cache()?.currentProxy(fingerprint, [projectId]).catch(() => null)) != null);
}

/** Principals whose export is confined to their project's folder (review B1); a person's is not (Decision 17). */
export const confinedPrincipal = actsForAgent;

function resultOf(job: JobView): Effect.Effect<unknown, FinError> {
  // The stored report under the answers' names (#571, #771), as `fin render --json` names it.
  if (job.state === "succeeded") return Effect.succeed(renderWire(job.result));
  const e = job.error;
  return Effect.fail(e == null ? finError("JOB_FAILED", `the export ended ${job.state}`, { job: job.id, state: job.state }) : finErrorRaw(e.code, e.message, e.details, e.fix));
}

/**
 * `media.render`. Errors: `PROJECT_NOT_FOUND`, `BRANCH_NOT_FOUND`, `NOT_FOUND` (the timeline, the
 * template), `NAME_UNQUALIFIED` (a bare template name or the default), 8A's pack codes, `INVALID_TIME`, `INVALID_RANGE`, `REV_UNAVAILABLE`, any refusal of
 * the preflight (with `details.refusals`), `HOOK_BLOCKED`, then the job's own. `read`: the head
 * the chain's policy read for this call (#20), rendered instead of the head read again, up to the
 * end measured there when the call sent no `to`.
 */
export function render(deps: RenderRpcDeps, caller: RenderCaller, req: RenderRequest, read?: HeadRead): Effect.Effect<unknown, FinError> {
  return Effect.gen(function* () {
    yield* deps.registry.ensure(req.projectId);
    // The policy resolved this payload's branch and read its head: that read is the render's
    // (the same project and the reference as sent; any other read is not this call's).
    const pinned = read !== undefined && read.projectId === req.projectId && read.ref === (req.branch ?? "main") ? read : undefined;
    const branch = pinned?.branch ?? (yield* deps.registry.resolveBranch(req.projectId, req.branch ?? "main"));
    const snap = pinned?.snapshot ?? (yield* deps.registry.snapshot(req.projectId, branch));
    const timelines = ((snap.project as { timelines?: ReadonlyArray<TimelineJson> } | null)?.timelines ?? []) as ReadonlyArray<TimelineJson>;
    const tl = req.timeline === undefined ? timelines[0] : timelines.find((t) => t.id === req.timeline);
    if (tl === undefined) {
      const what = req.timeline ?? "(first)";
      return yield* Effect.fail(finError("NOT_FOUND", `timeline ${what} does not exist`, { id: what, kind: "timeline", known: timelines.map((t) => t.id) }, "use the id of an existing timeline"));
    }
    for (const [field, v] of [["from", req.from], ["to", req.to]] as const) {
      if (v !== undefined && rational(v) === undefined) {
        return yield* Effect.fail(finError("INVALID_TIME", `${field} ${JSON.stringify(v)} is not a rational number of seconds`, { field, value: v }, 'send seconds as "12" or "1001/30000"'));
      }
    }
    // A pinned render without `to` ends where the policy measured it: the timeline's end in the
    // pinned snapshot. The facts are read by rev, and a rev can name another state after a
    // rewind (4B's import reuses revs), so the range is never left to the end the facts find.
    const to = req.to ?? (pinned === undefined ? undefined : show(extent(tl as unknown as TimelineItems)));
    const purpose: RenderPurpose = req.purpose ?? "export";
    const confine = confinedPrincipal(caller.principal);
    // The proxies by the model's fingerprints in the snapshot read above, at the rev the facts are read at.
    const assets = ((snap.project as { assets?: Record<string, { fingerprint?: string }> } | null)?.assets ?? {}) as Record<string, { fingerprint?: string }>;
    const proxyOf = deps.proxyOf;
    const proxies =
      proxyOf === undefined
        ? deps.proxies
        : (projectId: string, _branch: string, gone: ReadonlyArray<string>) =>
            Effect.filter(gone, (a) => {
              const fp = assets[a]?.fingerprint;
              return fp === undefined ? Effect.succeed(false) : proxyOf(projectId, fp);
            });
    const preflightOf = (template: FormatTemplate): Effect.Effect<ExportPreflight, FinError> =>
      exportPreflightOf(
        { ...deps, projects: deps.registry, ...(proxies === undefined ? {} : { proxies }) },
        { projectId: req.projectId, branch, timeline: tl.id, from: req.from, to, rev: snap.rev, template, purpose, out: req.out, overwrite: req.overwrite, confine, assets },
      );

    // The template (owner answers 6 (b) and 12).
    let resolved: ResolvedTemplate;
    let pf: ExportPreflight;
    let picked: TemplatePick | undefined;
    const resolve = (name: string) => resolveTemplateRef(name, deps.packs, deps.bare);
    if (req.template !== undefined) {
      resolved = yield* resolve(req.template);
      pf = yield* preflightOf(resolved.template);
    } else {
      ({ resolved, pf, picked } = yield* pickTemplate({ tall: isTall(sizeOf(tl)), timeline: tl.id, resolve, preflightOf }));
    }
    const said = picked === undefined ? {} : { picked };
    if (req.dryRun === true) return { preflight: pf.report, ...said };
    if (pf.report.refusals.length > 0) return yield* Effect.fail(refusalError(pf.report));

    const facts = pf.facts.render;
    const name = templateName(resolved);
    // `PreRender` (Decision 19): after the preflight passed, before anything is submitted.
    if (deps.hooks !== undefined) {
      const p = caller.principal;
      const session = isAgentSession(p) ? deps.hooks.sessions?.get(p.id) : undefined;
      const at: HookAt = { projectId: req.projectId, principal: p, ...(session === undefined ? {} : { session }), names: [MEDIA_RENDER] };
      const payload = { projectId: req.projectId, timeline: facts.timeline, branch, rev: facts.rev, range: { from: facts.range.from, to: facts.range.to }, template: name, purpose, destination: pf.destination.file, dryRun: false };
      const out = yield* deps.hooks.engine.fire("PreRender", at, payload);
      if (out.blocked !== undefined) return yield* Effect.fail(hookBlockedError("PreRender", out.blocked));
      if (out.context !== undefined) deps.hooks.notices?.deliver(at, "PreRender", out);
    }
    const params: RenderParams = {
      projectId: req.projectId,
      branch,
      rev: facts.rev,
      factsDigest: renderFactsDigest(facts),
      timeline: facts.timeline,
      // The timeline's size at `rev`: the job's memory rule reads it, `prepare` checks it.
      resolution: { width: facts.resolution.width, height: facts.resolution.height },
      // And its rate: the commit hook's bound counts the range's frames at it (below 1 fps too).
      rate: facts.range.rate,
      from: facts.range.from,
      to: facts.range.to,
      template: resolved.template,
      ...(resolved.pack === undefined ? {} : { pack: resolved.pack }),
      purpose,
      outName: "export.mp4",
      ...(req.out === undefined ? {} : { out: req.out }),
      ...(req.overwrite === true ? { overwrite: true } : {}),
      // An agent's or an MCP principal's: the commit holds the destination inside the project again.
      ...(confine ? { confine: "project" as const } : {}),
    };
    // Its sources' sample counts, and its export's, for the job's memory preflight (#224).
    const [lo, hi] = [rational(facts.range.from), rational(facts.range.to)];
    const secs = (r: { n: bigint; d: bigint }): number => Number(r.n) / Number(r.d);
    const readers = lo === undefined || hi === undefined ? new Map<string, number>() : renderReaders(mixItems(timelines, tl, secs(lo), secs(hi)), secs(lo));
    const tables = tablesHost([
      // A source's audio readers are its pool's; one the mix does not play (a picture only) has none.
      ...facts.refs.assets.map((id) => withReaders(sourceTables(Object.hasOwn(assets, id) ? assets[id] : undefined, id), readers.get(id) ?? 0)),
      exportTables(facts.range.frames, facts.range.samples),
    ]);
    const job = yield* deps.engine.submit(caller.owner, { kind: MEDIA_RENDER, params, project: req.projectId, ...(tables === undefined ? {} : { host: tables }) });
    // The job by its id (#571 item 4), and its state for the follow's first line.
    if (req.wait === false) return { job: job.id, state: job.state, ...said };
    const [done] = yield* deps.engine.wait([job.id], { timeoutMs: RENDER_WAIT_MS }).pipe(
      Effect.mapError((e) => (e.code === "WAIT_TIMEOUT" ? finError(e.code, e.message, { ...(e.details as object), job: job.id }, "the export keeps running: fin wait <job>") : e)),
    );
    const result = yield* resultOf(done as JobView);
    return { ...(result as object), ...said };
  });
}
