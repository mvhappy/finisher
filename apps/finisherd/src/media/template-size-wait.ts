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
// - An export's question (`media.render`, 6E Task 19, the backstop to its preflight's
//   `checkSized`) is checked directly instead (`run: "direct"`): the listed original staged and
//   `checkSized` run at once, never behind looks, within the same wait (half the render's stall
//   limit); a class still uncovered skips the layer, which refuses the export.
// Every failure answers `{}` (the worker skips as before); only a malformed call fails.
import { randomUUID } from "node:crypto";
import { constants } from "node:fs";
import { lstat, open, realpath, rename, rm } from "node:fs/promises";
import { join } from "node:path";
import { FinError, type JobView } from "@finisher/contracts";
import type { TemplateChecked, TemplateChecks as TemplateChecksFile } from "@finisher/core-types";
import { Effect } from "effect";
import type { CallCtx, OnCall } from "../jobs/kinds.ts";
import type { TemplateChecks } from "./template-check.ts";
import { isSizeClass } from "./template-size-check.ts";
import { probe } from "@finisher/fin-node";
import { deadlineIn } from "./deadline.ts";
import { ORIGINAL_FS } from "./original-fs.ts";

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

/** The kinds whose `prepare` records a listing (`LookTemplateJobs.listed`): looks, preview frames and exports. */
const LISTING_KINDS: ReadonlySet<string> = new Set(["media.look", "media.previewFrames", "media.render"]);

/**
 * A job's end (`engine.onDone`): its listing is dropped (looks, preview frames and, since 6E Task
 * 19, exports, so no ended export's listing can evict a running look's), and an export refused for
 * a size class no verdict covered (`TEMPLATE_UNCHECKED {reason: sizeUnchecked}`, its refusal's top
 * details and every `items` entry) has that class checked from the listed original, unwaited, as a
 * look's end does (`noteTemplateSizeSkips`): a check that ran late is asked again, joining it.
 */
export function templateJobEnded(jobs: LookTemplateJobs, checks: Pick<TemplateChecks, "ensure"> | undefined, job: Pick<JobView, "id" | "kind" | "error">): void {
  if (!LISTING_KINDS.has(job.kind)) return;
  const listing = jobs.of(job.id);
  jobs.ended(job.id);
  if (job.kind !== "media.render" || listing === undefined || checks === undefined) return;
  const top = job.error;
  const d = (top?.details ?? {}) as { items?: ReadonlyArray<{ code?: unknown; details?: unknown }> };
  const skips = [{ code: top?.code, details: top?.details }, ...(Array.isArray(d.items) ? d.items : [])];
  const wanted = new Map<string, { fingerprint: string; side: number }>();
  for (const sk of skips) {
    const x = (sk.details ?? {}) as { reason?: unknown; side?: unknown; fingerprint?: unknown };
    if (sk.code !== "TEMPLATE_UNCHECKED" || x.reason !== "sizeUnchecked" || !isSizeClass(x.side) || typeof x.fingerprint !== "string") continue;
    wanted.set(`${x.fingerprint}\0${x.side}`, { fingerprint: x.fingerprint, side: x.side });
  }
  for (const { fingerprint, side } of wanted.values()) {
    const path = listing.originals.get(fingerprint);
    if (path !== undefined) void checks.ensure(fingerprint, path, side).catch(() => undefined);
  }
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

/** A kind whose workers may ask: its time and stall limits (s), and how its class is checked. */
export interface SizeWaitKind {
  readonly timeoutS: number;
  readonly stallS: number;
  /**
   * `direct` (an export's, 6E Task 19): the class is checked at once with `checkSized` on a copy
   * staged from the listed original, never behind looks; else (a look's) through the looks'
   * queue (`ensure`).
   */
  readonly run?: "queued" | "direct";
}

export interface TemplateSizeWaitDeps {
  readonly checks: Pick<TemplateChecks, "ensure" | "passing"> & Partial<Pick<TemplateChecks, "stagePath" | "discard" | "checkSized">>;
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
  const waitMs = templateSizeWaitMs(kind, ctx.job.startedAt, (deps.now ?? Date.now)());
  const timer = sleep(waitMs);
  const check = kind.run === "direct" ? directSized(deps.checks, q.fingerprint, path, q.side, waitMs) : deps.checks.ensure(q.fingerprint, path, q.side);
  await Promise.race([check, timer.done]);
  timer.stop();
  const after = await deps.checks.passing(q.fingerprint);
  return after?.blake3 === q.blake3 ? after : undefined;
}

/**
 * An export's check of `fingerprint`'s template at `path` at the class `side` (6E Task 19):
 * staged from the listed original (a probe whose fingerprint must be the listed one), then
 * `checkSized` (the base verdict first) within `waitMs`; any failure leaves the verdicts as they
 * are (the worker then skips, which refuses the export).
 */
async function directSized(checks: TemplateSizeWaitDeps["checks"], fingerprint: string, path: string, side: number, waitMs: number): Promise<void> {
  const { stagePath, discard, checkSized } = checks;
  if (stagePath === undefined || discard === undefined || checkSized === undefined) return;
  const stage = stagePath();
  if (stage === undefined) return;
  try {
    const probed = JSON.parse(await ORIGINAL_FS.call(path, () => probe(path, stage), { kind: "probe" })) as { kind?: string; fingerprint?: string };
    if (probed.kind !== "lottieTemplate" || probed.fingerprint !== fingerprint) return;
    await Effect.runPromise(Effect.ignore(checkSized(fingerprint, stage, side, undefined, deadlineIn(waitMs))));
  } catch {
    // No verdict: the worker skips the layer.
  } finally {
    await discard(stage);
  }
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
