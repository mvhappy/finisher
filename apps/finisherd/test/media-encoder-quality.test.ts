// The hardware export encoders' per-machine quality check (6E Task 30, OD4): its results kept in
// server data only, keyed by each row's `envId` (the worker's digest of its adapter's driver
// build and the OS build, #285), and the `exportQuality` they put on the capability answer the
// server serves.
import { mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { EncoderCaps, EncoderQualityResult, MediaCapabilities } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { mediaCapabilities } from "../src/media/caps.ts";
import { ENCODER_QUALITY_FILE, encoderQuality, explainChecking, FAILED_GUIDANCE, isVerdict, MEDIA_ENCODER_QUALITY } from "../src/media/encoder-quality.ts";
import { mediaEncoderQualityKind } from "../src/jobs/kinds/media.encoderQuality.ts";

const OWNER = { kind: "system", id: "test" } as const;
const dirs: string[] = [];
afterEach(() => {
  for (const d of dirs.splice(0)) rmSync(d, { recursive: true, force: true });
});
const serverData = (): string => {
  const d = mkdtempSync(join(tmpdir(), "fin-eq-"));
  dirs.push(d);
  return d;
};

const encoder = (backend: string, cls: EncoderCaps["class"], hw: boolean, adapter = true, envId: string | null = "e1"): EncoderCaps => ({
  backend,
  class: cls,
  codec: backend === "svt-av1" ? "av1" : "h264",
  hw,
  intraOnly: false,
  ...(adapter ? { adapter: { vendorId: 0x1002, deviceId: 0x7550, driverMajor: 32 } } : {}),
  // The worker digests a hardware row's environment (#285); software rows carry none.
  ...((hw || cls === "gpu") && envId !== null ? { envId } : {}),
});

// The hardware encoder of these fixtures is VideoToolbox's (on an AMD adapter, to exercise the
// keys); Windows' hardware MFTs have their own row (`mf_hw_and_dx12_are_checked`).
const answer = (envId = "e1", qualityCheck: number | null = 1): MediaCapabilities =>
  ({
    codecs: [],
    audio: [],
    encoders: [encoder("videotoolbox", "os", true, true, envId), encoder("mf-ms", "os", false, false), encoder("svt-av1", "software", false, false)],
    gpu: { backend: "dx12", deviceType: "discrete", name: "GPU", vendor: 0x1002, device: 0x7550, software: false, adaptersSeen: 1, pick: "best", pinned: false, pinSource: "probe", driverId: "d1" },
    worker: { version: "0.0.0", renderVersion: 4, sandbox: "none", ...(qualityCheck === null ? {} : { qualityCheck }) },
  }) as unknown as MediaCapabilities;

const result = (pass: boolean, psnr = pass ? 50.4 : 31.2, envId = "e1"): EncoderQualityResult => ({
  checkVersion: 1,
  checks: [{ backend: "videotoolbox", class: "os", codec: "h264", adapter: { vendorId: 0x1002, deviceId: 0x7550, driverMajor: 32 }, envId, pass, worst: { psnr, ssim: pass ? 0.997 : 0.9 }, fps: 342, frames: 60, bytes: 1_900_000, ...(pass ? {} : { failure: "psnr", frame: 3 }) }],
});

const row = (a: MediaCapabilities, backend: string) => a.encoders.find((e) => e.backend === backend);
const AT = new Date("2026-11-18T16:00:00Z");

describe("media.encoderQuality (6E Task 30)", () => {
  test("the kind is cold, in the hwenc pool, the server's own", () => {
    const k = mediaEncoderQualityKind();
    expect(k).toMatchObject({ kind: MEDIA_ENCODER_QUALITY, version: 1, family: "media", warm: false, resources: ["hwenc"], maxAttempts: 1 });
    expect(k.files ?? []).toEqual([]);
  });

  test("unchecked_encoder_has_no_quality", () => {
    const q = encoderQuality({ serverData: serverData() });
    const a = q.annotate(answer());
    for (const e of a.encoders) expect(e.exportQuality).toBeUndefined();
    // Only the hardware encoder is checked: software and the OS's software MFT never are.
    expect(q.unchecked(answer())).toEqual([{ backend: "videotoolbox", codec: "h264" }]);
    // An older worker (no check version) is neither annotated nor checked.
    expect(q.unchecked(answer("e1", null))).toEqual([]);
  });

  test("caps_answer_carries_export_quality", () => {
    const q = encoderQuality({ serverData: serverData(), now: () => AT });
    q.record(answer(), result(true));
    const a = q.annotate(answer());
    expect(row(a, "videotoolbox")?.exportQuality).toEqual({ pass: true, psnr: 50.4, ssim: 0.997, at: "2026-11-18T16:00:00.000Z" });
    expect(row(a, "mf-ms")?.exportQuality).toBeUndefined();
    expect(row(a, "svt-av1")?.exportQuality).toBeUndefined();
    expect(q.unchecked(answer())).toEqual([]);
    // A failure carries gpuDriver guidance.
    q.record(answer(), result(false));
    expect(row(q.annotate(answer()), "videotoolbox")?.exportQuality).toEqual({ pass: false, psnr: 31.2, ssim: 0.9, at: "2026-11-18T16:00:00.000Z", guidance: FAILED_GUIDANCE });
    expect(FAILED_GUIDANCE.code).toBe("gpuDriver");
  });

  test("an_encode_or_decode_error_is_no_verdict", () => {
    // Review of Task 31: a hung, unopened or unreadable check judged nothing; nothing is kept,
    // so the next capability answer checks it again.
    const sd = serverData();
    const q = encoderQuality({ serverData: sd, now: () => AT });
    for (const [failure, code] of [["encode", "ENCODER_HUNG"], ["encode", "CODEC_UNAVAILABLE"], ["decode", "MEDIA_CORRUPT"]] as const) {
      q.record(answer(), { checkVersion: 1, checks: [{ backend: "videotoolbox", class: "os", codec: "h264", pass: false, fps: 0, frames: 0, bytes: 0, failure, code }] } as EncoderQualityResult);
      expect(row(q.annotate(answer()), "videotoolbox")?.exportQuality).toBeUndefined();
      expect(q.unchecked(answer())).toEqual([{ backend: "videotoolbox", codec: "h264" }]);
    }
    const kept = JSON.parse(readFileSync(join(sd, ENCODER_QUALITY_FILE), "utf8")) as { entries: unknown[] };
    expect(kept.entries).toEqual([]);
    // A quality failure is a verdict, kept until the key changes.
    q.record(answer(), result(false));
    expect(row(q.annotate(answer()), "videotoolbox")?.exportQuality?.pass).toBe(false);
    expect(q.unchecked(answer())).toEqual([]);
    expect(isVerdict({ pass: false, failure: "ssim" })).toBe(true);
    expect(isVerdict({ pass: false, failure: "encode" })).toBe(false);
  });

  test("result_keyed_by_environment", () => {
    // #285: the row's `envId` (the worker's digest of the encoder adapter's full driver
    // version and the OS build with its update revision) is the key's environment.
    const sd = serverData();
    const q = encoderQuality({ serverData: sd, now: () => AT });
    q.record(answer("e1"), result(true));
    expect(row(q.annotate(answer("e1")), "videotoolbox")?.exportQuality?.pass).toBe(true);
    // A driver or OS update (another digest): stale, checked again.
    expect(row(q.annotate(answer("e2")), "videotoolbox")?.exportQuality).toBeUndefined();
    expect(q.unchecked(answer("e2"))).toEqual([{ backend: "videotoolbox", codec: "h264" }]);
    // A new check version: stale.
    expect(q.unchecked(answer("e1", 2))).toEqual([{ backend: "videotoolbox", codec: "h264" }]);
    // The same environment in a later run: kept.
    const again = encoderQuality({ serverData: sd });
    expect(row(again.annotate(answer("e1")), "videotoolbox")?.exportQuality?.pass).toBe(true);
    // A new environment's result replaces the old one (one entry per encoder).
    q.record(answer("e2"), result(true, 50.4, "e2"));
    const kept = JSON.parse(readFileSync(join(sd, ENCODER_QUALITY_FILE), "utf8")) as { entries: Array<{ key: { env: string } }> };
    expect(kept.entries.map((e) => e.key.env)).toEqual(["e2"]);
  });

  test("an_encoder_off_the_answers_gpu_goes_stale_with_its_environment", () => {
    // #392: an encoder on another adapter than `answer.gpu` was keyed by its driver major only;
    // its own environment (its adapter's full driver version) is its key now.
    const IGPU = { vendorId: 0x8086, deviceId: 0x46a6, driverMajor: 31 };
    const off = (envId: string): MediaCapabilities => ({ ...answer(), encoders: [{ ...encoder("videotoolbox", "os", true, false, envId), adapter: IGPU }] }) as MediaCapabilities;
    const r = result(true);
    const onIgpu = (envId: string): EncoderQualityResult => ({ ...r, checks: [{ ...r.checks[0]!, adapter: IGPU, envId }] });
    const q = encoderQuality({ serverData: serverData(), now: () => AT });
    q.record(off("e1"), onIgpu("e1"));
    expect(row(q.annotate(off("e1")), "videotoolbox")?.exportQuality?.pass).toBe(true);
    // Same driver major, another driver build: stale.
    expect(row(q.annotate(off("e2")), "videotoolbox")?.exportQuality).toBeUndefined();
    expect(q.unchecked(off("e2"))).toEqual([{ backend: "videotoolbox", codec: "h264" }]);
  });

  test("a_row_without_an_environment_is_never_qualified", () => {
    // The worker could not read its driver or OS build: no quality, no check; exports use
    // software.
    const bare = (): MediaCapabilities => ({ ...answer(), encoders: [encoder("videotoolbox", "os", true, true, null)] }) as MediaCapabilities;
    const submitted: string[] = [];
    const engine = {
      submit: (_o: unknown, spec: { kind: string }) => Effect.sync(() => (submitted.push(spec.kind), { id: `j${submitted.length}` })),
      wait: () => Effect.never,
    } as never;
    const q = encoderQuality({ serverData: serverData(), engine, now: () => AT });
    expect(q.unchecked(bare())).toEqual([]);
    q.answered(bare());
    expect(submitted).toEqual([]);
    q.record(bare(), result(true));
    expect(row(q.annotate(bare()), "videotoolbox")?.exportQuality).toBeUndefined();
  });

  test("a_check_of_another_environment_is_not_kept", () => {
    // The check ran under another environment than the row's (an update between the probe and
    // the check): it vouches for neither.
    const logs: string[] = [];
    const q = encoderQuality({ serverData: serverData(), now: () => AT, log: (m) => logs.push(m) });
    q.record(answer("e1"), result(true, 50.4, "e2"));
    expect(logs).toEqual(["finisherd: the quality check of videotoolbox ran under another driver or OS build than the capability answer's; not kept (fin media caps --requalify)"]);
    expect(row(q.annotate(answer("e1")), "videotoolbox")?.exportQuality).toBeUndefined();
    expect(row(q.annotate(answer("e2")), "videotoolbox")?.exportQuality).toBeUndefined();
    // A check that records none is not kept either.
    const r = result(true);
    const { envId: _, ...bare } = r.checks[0]!;
    q.record(answer("e1"), { ...r, checks: [bare] });
    expect(row(q.annotate(answer("e1")), "videotoolbox")?.exportQuality).toBeUndefined();
  });

  test("a_format_1_file_is_ignored", () => {
    // Format 1 keyed by the driver id and Node's OS build: each hardware encoder is checked
    // again once.
    const sd = serverData();
    mkdirSync(join(sd, "media"), { recursive: true });
    const key = { backend: "videotoolbox", codec: "h264", adapter: { vendorId: 0x1002, deviceId: 0x7550 }, driver: "d1", osBuild: "os 1", checkVersion: 1 };
    const entry = { key, pass: true, worst: { psnr: 50.4, ssim: 0.997 }, fps: 342, at: AT.toISOString() };
    writeFileSync(join(sd, ENCODER_QUALITY_FILE), JSON.stringify({ format: 1, entries: [entry, { ...entry, key: { ...key, env: "e1" } }] }));
    const q = encoderQuality({ serverData: sd });
    expect(row(q.annotate(answer()), "videotoolbox")?.exportQuality).toBeUndefined();
    expect(q.unchecked(answer())).toEqual([{ backend: "videotoolbox", codec: "h264" }]);
    q.record(answer(), result(true));
    expect((JSON.parse(readFileSync(join(sd, ENCODER_QUALITY_FILE), "utf8")) as { format: number }).format).toBe(2);
  });

  test("result_kept_in_server_data_only", () => {
    const sd = serverData();
    const q = encoderQuality({ serverData: sd, now: () => AT });
    q.record(answer(), result(true));
    // One file, under the server's own data.
    expect(readdirSync(sd)).toEqual(["media"]);
    expect(readdirSync(join(sd, "media"))).toEqual(["encoder-quality.json"]);
    const doc = JSON.parse(readFileSync(join(sd, ENCODER_QUALITY_FILE), "utf8")) as { entries: Array<{ key: unknown }> };
    expect(doc.entries[0]?.key).toEqual({ backend: "videotoolbox", codec: "h264", adapter: { vendorId: 0x1002, deviceId: 0x7550 }, env: "e1", checkVersion: 1 });
    // The answer served carries the row's digest only, as the worker sent it: no driver or OS
    // string (owner decision 7), and the quality names no key.
    const served = row(q.annotate(answer()), "videotoolbox");
    expect(served?.envId).toBe("e1");
    expect(served?.exportQuality).not.toHaveProperty("driver");
    expect(served?.exportQuality).not.toHaveProperty("env");
  });

  test("the capability cache checks unchecked hardware encoders and serves the result", async () => {
    const sd = serverData();
    const submitted: Array<{ kind: string; params: unknown }> = [];
    const engine = {
      submit: (_o: unknown, spec: { kind: string; params: unknown }) =>
        Effect.sync(() => {
          submitted.push(spec);
          return { id: `j${submitted.length}` };
        }),
      wait: (ids: ReadonlyArray<string>) =>
        Effect.sync(() => {
          const spec = submitted[Number(ids[0]?.slice(1)) - 1];
          const res = spec?.kind === MEDIA_ENCODER_QUALITY ? result(true) : answer();
          return [{ id: ids[0], kind: spec?.kind, state: "succeeded", result: res }];
        }),
    } as never;
    const quality = encoderQuality({ serverData: sd, engine, now: () => AT });
    const caps = mediaCapabilities({ engine, quality });
    const first = await Effect.runPromise(caps(OWNER));
    expect(submitted.map((s) => s.kind)).toEqual(["media.capabilities", MEDIA_ENCODER_QUALITY]);
    expect(submitted[1]?.params).toEqual({ encoders: [{ backend: "videotoolbox", codec: "h264" }] });
    expect(first.encoders.map((e) => e.backend)).toEqual(["videotoolbox", "mf-ms", "svt-av1"]);
    await quality.settled();
    expect(row(caps.current()!, "videotoolbox")?.exportQuality).toMatchObject({ pass: true, psnr: 50.4 });
    expect(row(await Effect.runPromise(caps(OWNER)), "videotoolbox")?.exportQuality?.pass).toBe(true);
    // `--requalify` asks for a fresh answer first (#285: a driver or OS update since the first
    // probe reaches the key), drops the result and checks again.
    const re = await Effect.runPromise(caps.requalify(OWNER));
    expect(submitted.map((s) => s.kind)).toEqual(["media.capabilities", MEDIA_ENCODER_QUALITY, "media.capabilities", MEDIA_ENCODER_QUALITY]);
    expect(re.requalifying).toBe("j4");
    expect(row(re, "videotoolbox")?.exportQuality).toBeUndefined();
    await quality.settled();
    expect(row(caps.current()!, "videotoolbox")?.exportQuality?.pass).toBe(true);
  });

  test("a_running_check_is_named_and_submitted_once", () => {
    // 6E Task 31 review: no export waits for a check; `checking` names the codec's only
    // hardware encoders whose check is running or about to, and submits one if none runs.
    const hwOnly = (): MediaCapabilities => ({ ...answer(), encoders: [encoder("videotoolbox", "os", true)] }) as MediaCapabilities;
    const submitted: string[] = [];
    const engine = {
      submit: (_o: unknown, spec: { kind: string }) => Effect.sync(() => (submitted.push(spec.kind), { id: `j${submitted.length}` })),
      wait: () => Effect.never,
    } as never;
    const q = encoderQuality({ serverData: serverData(), engine, now: () => AT });
    // A software encoder of the codec beside it: nothing is named, nothing submitted.
    expect(q.checking(answer(), "h264")).toEqual([]);
    expect(submitted).toEqual([]);
    expect(q.checking(hwOnly(), "h264")).toEqual(["videotoolbox"]);
    expect(q.checking(hwOnly(), "h264")).toEqual(["videotoolbox"]);
    expect(submitted).toEqual([MEDIA_ENCODER_QUALITY]);
    expect(q.checking(hwOnly(), "av1")).toEqual([]);
    // A verdict kept: nothing running.
    q.record(hwOnly(), result(false));
    expect(q.checking(hwOnly(), "h264")).toEqual([]);
    // The refusal says so only for a `notQualified` codec that is being checked.
    const refusal = { code: "EXPORT_TEMPLATE_UNSUPPORTED", message: "x", details: { reason: "encoder", missing: [{ codec: "h264", reason: "notQualified" }] }, fix: "install the codec plugin" };
    const said = explainChecking(refusal, () => ["videotoolbox"]);
    expect(said.details).toMatchObject({ checking: true });
    expect(said.fix).toBe("a quality check of videotoolbox is running; retry in a minute, or `fin media caps --requalify`; install the codec plugin");
    expect(explainChecking(refusal, () => [])).toBe(refusal);
    const other = { ...refusal, details: { missing: [{ codec: "h264", reason: "noEncoder" }] } };
    expect(explainChecking(other, () => ["videotoolbox"])).toBe(other);
  });

  test("no_check_is_running_without_an_engine_to_submit_it", () => {
    // 6E Task 31 review S2: only a check this server can submit is reported as running.
    const hwOnly = { ...answer(), encoders: [encoder("videotoolbox", "os", true)] } as MediaCapabilities;
    const q = encoderQuality({ serverData: serverData(), now: () => AT });
    expect(q.unchecked(hwOnly)).toEqual([{ backend: "videotoolbox", codec: "h264" }]);
    expect(q.checking(hwOnly, "h264")).toEqual([]);
  });

  test("a_check_that_judged_nothing_is_not_retried_this_run", async () => {
    // 6E Task 31 review: a job that succeeded with only open, encode, hang or decode errors
    // marks those keys failed for this run (in memory): no endless retries; requalify clears it.
    const sd = serverData();
    const submitted: string[] = [];
    const hung = { checkVersion: 1, checks: [{ backend: "videotoolbox", class: "os", codec: "h264", pass: false, fps: 0, frames: 0, bytes: 0, failure: "encode", code: "ENCODER_HUNG" }] } as EncoderQualityResult;
    const engine = {
      submit: (_o: unknown, spec: { kind: string }) => Effect.sync(() => (submitted.push(spec.kind), { id: `j${submitted.length}` })),
      wait: (ids: ReadonlyArray<string>) => Effect.sync(() => [{ id: ids[0], kind: MEDIA_ENCODER_QUALITY, state: "succeeded", result: hung }]),
    } as never;
    const q = encoderQuality({ serverData: sd, engine, now: () => AT });
    q.answered(answer());
    await q.settled();
    expect(submitted).toHaveLength(1);
    expect(row(q.annotate(answer()), "videotoolbox")?.exportQuality).toBeUndefined();
    // The next answers check it no more this run, and nothing is stored.
    q.answered(answer());
    await q.settled();
    expect(submitted).toHaveLength(1);
    expect(q.checking({ ...answer(), encoders: [encoder("videotoolbox", "os", true)] } as MediaCapabilities, "h264")).toEqual([]);
    expect((JSON.parse(readFileSync(join(sd, ENCODER_QUALITY_FILE), "utf8")) as { entries: unknown[] }).entries).toEqual([]);
    // A new run checks it again.
    const next = encoderQuality({ serverData: sd, engine, now: () => AT });
    next.answered(answer());
    await next.settled();
    expect(submitted).toHaveLength(2);
    // Requalify clears the mark.
    await Effect.runPromise(q.requalify(answer()));
    await q.settled();
    expect(submitted).toHaveLength(3);
  });

  test("requalify_names_the_check_in_flight", async () => {
    // #286: a check already running (started by an answer) is the one a requalify waits for:
    // its job is named, so a caller can watch it end.
    let finish: (() => void) | undefined;
    const ended = new Promise<void>((r) => (finish = r));
    const submitted: string[] = [];
    const engine = {
      submit: (_o: unknown, spec: { kind: string }) => Effect.sync(() => (submitted.push(spec.kind), { id: `j${submitted.length}` })),
      wait: (ids: ReadonlyArray<string>) => Effect.promise(() => ended.then(() => [{ id: ids[0], kind: MEDIA_ENCODER_QUALITY, state: "failed" }])),
    } as never;
    const q = encoderQuality({ serverData: serverData(), engine, now: () => AT });
    q.answered(answer());
    expect(submitted).toHaveLength(1);
    expect(await Effect.runPromise(q.requalify(answer()))).toBe("j1");
    expect(submitted, "no second job while one runs").toHaveLength(1);
    finish?.();
    await q.settled();
  });

  test("a_persisted_v1_pass_is_ignored_by_a_v2_worker", () => {
    // 6E Batch J re-review: check version 2 needs the session's own hardware report and the
    // check's adapter; a pass kept by a v1 worker is stale, never served, and checked again.
    const sd = serverData();
    const v1 = encoderQuality({ serverData: sd, now: () => AT });
    v1.record(answer("e1", 1), result(true));
    expect(row(v1.annotate(answer("e1", 1)), "videotoolbox")?.exportQuality?.pass).toBe(true);
    const v2 = encoderQuality({ serverData: sd, now: () => AT });
    expect(row(v2.annotate(answer("e1", 2)), "videotoolbox")?.exportQuality).toBeUndefined();
    expect(v2.unchecked(answer("e1", 2))).toEqual([{ backend: "videotoolbox", codec: "h264" }]);
    // A v1 result arriving for a v2 answer is not kept either.
    v2.record(answer("e1", 2), result(true));
    expect(row(v2.annotate(answer("e1", 2)), "videotoolbox")?.exportQuality).toBeUndefined();
  });

  test("mf_hw_and_dx12_are_checked", () => {
    // 6E Task 33 (#825): Media Foundation's H.264 exports signal the level the export derives and
    // keep peaks within it, so a GPU vendor's MFT (`mf-hw`) and Microsoft's AVC DX12 encoder
    // (`mf-dx12`) are checked like any hardware encoder: both are submitted, a pass is kept and
    // served, and Microsoft's software MFT (`mf-ms`) never is.
    const windows = (): MediaCapabilities =>
      ({ ...answer(), encoders: [encoder("mf-hw", "gpu", true), encoder("mf-dx12", "gpu", true), encoder("mf-ms", "os", false, false), encoder("svt-av1", "software", false, false)] }) as MediaCapabilities;
    const q = encoderQuality({ serverData: serverData(), now: () => AT });
    expect(q.unchecked(windows())).toEqual([
      { backend: "mf-hw", codec: "h264" },
      { backend: "mf-dx12", codec: "h264" },
    ]);
    const r = result(true);
    const check = (backend: string, psnr: number) => ({ ...r.checks[0]!, backend, class: "gpu" as const, worst: { psnr, ssim: 0.995 } });
    q.record(windows(), { ...r, checks: [check("mf-hw", 50.4), check("mf-dx12", 47.1)] });
    const a = q.annotate(windows());
    expect(row(a, "mf-hw")?.exportQuality).toEqual({ pass: true, psnr: 50.4, ssim: 0.995, at: "2026-11-18T16:00:00.000Z" });
    expect(row(a, "mf-dx12")?.exportQuality).toEqual({ pass: true, psnr: 47.1, ssim: 0.995, at: "2026-11-18T16:00:00.000Z" });
    expect(row(a, "mf-ms")?.exportQuality).toBeUndefined();
    expect(q.unchecked(windows())).toEqual([]);
  });

  describe("a result is kept only under the row on the adapter the check ran on (Windows dual GPU)", () => {
    const IGPU = { vendorId: 0x8086, deviceId: 0x46a6, driverMajor: 31 };
    const DGPU = { vendorId: 0x10de, deviceId: 0x2684, driverMajor: 32 };
    const onRow = (adapter: typeof IGPU | undefined): MediaCapabilities =>
      ({ ...answer(), encoders: [{ ...encoder("videotoolbox", "os", true, false), ...(adapter ? { adapter } : {}) }] }) as MediaCapabilities;
    const checkedOn = (adapter: typeof IGPU | undefined): EncoderQualityResult => {
      const r = result(true);
      const { adapter: _, ...c } = r.checks[0]!;
      return { ...r, checks: [{ ...c, ...(adapter ? { adapter } : {}) }] };
    };

    test("a_check_on_another_adapter_is_not_kept", async () => {
      const sd = serverData();
      const logs: string[] = [];
      const submitted: string[] = [];
      const engine = {
        submit: (_o: unknown, spec: { kind: string }) => Effect.sync(() => (submitted.push(spec.kind), { id: `j${submitted.length}` })),
        wait: (ids: ReadonlyArray<string>) => Effect.sync(() => [{ id: ids[0], kind: MEDIA_ENCODER_QUALITY, state: "succeeded", result: checkedOn(DGPU) }]),
      } as never;
      const q = encoderQuality({ serverData: sd, engine, now: () => AT, log: (m) => logs.push(m) });
      q.answered(onRow(IGPU));
      await q.settled();
      expect(submitted).toHaveLength(1);
      expect(row(q.annotate(onRow(IGPU)), "videotoolbox")?.exportQuality).toBeUndefined();
      expect(q.unchecked(onRow(IGPU))).toEqual([{ backend: "videotoolbox", codec: "h264" }]);
      expect(logs).toContain("finisherd: the quality check of videotoolbox ran on another GPU than the capability answer's; not kept");
      // Not resubmitted this run.
      q.answered(onRow(IGPU));
      await q.settled();
      expect(submitted).toHaveLength(1);
      expect((JSON.parse(readFileSync(join(sd, ENCODER_QUALITY_FILE), "utf8")) as { entries: unknown[] }).entries).toEqual([]);
    });

    test("a_check_without_an_adapter_is_not_kept_for_a_bound_row", () => {
      const q = encoderQuality({ serverData: serverData(), now: () => AT });
      q.record(onRow(IGPU), checkedOn(undefined));
      expect(row(q.annotate(onRow(IGPU)), "videotoolbox")?.exportQuality).toBeUndefined();
    });

    test("a_check_on_an_adapter_is_not_kept_for_an_unbound_row", () => {
      const q = encoderQuality({ serverData: serverData(), now: () => AT });
      q.record(onRow(undefined), checkedOn(IGPU));
      expect(row(q.annotate(onRow(undefined)), "videotoolbox")?.exportQuality).toBeUndefined();
    });

    test("a_check_on_the_rows_adapter_is_kept", () => {
      const q = encoderQuality({ serverData: serverData(), now: () => AT });
      q.record(onRow(IGPU), checkedOn(IGPU));
      expect(row(q.annotate(onRow(IGPU)), "videotoolbox")?.exportQuality?.pass).toBe(true);
      // Another driver major on the same GPU is another adapter state: not kept.
      const r = encoderQuality({ serverData: serverData(), now: () => AT });
      r.record(onRow(IGPU), checkedOn({ ...IGPU, driverMajor: 30 }));
      expect(row(r.annotate(onRow(IGPU)), "videotoolbox")?.exportQuality).toBeUndefined();
      // Neither bound: kept.
      const n = encoderQuality({ serverData: serverData(), now: () => AT });
      n.record(onRow(undefined), checkedOn(undefined));
      expect(row(n.annotate(onRow(undefined)), "videotoolbox")?.exportQuality?.pass).toBe(true);
    });
  });
});
