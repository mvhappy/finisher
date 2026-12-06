// The macOS half of the shared GPU shader cache (7C Task 21, #876; `shader-cache-metal.ts`):
// `finisherd` records Finisher's own Metal shader archive by running the recorder itself (a
// recorder is injected here; the real one, unconfined `fin-workers media --metal-archive`, is
// `crates/fin-workers/tests/self_sandbox_macos.rs`'s), checks the file and publishes it
// read-only; a media worker gets its path and a read grant on it alone, only for the OS build it
// was recorded on. Rows: record and publish, the key current, another OS build, refused output,
// a failing recorder, a new server reading the last generation.
import { chmodSync, existsSync, lstatSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { JobOwner, JobView } from "@finisher/contracts";
import { Effect } from "effect";
import { afterAll, beforeAll, describe, expect, test } from "vitest";
import { until } from "./support/jobs.ts";
import { DIR_LINK, tryFileLink } from "./support/link-or-skip.ts";
import { toFinError } from "../src/errors.ts";
import { SHADER_CACHE_DIR, ShaderCache, type ShaderCacheOptions } from "../src/media/shader-cache.ts";
import { macosBuild, METAL_ARCHIVE, type MetalRecorder } from "../src/media/shader-cache-metal.ts";

const M4 = { backend: "metal", deviceType: "IntegratedGpu", name: "Apple M4", vendor: 0, device: 0, driverMajor: null, driverId: "2d3adedff11b61f1", software: false };
const BUILD = { version: "0.1.0", renderVersion: 2, shaderDigest: "00112233aabbccdd" };
const report = (gpu: object | null = M4) => ({ codecs: { video: [] }, gpu, worker: { ...BUILD, sandbox: "seatbelt" } });
const answer = { pipelines: 37, adapter: M4, mesa: false, workerVersion: BUILD.version, renderVersion: BUILD.renderVersion, shaderDigest: BUILD.shaderDigest };
/** Metal's serialised-archive header and some body. */
const ARCHIVE = Buffer.concat([Buffer.from([0xcb, 0xfe, 0xba, 0xbe]), Buffer.from("archive body")]);

/** A recorder that writes `bytes` (or does `act`) and answers like `fin-workers --metal-archive`. */
function recorder(act: (file: string) => void = (f) => writeFileSync(f, ARCHIVE)): MetalRecorder & { calls: string[] } {
  const calls: string[] = [];
  const r = async (file: string) => {
    calls.push(file);
    act(file);
    return answer;
  };
  return Object.assign(r, { calls });
}

function bound(o: Partial<ShaderCacheOptions> & { serverData: string }, rec: MetalRecorder, probe: object | "fails" = report()) {
  const submits: string[] = [];
  const logs: string[] = [];
  const cache = new ShaderCache({ warm: true, platform: "darwin", osBuild: "26A434", recordMetal: rec, log: (m) => logs.push(m), ...o });
  const engine = { submit: (_: JobOwner, req: { kind: string }) => (submits.push(req.kind), Effect.succeed({ id: "w1" } as JobView)) };
  cache.bind(engine as never, () => (probe === "fails" ? Effect.fail(toFinError(new Error("no probe"))) : Effect.succeed(probe as never)));
  return { cache, submits, logs };
}

/** Starts the check (the first spawn) and waits for it. */
async function check(cache: ShaderCache) {
  cache.spawn("/srv/jobs/j1/tmp");
  return cache.checked();
}

let work: string;
beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-shader-cache-metal-")));
});
afterAll(() => rmSync(work, { recursive: true, force: true }));
const serverData = () => realpathSync(mkdtempSync(join(work, "sd-")));

