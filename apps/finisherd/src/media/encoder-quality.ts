// The per-machine quality check of hardware export encoders (6E Task 30, OD4): its results,
// kept in server data only, and the `exportQuality` they put on the capability answer.
//
// - **Where.** `<serverData>/media/encoder-quality.json` (`ENCODER_QUALITY_FILE`), written by
//   this server alone (a temp file renamed over it). Never in a project, a journal or a report:
//   the key holds the driver's identity and the OS build, which the answer itself never carries
//   (owner decision 7), so `exportQuality` is `{pass, psnr, ssim, at, guidance?}` only.
// - **Key.** One entry per `{backend, codec, adapter {vendorId, deviceId}, driver, osBuild,
//   checkVersion}`: the driver is the answer's `gpu.driverId` (a digest of the driver's name and
//   version) when the encoder is on that GPU, else its adapter's `driverMajor`; the OS build is
//   this machine's (`os.release()` and `os.version()`); the check version is the worker's
//   (`worker.qualityCheck`). A changed driver, OS build or check version makes the entry stale:
//   the encoder has no `exportQuality` and the check runs again. An answer without
//   `worker.qualityCheck` (an older worker) gets no quality and no check.
// - **When.** Each answer the capability cache keeps is passed to `answered`: the hardware
//   encoders without a current entry (`unchecked`) are checked by one `media.encoderQuality` job
//   (the server's own, one at a time; a failed job is not retried this run). `requalify` (`fin
//   media caps --requalify`) drops the current entries and checks again.
// - **Which.** A hardware encoder is one of class `gpu`, or one with `hw: true`; software
//   encoders never get `exportQuality` (the export chooser needs none for them), nor does
//   `mf-hw` until 6E Task 33 (#146; `qualifiable`).
import { mkdirSync, readFileSync, renameSync, writeFileSync } from "node:fs";
import { release, version } from "node:os";
import { dirname, join } from "node:path";
import { FinError, type JobOwner } from "@finisher/contracts";
import type { AdapterId, EncoderCaps, EncoderCheck, EncoderQualityResult, ExportQuality, MediaCapabilities, VideoCodec } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { finError } from "../errors.ts";
import type { MediaRpcDeps } from "./look.ts";

export const ENCODER_QUALITY_FILE = join("media", "encoder-quality.json");
export const MEDIA_ENCODER_QUALITY = "media.encoderQuality";
const OWNER: JobOwner = { kind: "system", id: "media" };
/** The file's own version. */
const FORMAT = 1;
/** A check of a few encoders at 1080p takes seconds; a hung one is abandoned by its deadline. */
const WAIT_MS = 10 * 60_000;

/** What a result is kept for. */
export interface QualityKey {
  readonly backend: string;
  readonly codec: VideoCodec;
  readonly adapter: { readonly vendorId: number; readonly deviceId: number } | null;
  readonly driver: string | null;
  readonly osBuild: string;
  readonly checkVersion: number;
}

/** One kept result. */
export interface QualityEntry {
  readonly key: QualityKey;
  readonly pass: boolean;
  readonly worst: { readonly psnr: number; readonly ssim: number } | null;
  readonly fps: number;
  readonly at: string;
}

/** This machine's OS build (`release` and `version`, which differ by OS: a kernel and its build, a Windows build). */
export function osBuild(): string {
  return `${release()} ${version()}`;
}

/** A hardware encoder: a GPU vendor's, or one that runs on hardware. */
export function hardware(e: Pick<EncoderCaps, "class" | "hw">): boolean {
  return e.class === "gpu" || e.hw;
}

/**
 * Hardware encoders the check does not qualify yet. `mf-hw` (a GPU vendor's Media Foundation
 * MFT): `fin-codecs`' MF encoder has no H.264 level or peak-rate handling and render
 * verification does not check the level, so Windows exports stay on `mf-ms`. 6E Task 33 (#146)
 * lifts it.
 */
const NOT_QUALIFIABLE: ReadonlySet<string> = new Set(["mf-hw"]);

/** A hardware encoder the check may qualify: its rows are checked and carry `exportQuality`. */
export function qualifiable(e: Pick<EncoderCaps, "backend" | "class" | "hw">): boolean {
  return hardware(e) && !NOT_QUALIFIABLE.has(e.backend);
}

