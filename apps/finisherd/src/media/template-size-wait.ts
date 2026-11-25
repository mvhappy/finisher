// A look's wait for a template's size class (#238, owner 2026-11-23: "the first look or export at a
// larger size re-checks the template at that size, bounded by the budget"). Only the worker knows
// a template's raster (the ladder of Decision 13), so a `media.look` or `media.previewFrames`
// worker meeting a class its listed verdicts neither pass nor refuse asks the host
// (`media.templateSizeCheck {fingerprint, blake3, side}`, fin-workers' `lottie_sizes.rs`), and
// the host:
// - trusts only what it recorded for the job at `prepare` (`LookTemplateJobs`, from
//   `writeLookTemplateChecks`: the list it wrote, and each listed template's original as the
//   binding placed it), never the job directory, which a warm worker can write while it runs;
//   a fingerprint it did not list, or other bytes than its listed pass's, answer `{}`;
// - answers at once when the bytes' kept verdicts already cover the class;
// - else starts that class's check through the looks' queue (`ensure(fp, path, side)`: the base
//   first when there is none, joined and backed off as a look's check, never queued twice) and
//   waits for it at most `templateSizeWaitMs`: half the job's own time limit less what it has
//   used, and never more than half its stall limit (the worker reports progress before and after
//   the call, so the job is not taken for stalled);
// - answers the verdicts it then holds for those bytes (`{checked: TemplateChecked}`): the worker
//   draws the template when they cover the class and skips it `sizeUnchecked` otherwise, and the
//   job's `in/template-checks.json` is written again from the host's listing with them in place,
//   so the job directory says what the look drew with (`fin-workers media --replay` asks no host).
//   The write refuses a job or `in` directory that is not a real directory (and an `in` whose real
//   path moved before the rename), never follows a link, and runs only if the call was not
//   interrupted (the attempt's end closes its calls, and waits for a write under way) before the
//   directory moves home. A check still running at the wait's
//   end goes on; the job's end asks for it again (`noteTemplateSizeSkips`), joining it.
// Every failure answers `{}` (the worker skips as before); only a malformed call fails.
import { randomUUID } from "node:crypto";
import { constants } from "node:fs";
import { lstat, open, realpath, rename, rm } from "node:fs/promises";
import { join } from "node:path";
import { FinError } from "@finisher/contracts";
import type { TemplateChecked, TemplateChecks as TemplateChecksFile } from "@finisher/core-types";
import { Effect } from "effect";
import type { CallCtx, OnCall } from "../jobs/kinds.ts";
import type { TemplateChecks } from "./template-check.ts";
import { isSizeClass } from "./template-size-check.ts";

/** The host call (`lottie_sizes.rs`' `SIZE_CALL`). */
export const TEMPLATE_SIZE_CALL = "media.templateSizeCheck";

/** What `prepare` listed for one job (module docs). */
export interface LookTemplateListing {
  /** The `in/template-checks.json` it wrote. */
  readonly checks: ReadonlyArray<TemplateChecked>;
  /** Each listed fingerprint's original, as the job's binding placed it. */
  readonly originals: ReadonlyMap<string, string>;
}

/** The listings of the looks and preview frames running, by job id; dropped at each job's end. */
export interface LookTemplateJobs {
  listed(job: string, listing: LookTemplateListing): void;
  of(job: string): LookTemplateListing | undefined;
  ended(job: string): void;
}

/** At most this many jobs' listings are kept (a job whose end was missed goes first). */
const JOBS_KEPT = 1024;

export function makeLookTemplateJobs(): LookTemplateJobs {
  const by = new Map<string, LookTemplateListing>();
  return {
    listed: (job, listing) => {
      by.delete(job);
      by.set(job, listing);
      if (by.size > JOBS_KEPT) by.delete(by.keys().next().value as string);
    },
    of: (job) => by.get(job),
    ended: (job) => void by.delete(job),
  };
}

/** A kind whose workers may ask: its time and stall limits (s). */
export interface SizeWaitKind {
  readonly timeoutS: number;
  readonly stallS: number;
}

export interface TemplateSizeWaitDeps {
  readonly checks: Pick<TemplateChecks, "ensure" | "passing">;
  readonly jobs: LookTemplateJobs;
  readonly kinds: Readonly<Record<string, SizeWaitKind>>;
  /** Tests' clock. */
  readonly now?: () => number;
}

/** How long a job of `kind` that started at `startedAt` (unix ms) waits for a class `now`. */
export function templateSizeWaitMs(kind: SizeWaitKind, startedAt: number | undefined, now: number): number {
  const used = startedAt === undefined ? 0 : Math.max(0, now - startedAt);
  return Math.max(0, Math.min((kind.timeoutS * 1000) / 2 - used, (kind.stallS * 1000) / 2));
}