describe("the Metal archive", () => {
  test("a_new_key_records_publishes_read_only_and_grants_the_file_alone", async () => {
    const sd = serverData();
    const rec = recorder();
    const { cache, submits } = bound({ serverData: sd }, rec);
    expect(cache.spawn("/srv/jobs/j1/tmp")).toEqual({ env: {}, reads: [] });
    expect(await cache.checked()).toBe("recorded");
    expect(submits).toEqual([]);
    expect(rec.calls).toHaveLength(1);
    const root = join(sd, SHADER_CACHE_DIR);
    expect(rec.calls[0]?.startsWith(join(root, ".rec-"))).toBe(true);
    expect(existsSync(rec.calls[0] as string)).toBe(false);
    const c = cache.current();
    expect(c?.metal).toBe(METAL_ARCHIVE);
    const path = join(root, c?.generation ?? "", METAL_ARCHIVE);
    expect(readFileSync(path)).toEqual(ARCHIVE);
    expect(statSync(path).mode & 0o777).toBe(0o444);
    expect(cache.spawn("/srv/jobs/j2/tmp")).toEqual({ env: { FIN_METAL_ARCHIVE: path }, reads: [path] });
    expect(readdirSync(root).sort()).toEqual(["current.json", c?.generation].sort());
    expect(JSON.parse(readFileSync(join(root, "current.json"), "utf8")).key.osBuild).toBe("26A434");

    // A new server with the same build reads it and records nothing.
    const again = bound({ serverData: sd }, recorder());
    expect(await check(again.cache)).toBe("current");
    expect(again.cache.spawn("/srv/jobs/j3/tmp").reads).toEqual([path]);
  });

  test("another_os_build_is_not_handed_out_and_is_recorded_again", async () => {
    const sd = serverData();
    expect(await check(bound({ serverData: sd }, recorder()).cache)).toBe("recorded");
    const rec = recorder();
    const { cache } = bound({ serverData: sd, osBuild: "26B101" }, rec);
    expect(cache.spawn("/srv/jobs/j1/tmp")).toEqual({ env: {}, reads: [] });
    expect(await cache.checked()).toBe("recorded");
    expect(rec.calls).toHaveLength(1);
    expect(cache.spawn("/srv/jobs/j2/tmp").reads).toHaveLength(1);
  });

  test("refused_output_publishes_nothing_and_keeps_the_current_generation", async () => {
    const sd = serverData();
    const first = bound({ serverData: sd }, recorder());
    expect(await check(first.cache)).toBe("recorded");
    const kept = first.cache.current();
    const bad: Array<[string, (f: string) => void]> = [
      ["not a Metal archive", (f) => writeFileSync(f, "junk")],
      ["a link or a special file", (f) => symlinkSync("/etc/hosts", f)],
      ["an entry that is not the archive", (f) => (writeFileSync(f, ARCHIVE), writeFileSync(`${f}.extra`, "x"))],
      ["nothing", () => {}],
    ];
    for (const [why, act] of bad) {
      const { cache, logs } = bound({ serverData: sd, osBuild: "26C1" }, recorder(act));
      expect(await check(cache), why).toBe("recordFailed");
      expect(logs.join("\n"), why).toMatch(why === "nothing" ? /left no Metal archive/ : new RegExp(why));
      expect(cache.current(), why).toEqual(kept);
      expect(readdirSync(join(sd, SHADER_CACHE_DIR)).filter((e) => e.startsWith(".rec-")), why).toEqual([]);
    }
  });

  test("a_failing_recorder_or_no_probe_or_off_records_nothing", async () => {
    const sd = serverData();
    const failing: MetalRecorder = async () => {
      throw new Error("fin-workers --metal-archive ended 1: GPU_UNAVAILABLE");
    };
    const f = bound({ serverData: sd }, failing);
    expect(await check(f.cache)).toBe("recordFailed");
    expect(f.logs.join("\n")).toMatch(/was not recorded: .*GPU_UNAVAILABLE/);
    expect(f.cache.current()).toBeUndefined();

    const rec = recorder();
    expect(await check(bound({ serverData: sd }, rec, "fails").cache)).toBe("noProbe");
    expect(await check(bound({ serverData: sd }, rec, report(null)).cache)).toBe("noAdapter");
    const off = bound({ serverData: sd, enabled: false }, rec);
    expect(off.cache.spawn("/srv/jobs/j1/tmp")).toEqual({ env: {}, reads: [] });
    expect(await off.cache.checked()).toBeUndefined();
    const notWarming = bound({ serverData: sd, warm: false }, rec);
    expect(await check(notWarming.cache)).toBeUndefined();
    expect(rec.calls).toEqual([]);
  });

  test("a_jobs_output_is_never_published_on_macos", async () => {
    const sd = serverData();
    const { cache, logs } = bound({ serverData: sd }, recorder());
    const job = join(sd, "jobs", "j1");
    mkdirSync(join(job, "out", "cache"), { recursive: true });
    writeFileSync(join(job, "out", "cache", METAL_ARCHIVE), ARCHIVE);
    expect(await cache.publish(job, answer)).toEqual({ dbs: 0, kept: true });
    expect(cache.current()).toBeUndefined();
    expect(existsSync(join(sd, SHADER_CACHE_DIR))).toBe(false);
    expect(logs.join("\n")).toMatch(/not published on macOS/);
  });

  test("an_out_of_date_key_stops_the_grant_until_a_new_recording_publishes", async () => {
    const sd = serverData();
    expect(await check(bound({ serverData: sd }, recorder()).cache)).toBe("recorded");
    let release: () => void = () => {};
    const gate = new Promise<void>((r) => (release = r));
    const slow = recorder();
    const newer = { ...answer, shaderDigest: "ffeeddccbbaa9988" };
    const slowRec: MetalRecorder = async (file, a) => {
      await gate;
      await slow(file, a);
      return newer;
    };
    // Another shader build answers: the old archive is handed out until the check says so.
    const { cache } = bound({ serverData: sd }, slowRec, { ...report(), worker: { ...BUILD, shaderDigest: "ffeeddccbbaa9988", sandbox: "seatbelt" } });
    expect(cache.spawn("/srv/jobs/j1/tmp").reads).toHaveLength(1);
    await until(() => slow.calls.length === 0 && cache.spawn("/srv/jobs/j2/tmp").reads.length === 0);
    release();
    expect(await cache.checked()).toBe("recorded");
    expect(cache.spawn("/srv/jobs/j3/tmp").reads).toHaveLength(1);
  });

  test("a_recording_for_another_key_is_not_published_and_the_grant_stays_off", async () => {
    const sd = serverData();
    expect(await check(bound({ serverData: sd }, recorder()).cache)).toBe("recorded");
    const currentJson = () => readFileSync(join(sd, SHADER_CACHE_DIR, "current.json"), "utf8");
    const before = currentJson();
    // The check asks for a new shader build; the recorder answers with the old one.
    const { cache, logs } = bound({ serverData: sd }, recorder(), { ...report(), worker: { ...BUILD, shaderDigest: "ffeeddccbbaa9988", sandbox: "seatbelt" } });
    expect(await check(cache)).toBe("recordFailed");
    expect(logs.join("\n")).toMatch(/not the one the check asked for/);
    expect(cache.spawn("/srv/jobs/j2/tmp")).toEqual({ env: {}, reads: [] });
    expect(currentJson(), "nothing published on disk").toBe(before);
  });

  test("an_unknown_os_build_hands_out_nothing", async () => {
    const sd = serverData();
    const { cache } = bound({ serverData: sd, osBuild: undefined }, recorder());
    expect(await check(cache)).toBe("recorded");
    expect(cache.current()?.metal).toBe(METAL_ARCHIVE);
    expect(cache.spawn("/srv/jobs/j2/tmp")).toEqual({ env: {}, reads: [] });
  });

  test("a_truncated_archive_or_a_linked_generation_is_not_loaded_and_is_recorded_again", async () => {
    for (const damage of ["truncated", "linked", "linkedArchive"] as const) {
      const sd = serverData();
      const first = bound({ serverData: sd }, recorder());
      expect(await check(first.cache)).toBe("recorded");
      const root = join(sd, SHADER_CACHE_DIR);
      const gen = first.cache.current()?.generation ?? "";
      if (damage === "truncated") {
        const file = join(root, gen, METAL_ARCHIVE);
        chmodSync(file, 0o644);
        writeFileSync(file, ARCHIVE.subarray(0, 6));
      } else if (damage === "linked") {
        const elsewhere = realpathSync(mkdtempSync(join(work, "gen-")));
        writeFileSync(join(elsewhere, METAL_ARCHIVE), ARCHIVE);
        chmodSync(join(root, gen, METAL_ARCHIVE), 0o644);
        rmSync(join(root, gen), { recursive: true, force: true });
        symlinkSync(elsewhere, join(root, gen), DIR_LINK);
      } else {
        const elsewhere = join(realpathSync(mkdtempSync(join(work, "arc-"))), METAL_ARCHIVE);
        writeFileSync(elsewhere, ARCHIVE);
        const file = join(root, gen, METAL_ARCHIVE);
        chmodSync(file, 0o644);
        rmSync(file);
        // Windows without the file symlink privilege: the other two damages still ran.
        if (!tryFileLink(elsewhere, file)) continue;
      }
      const rec = recorder();
      const after = bound({ serverData: sd }, rec);
      expect(after.cache.current(), damage).toBeUndefined();
      expect(after.cache.spawn("/srv/jobs/j1/tmp"), damage).toEqual({ env: {}, reads: [] });
      expect(await after.cache.checked(), damage).toBe("recorded");
      expect(rec.calls, damage).toHaveLength(1);
    }
  });

  test("a_recording_a_stopped_server_left_is_swept_at_the_next_start", async () => {
    const sd = serverData();
    expect(await check(bound({ serverData: sd }, recorder()).cache)).toBe("recorded");
    const root = join(sd, SHADER_CACHE_DIR);
    mkdirSync(join(root, ".rec-left"));
    writeFileSync(join(root, ".rec-left", METAL_ARCHIVE), ARCHIVE);
    bound({ serverData: sd, warm: false }, recorder());
    expect(readdirSync(root).filter((e) => e.startsWith(".rec-"))).toEqual([]);
  });

  test("a_damaged_generation_is_not_loaded", async () => {
    const sd = serverData();
    const first = bound({ serverData: sd }, recorder());
    expect(await check(first.cache)).toBe("recorded");
    const path = join(sd, SHADER_CACHE_DIR, first.cache.current()?.generation ?? "", METAL_ARCHIVE);
    chmodSync(path, 0o644);
    rmSync(path);
    const after = bound({ serverData: sd, warm: false }, recorder());
    expect(after.cache.current()).toBeUndefined();
    expect(after.cache.spawn("/srv/jobs/j1/tmp")).toEqual({ env: {}, reads: [] });
  });
});

test.runIf(process.platform === "darwin")("macos_build_reads_this_machines_build", () => {
  expect(macosBuild()).toMatch(/^[0-9]{2}[A-Z][0-9]{1,5}[a-z]?$/);
  const p = join(work, "SystemVersion.plist");
  writeFileSync(p, "<dict><key>ProductBuildVersion</key>\n\t<string>26A434</string></dict>");
  expect(macosBuild(p)).toBe("26A434");
  expect(macosBuild(join(work, "absent"))).toBeUndefined();
  expect(lstatSync(p).isFile()).toBe(true);
});