/** The key of `row` in `answer` on a machine of `build`; `undefined` when the worker has no check (an older one). */
export function keyOf(row: EncoderCaps, answer: MediaCapabilities, build: string): QualityKey | undefined {
  const checkVersion = answer.worker.qualityCheck;
  if (typeof checkVersion !== "number") return undefined;
  const a = row.adapter;
  const gpu = answer.gpu;
  const onGpu = a !== undefined && gpu != null && gpu.vendor === a.vendorId && gpu.device === a.deviceId;
  const driver = onGpu && typeof gpu.driverId === "string" ? gpu.driverId : a?.driverMajor !== undefined ? `major:${a.driverMajor}` : null;
  return {
    backend: row.backend,
    codec: row.codec,
    adapter: a === undefined ? null : { vendorId: a.vendorId, deviceId: a.deviceId },
    driver,
    osBuild: build,
    checkVersion,
  };
}

export function sameKey(a: QualityKey, b: QualityKey): boolean {
  return (
    a.backend === b.backend &&
    a.codec === b.codec &&
    a.adapter?.vendorId === b.adapter?.vendorId &&
    a.adapter?.deviceId === b.adapter?.deviceId &&
    (a.adapter === null) === (b.adapter === null) &&
    a.driver === b.driver &&
    a.osBuild === b.osBuild &&
    a.checkVersion === b.checkVersion
  );
}

/**
 * Whether a check on adapter `b` speaks for a row on adapter `a`: both absent, or the same
 * vendor and device, and the same driver major when both carry one.
 */
export function sameAdapter(a: AdapterId | undefined, b: AdapterId | undefined): boolean {
  if (a === undefined || b === undefined) return a === b;
  return a.vendorId === b.vendorId && a.deviceId === b.deviceId && (a.driverMajor === undefined || b.driverMajor === undefined || a.driverMajor === b.driverMajor);
}

/**
 * Whether `c` is a verdict to keep: a pass, or a failure of the encoder's output (PSNR, SSIM,
 * frames, keyframes, size). An encode, open, hang or decode error judged nothing (`failure:
 * encode | decode`, `QualifyFailure::verdict`): nothing is kept and the encoder is checked
 * again at the next capability answer.
 */
export function isVerdict(c: Pick<EncoderCheck, "pass" | "failure">): boolean {
  return c.pass || (c.failure !== "encode" && c.failure !== "decode");
}

/** A failed check's guidance (`gpuDriver`, as the probe's own for a hardware encoder). */
export const FAILED_GUIDANCE = {
  code: "gpuDriver",
  direction: "encode",
  fix: "the hardware encoder failed this machine's export quality check and exports use a software encoder: update the GPU driver or the OS, then run `fin media caps --requalify`",
} as const;

function quality(e: QualityEntry): ExportQuality {
  return {
    pass: e.pass,
    psnr: e.worst?.psnr ?? 0,
    ssim: e.worst?.ssim ?? 0,
    at: e.at,
    ...(e.pass ? {} : { guidance: { ...FAILED_GUIDANCE } }),
  };
}

function validEntry(x: unknown): x is QualityEntry {
  if (typeof x !== "object" || x === null) return false;
  const e = x as Partial<QualityEntry>;
  const k = e.key as Partial<QualityKey> | undefined;
  return (
    typeof e.pass === "boolean" &&
    typeof e.at === "string" &&
    typeof e.fps === "number" &&
    (e.worst === null || (typeof e.worst?.psnr === "number" && typeof e.worst.ssim === "number")) &&
    typeof k?.backend === "string" &&
    typeof k.codec === "string" &&
    typeof k.osBuild === "string" &&
    typeof k.checkVersion === "number" &&
    (k.driver === null || typeof k.driver === "string") &&
    (k.adapter === null || (typeof k.adapter?.vendorId === "number" && typeof k.adapter.deviceId === "number"))
  );
}

/** The kept results and the check's scheduling. */
export interface EncoderQuality {
  /** `answer` with each hardware encoder's current `exportQuality` (a copy; the answer is not changed). */
  readonly annotate: (answer: MediaCapabilities) => MediaCapabilities;
  /** The hardware encoders of `answer` without a current result. */
  readonly unchecked: (answer: MediaCapabilities) => ReadonlyArray<{ backend: string; codec: VideoCodec }>;
  /** Keeps a check's results for the keys of `answer`. */
  readonly record: (answer: MediaCapabilities, result: EncoderQualityResult) => void;
  /** A kept answer: checks its unchecked hardware encoders (one job at a time). */
  readonly answered: (answer: MediaCapabilities) => void;
  /** Drops the current results of `answer`'s hardware encoders and checks them again; the job's id (a new one, or the check already running), or `undefined` when none was needed. */
  readonly requalify: (answer: MediaCapabilities) => Effect.Effect<string | undefined, FinError>;
  /** The check in flight settles (tests). */
  readonly settled: () => Promise<void>;
  /**
   * The hardware encoders of `codec` in `answer` whose check is running or has not started,
   * when they are the codec's only encoders (none otherwise); a check is then submitted unless
   * one is in flight.
   */
  readonly checking: (answer: MediaCapabilities, codec: string) => ReadonlyArray<string>;
}

