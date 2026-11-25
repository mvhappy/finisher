// A look's wait for a template's size class (#238, owner 2026-11-23: "the first look or export at a
// larger size re-checks the template at that size, bounded by the budget"). Only the worker knows
// a template's raster (the ladder of Decision 13), so a `media.look` or `media.previewFrames`
// worker meeting a class its listed verdicts neither pass nor refuse asks the host
// (`media.templateSizeCheck {fingerprint, blake3, side}`, fin-workers' `lottie_sizes.rs`), and
// the host:
// - finds the template in the job's own `in/manifest.json` (in the job's directory for this
//   attempt: a warm job's visits its worker's) and its original through the job's binding (the
//   path is the host's, never the worker's): anything else answers `{}`;
// - answers at once when the bytes' kept verdicts already cover the class, or when the pass
//   listed for the fingerprint is of other bytes than the worker's (`{}`);
// - else starts that class's check through the looks' queue (`ensure(fp, path, side)`: the base
//   first when there is none, joined and backed off as a look's check, never queued twice) and
//   waits for it at most `templateSizeWaitMs`: half the job's own time limit, less what the job
//   has used, so the rest of the job keeps the other half;
// - answers the verdicts it then holds for those bytes (`{checked: TemplateChecked}`): the worker
//   draws the template when they cover the class and skips it `sizeUnchecked` otherwise, and the
//   job's `in/template-checks.json` gets them in place of the entry the look started with, so the
//   job directory says what the look drew with (`fin-workers media --replay` asks no host). A check
//   still running at the wait's end goes on; the job's end asks for it again
//   (`noteTemplateSizeSkips`), which joins it.
// Every failure answers `{}` (the worker skips as before); only a malformed call fails.
import { join } from "node:path";
import { FinError } from "@finisher/contracts";
import type { RenderManifest, TemplateChecked, TemplateChecks as TemplateChecksFile } from "@finisher/core-types";
import { Effect } from "effect";
import { randomUUID } from "node:crypto";
import { readFile, rename, writeFile } from "node:fs/promises";
import type { CallCtx, OnCall } from "../jobs/kinds.ts";
import { readBinding } from "../jobs/materialiser.ts";
import type { TemplateChecks } from "./template-check.ts";
import { isSizeClass } from "./template-size-check.ts";

/** The host call (`lottie_sizes.rs`' `SIZE_CALL`). */
export const TEMPLATE_SIZE_CALL = "media.templateSizeCheck";

export interface TemplateSizeWaitDeps {
  readonly checks: Pick<TemplateChecks, "ensure" | "passing">;
  /** The kinds whose workers may ask, each with its time limit (s). */
  readonly kinds: Readonly<Record<string, number>>;
  /** Tests' clock. */
  readonly now?: () => number;
}

/** How long a job that started at `startedAt` (unix ms) and may run `timeoutS` waits for a class now. */
export function templateSizeWaitMs(timeoutS: number, startedAt: number | undefined, now: number): number {
  const total = timeoutS * 1000;
  const used = startedAt === undefined ? 0 : Math.max(0, now - startedAt);
  return Math.max(0, total / 2 - used);
}

const invalid = (why: string, details: Record<string, unknown> = {}): FinError =>
  new FinError({ code: "INVALID_REQUEST", message: `${TEMPLATE_SIZE_CALL}: ${why}`, details: { method: TEMPLATE_SIZE_CALL, ...details } });

const HEX64 = /^[0-9a-f]{64}$/;

/** The call's params, or why they are refused. */
function decode(params: unknown): { fingerprint: string; blake3: string; side: number } | string {
  const p = (params ?? {}) as { fingerprint?: unknown; blake3?: unknown; side?: unknown };
  if (typeof p.fingerprint !== "string" || p.fingerprint.length === 0 || p.fingerprint.length > 256) return "fingerprint";
  if (typeof p.blake3 !== "string" || !HEX64.test(p.blake3)) return "blake3";
  if (!isSizeClass(p.side)) return "side";
  return { fingerprint: p.fingerprint, blake3: p.blake3, side: p.side };
}

/** Whether `c` passes or refuses the class `side`. */
const decided = (c: TemplateChecked, side: number): boolean => (c.side ?? 0) >= side || (c.refused != null && c.refused.side <= side);

const sleep = (ms: number): { done: Promise<void>; stop: () => void } => {
  let timer: ReturnType<typeof setTimeout> | undefined;
  const done = new Promise<void>((r) => {
    timer = setTimeout(r, ms);
  });
  return { done, stop: () => clearTimeout(timer) };
};

/** The answer to one call (module docs). */
async function answer(deps: TemplateSizeWaitDeps, ctx: CallCtx, timeoutS: number, q: { fingerprint: string; blake3: string; side: number }): Promise<{ checked?: TemplateChecked }> {
  const ours = (c: TemplateChecked | undefined) => (c?.blake3 === q.blake3 ? { checked: c } : {});
  const now = await deps.checks.passing(q.fingerprint);
  if (now === undefined || now.blake3 !== q.blake3) return {};
  if (decided(now, q.side)) return { checked: now };
  if (ctx.jobDir === undefined) return {};
  const inDir = join(ctx.jobDir, "in");
  const manifest = JSON.parse(await readFile(join(inDir, "manifest.json"), "utf8")) as RenderManifest;
  const a = manifest.assets.find((x) => x.kind === "lottieTemplate" && x.fingerprint === q.fingerprint);
  const original = a === undefined ? undefined : (await readBinding(inDir)).file(a.input);
  if (original === undefined) return {};
  const wait = templateSizeWaitMs(timeoutS, ctx.job.startedAt, (deps.now ?? Date.now)());
  const timer = sleep(wait);
  await Promise.race([deps.checks.ensure(q.fingerprint, original.path, q.side), timer.done]);
  timer.stop();
  const after = ours(await deps.checks.passing(q.fingerprint));
  // A list that cannot be rewritten leaves a replay of the job to skip the layer; the look draws.
  if (after.checked !== undefined) await record(inDir, after.checked).catch(() => undefined);
  return after;
}

/** `checked` in place of its fingerprint's entry of the job's `in/template-checks.json` (module docs). */
async function record(inDir: string, checked: TemplateChecked): Promise<void> {
  const path = join(inDir, "template-checks.json");
  const file = JSON.parse(await readFile(path, "utf8")) as TemplateChecksFile;
  const checks = file.checks.map((c) => (c.fingerprint === checked.fingerprint ? checked : c));
  const tmp = `${path}.${randomUUID()}.tmp`;
  await writeFile(tmp, JSON.stringify({ ...file, checks } satisfies TemplateChecksFile), { mode: 0o600 });
  await rename(tmp, path);
}

/** The `media` family's host calls (`FamilySpec.onCall`): `media.templateSizeCheck`. */
export function templateSizeOnCall(deps: TemplateSizeWaitDeps): OnCall {
  return (ctx, method, params) => {
    if (ctx.role !== "worker" || method !== TEMPLATE_SIZE_CALL) return Effect.fail(invalid(`no host call ${method}`, { called: method }));
    const timeoutS = deps.kinds[ctx.job.kind];
    if (timeoutS === undefined) return Effect.fail(invalid(`not a call of ${ctx.job.kind}`, { kind: ctx.job.kind }));
    const q = decode(params);
    if (typeof q === "string") return Effect.fail(invalid(`params.${q} is not valid`, { field: q }));
    return Effect.promise(() => answer(deps, ctx, timeoutS, q).catch(() => ({})));
  };
}