const invalid = (why: string, details: Record<string, unknown> = {}): FinError =>
  new FinError({ code: "INVALID_REQUEST", message: `${TEMPLATE_SIZE_CALL}: ${why}`, details: { method: TEMPLATE_SIZE_CALL, ...details } });

const HEX64 = /^[0-9a-f]{64}$/;

/** The call's params, or why they are refused. */
function decode(params: unknown): Query | string {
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

interface Query {
  readonly fingerprint: string;
  readonly blake3: string;
  readonly side: number;
}

/** The verdicts to answer for the worker's bytes (module docs). */
async function answer(deps: TemplateSizeWaitDeps, ctx: CallCtx, kind: SizeWaitKind, q: Query): Promise<TemplateChecked | undefined> {
  const listing = deps.jobs.of(ctx.job.id);
  const path = listing?.originals.get(q.fingerprint);
  const listed = listing?.checks.find((c) => c.fingerprint === q.fingerprint);
  if (path === undefined || listed?.blake3 !== q.blake3) return undefined;
  const now = await deps.checks.passing(q.fingerprint);
  if (now === undefined || now.blake3 !== q.blake3) return undefined;
  if (decided(now, q.side)) return now;
  const timer = sleep(templateSizeWaitMs(kind, ctx.job.startedAt, (deps.now ?? Date.now)()));
  await Promise.race([deps.checks.ensure(q.fingerprint, path, q.side), timer.done]);
  timer.stop();
  const after = await deps.checks.passing(q.fingerprint);
  return after?.blake3 === q.blake3 ? after : undefined;
}

/** A real directory at `dir`, else a refusal (never a link a worker planted). */
async function realDir(dir: string): Promise<void> {
  const st = await lstat(dir);
  if (!st.isDirectory()) throw new Error(`${dir} is not a directory`);
}

/**
 * The job's `in/template-checks.json`, written again from the host's listing with `checked` in
 * place of its fingerprint's entry (module docs); the listing keeps it for the next answer.
 */
export async function recordTemplateCheck(jobs: LookTemplateJobs, job: string, jobDir: string, checked: TemplateChecked): Promise<void> {
  const listing = jobs.of(job);
  if (listing === undefined) return;
  const checks = listing.checks.map((c) => (c.fingerprint === checked.fingerprint ? checked : c));
  jobs.listed(job, { ...listing, checks });
  const inDir = join(jobDir, "in");
  await realDir(jobDir);
  await realDir(inDir);
  const expected = join(await realpath(jobDir), "in");
  const tmp = join(inDir, `.template-checks.${randomUUID()}.tmp`);
  // A new file of its own (`O_EXCL`, no link followed), renamed over the name (a link there is
  // replaced, not followed).
  const f = await open(tmp, constants.O_WRONLY | constants.O_CREAT | constants.O_EXCL | (constants.O_NOFOLLOW ?? 0), 0o600);
  try {
    await f.writeFile(JSON.stringify({ version: 1, checks } satisfies TemplateChecksFile));
  } finally {
    await f.close();
  }
  const placed = async (): Promise<void> => {
    // `in` swapped for a link since it was checked: refused (the window left is this check's to the rename's).
    if ((await realpath(inDir)) !== expected) throw new Error(`${inDir} moved while the list was written`);
    await rename(tmp, join(inDir, "template-checks.json"));
  };
  await placed().catch(async (e: unknown) => {
    await rm(tmp, { force: true }).catch(() => undefined);
    throw e;
  });
}

/** The `media` family's host calls (`FamilySpec.onCall`): `media.templateSizeCheck`. */
export function templateSizeOnCall(deps: TemplateSizeWaitDeps): OnCall {
  return (ctx, method, params) => {
    if (ctx.role !== "worker" || method !== TEMPLATE_SIZE_CALL) return Effect.fail(invalid(`no host call ${method}`, { called: method }));
    const kind = deps.kinds[ctx.job.kind];
    if (kind === undefined) return Effect.fail(invalid(`not a call of ${ctx.job.kind}`, { kind: ctx.job.kind }));
    const q = decode(params);
    if (typeof q === "string") return Effect.fail(invalid(`params.${q} is not valid`, { field: q }));
    const { jobDir } = ctx;
    return Effect.gen(function* () {
      const checked = yield* Effect.promise(() => answer(deps, ctx, kind, q).catch(() => undefined));
      if (checked === undefined) return {};
      // Reached only if the call was not interrupted; the attempt's end waits for a write under way.
      if (jobDir !== undefined) yield* Effect.uninterruptible(Effect.promise(() => recordTemplateCheck(deps.jobs, ctx.job.id, jobDir, checked).catch(() => undefined)));
      return { checked };
    });
  };
}