/**
 * `e` with `details.checking: true` and a fix that says so when it is an export refused because
 * a codec's only encoders are hardware ones not yet qualified (`notQualified`) whose check is
 * running or about to (`checking` names them). Any other error as it is.
 */
export function explainChecking<E extends { readonly code: string; readonly details?: unknown; readonly fix?: string | undefined }>(e: E, checking: (codec: string) => ReadonlyArray<string>): E {
  if (e.code !== "EXPORT_TEMPLATE_UNSUPPORTED") return e;
  const details = (e.details ?? {}) as { missing?: ReadonlyArray<{ codec?: unknown; reason?: unknown }> };
  const names = (details.missing ?? []).flatMap((m) => (m.reason === "notQualified" && typeof m.codec === "string" ? checking(m.codec) : []));
  if (names.length === 0) return e;
  const fix = `a quality check of ${[...new Set(names)].join(", ")} is running; retry in a minute, or \`fin media caps --requalify\``;
  const said = { details: { ...details, checking: true }, fix: e.fix === undefined ? fix : `${fix}; ${e.fix}` };
  // A `FinError` stays one (a spread would be a plain object, which `toFinError` makes `INTERNAL`).
  if (e instanceof FinError) return finError(e.code, e.message, said.details, said.fix) as unknown as E;
  return { ...e, ...said };
}

export function encoderQuality(deps: {
  readonly serverData: string;
  readonly engine?: MediaRpcDeps["engine"];
  readonly osBuild?: string;
  readonly now?: () => Date;
  readonly log?: (message: string) => void;
}): EncoderQuality {
  const file = join(deps.serverData, ENCODER_QUALITY_FILE);
  const build = deps.osBuild ?? osBuild();
  const now = deps.now ?? (() => new Date());
  let entries: QualityEntry[] = [];
  try {
    const doc = JSON.parse(readFileSync(file, "utf8")) as { format?: unknown; entries?: unknown };
    if (doc.format === FORMAT && Array.isArray(doc.entries)) entries = doc.entries.filter(validEntry);
  } catch {
    // None yet, or unreadable: checked again.
  }
  let inflight: Promise<void> | undefined;
  /** The job `inflight` waits for: a requalify meanwhile names it (#286). */
  let inflightJob: string | undefined;
  /** Keys a job this run already failed to check (not retried until the next run or a requalify). */
  const failedKeys: QualityKey[] = [];
  const save = (): void => {
    mkdirSync(dirname(file), { recursive: true, mode: 0o700 });
    const tmp = `${file}.${process.pid}.tmp`;
    writeFileSync(tmp, `${JSON.stringify({ format: FORMAT, entries }, null, 2)}\n`, { mode: 0o600 });
    renameSync(tmp, file);
  };
  const current = (key: QualityKey): QualityEntry | undefined => entries.find((e) => sameKey(e.key, key));
  const rows = (answer: MediaCapabilities): Array<{ row: EncoderCaps; key: QualityKey }> =>
    answer.encoders.flatMap((row) => {
      const key = qualifiable(row) ? keyOf(row, answer, build) : undefined;
      return key === undefined ? [] : [{ row, key }];
    });
  const annotate = (answer: MediaCapabilities): MediaCapabilities => ({
    ...answer,
    encoders: answer.encoders.map((row) => {
      const { exportQuality: _, ...plain } = row;
      const key = qualifiable(row) ? keyOf(row, answer, build) : undefined;
      const e = key === undefined ? undefined : current(key);
      return e === undefined ? plain : { ...plain, exportQuality: quality(e) };
    }),
  });
  const unchecked = (answer: MediaCapabilities) => rows(answer).flatMap(({ row, key }) => (current(key) === undefined ? [{ backend: row.backend, codec: row.codec }] : []));
  const record = (answer: MediaCapabilities, result: EncoderQualityResult): void => {
    const at = now().toISOString();
    const keyed = rows(answer);
    for (const c of result.checks as EncoderCheck[]) {
      const of = keyed.filter(({ row }) => row.backend === c.backend && row.codec === c.codec);
      // Kept only under the row whose adapter is the one the check ran on (a dual-GPU machine
      // may have bound another): a check on another GPU vouches for no row.
      const k = of.find(({ row }) => sameAdapter(row.adapter, c.adapter))?.key;
      if (k === undefined && of.length > 0) deps.log?.(`finisherd: the quality check of ${c.backend} ran on another GPU than the capability answer's; not kept`);
      if (k === undefined || k.checkVersion !== result.checkVersion || !isVerdict(c)) continue;
      // One entry per encoder: an older key of the same encoder (another driver) is replaced.
      entries = entries.filter((e) => !(e.key.backend === k.backend && e.key.codec === k.codec && e.key.adapter?.vendorId === k.adapter?.vendorId && e.key.adapter?.deviceId === k.adapter?.deviceId));
      entries.push({ key: k, pass: c.pass, worst: c.worst ?? null, fps: c.fps, at });
    }
    save();
  };
  const submit = (answer: MediaCapabilities, encoders: ReadonlyArray<{ backend: string; codec: VideoCodec }>): Effect.Effect<string, FinError> =>
    Effect.gen(function* () {
      const engine = deps.engine;
      if (engine === undefined) return yield* Effect.die("no job engine");
      const job = yield* engine.submit(OWNER, { kind: MEDIA_ENCODER_QUALITY, params: { encoders } });
      const keys = rows(answer).flatMap(({ row, key }) => (encoders.some((e) => e.backend === row.backend && e.codec === row.codec) ? [key] : []));
      inflightJob = job.id;
      inflight = Effect.runPromiseExit(engine.wait([job.id], { timeoutMs: WAIT_MS })).then((exit) => {
        inflight = undefined;
        inflightJob = undefined;
        const done = Exit.isSuccess(exit) ? exit.value[0] : undefined;
        if (done?.state === "succeeded") {
          try {
            record(answer, done.result as EncoderQualityResult);
            // A key the job judged nothing for (an open, encode, hang or decode error) is not
            // checked again until the next run or a requalify: no endless retries.
            failedKeys.push(...keys.filter((k) => current(k) === undefined));
            return;
          } catch (e) {
            deps.log?.(`finisherd: the encoder quality results could not be kept: ${e instanceof Error ? e.message : String(e)}`);
          }
        } else deps.log?.(`finisherd: the hardware encoders' export quality check ended ${done?.state ?? "without an answer"}; exports use software encoders until it passes (fin media caps --requalify)`);
        failedKeys.push(...keys);
      });
      return job.id;
    });
  const answered = (answer: MediaCapabilities): void => {
    if (inflight !== undefined || deps.engine === undefined) return;
    const todo = rows(answer).flatMap(({ row, key }) => (current(key) === undefined && !failedKeys.some((f) => sameKey(f, key)) ? [{ backend: row.backend, codec: row.codec }] : []));
    if (todo.length === 0) return;
    void Effect.runPromise(Effect.ignore(submit(answer, todo)));
  };
  const requalify = (answer: MediaCapabilities): Effect.Effect<string | undefined, FinError> =>
    Effect.suspend(() => {
      const keyed = rows(answer);
      entries = entries.filter((e) => !keyed.some(({ key }) => sameKey(key, e.key)));
      failedKeys.splice(0, failedKeys.length);
      if (keyed.length === 0) return Effect.succeed(undefined);
      save();
      // A check already running is the one to wait for (its keys' results are kept as they come).
      if (inflight !== undefined) return Effect.succeed(inflightJob);
      return submit(answer, keyed.map(({ row }) => ({ backend: row.backend, codec: row.codec })));
    });
  const checking = (answer: MediaCapabilities, codec: string): ReadonlyArray<string> => {
    // Only a check this server can submit is "running".
    if (deps.engine === undefined) return [];
    const encoders = answer.encoders.filter((e) => e.codec === codec);
    if (encoders.length === 0 || !encoders.every(hardware)) return [];
    const pending = rows(answer).flatMap(({ row, key }) => (row.codec === codec && current(key) === undefined && !failedKeys.some((f) => sameKey(f, key)) ? [row.backend] : []));
    if (pending.length > 0) answered(answer);
    return pending;
  };
  return { annotate, unchecked, record, answered, requalify, settled: () => inflight ?? Promise.resolve(), checking };
}
