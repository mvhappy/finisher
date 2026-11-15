// The export preflight in finisherd (6E plan Task 8b, Decisions 9, 16 and 17): the destination
// rules (`media/destination.ts`, shared with looks), free space (`media/space.ts`), the start-up
// sweep of commit temporaries, the layer verdicts this build can give before 6D, and the facts
// gathered over a real engine (`media/preflight.ts`) into fin-node's `exportPreflight`.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { FinError } from "@finisher/contracts";
import type { FormatTemplate, RangeRefs } from "@finisher/core-types";
import { blake3Hex, Engine, templateFind } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test } from "vitest";
import { toFinError } from "../src/errors.ts";
import { lookDestination as lookFromKind } from "../src/jobs/kinds/media.look.ts";
import { mediaCapabilities } from "../src/media/caps.ts";
import { EXPORTS_RECORD, exportDestination, exportScopes, lookDestination, readExportRecord, recordExport, sweepExportTemporaries } from "../src/media/destination.ts";
import { exportPreflightOf, layerFacts, resolveTemplate } from "../src/media/preflight.ts";
import { freeBytes } from "../src/media/space.ts";

let work: string;
const engines: Engine[] = [];

beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-render-preflight-")));
});

afterEach(async () => {
  for (const e of engines.splice(0)) await e.close();
});

afterAll(() => rmSync(work, { recursive: true, force: true }));

/** A project folder with its protected folders, resolved (macOS: `/var` is a link). */
function project(): string {
  const dir = realpathSync(mkdtempSync(join(work, "proj-")));
  mkdirSync(join(dir, ".finisher"));
  mkdirSync(join(dir, "assets"));
  return dir;
}

const av1Web = (): FormatTemplate => {
  const t = templateFind("av1-web");
  if (t === null) throw new Error("av1-web is first-party");
  return t;
};

describe("export destinations (Decision 17)", () => {
  test("export_destination_default_name", async () => {
    const dir = project();
    const d = await exportDestination(dir, undefined, "export", "tl1-av1-web", false);
    expect(d).toEqual({ path: join(dir, "workspace", "shared", "exports", "tl1-av1-web.mp4"), file: { external: false, path: "workspace/shared/exports/tl1-av1-web.mp4" } });
    // A check makes nothing; the commit's own call creates the folder.
    expect(existsSync(join(dir, "workspace"))).toBe(false);
    const qa = await exportDestination(dir, undefined, "qaRender", "tl1-av1-web", false);
    expect(qa.file).toEqual({ external: false, path: "workspace/shared/qa/tl1-av1-web.mp4" });
    const made = await exportDestination(dir, undefined, "export", "tl1-av1-web", false, [], { create: true });
    expect(made.problem).toBeUndefined();
    expect(statSync(join(dir, "workspace", "shared", "exports")).isDirectory()).toBe(true);
    // `--out` relative to the project folder.
    expect((await exportDestination(dir, "cuts/final.mp4", "export", "ignored", false)).file).toEqual({ external: false, path: "cuts/final.mp4" });
  });

  test("export_destination_refuses_finisher_assets_serverdata", async () => {
    const dir = project();
    const sd = realpathSync(mkdtempSync(join(work, "sd-")));
    const problem = async (out: string): Promise<string | undefined> => (await exportDestination(dir, out, "export", "x", false, [sd])).problem;
    for (const out of [".finisher/x.mp4", ".Finisher/x.mp4", "a/.FINISHER/b/x.mp4", "assets/x.mp4", "./assets/../assets/x.mp4", "shots/../assets/x.mp4", join(sd, "x.mp4"), join(sd, "jobs", "x.mp4")]) {
      expect(await problem(out), out).toBe("protected");
    }
    if (process.platform !== "win32") {
      // By identity: links into each protected folder.
      symlinkSync(join(dir, "assets"), join(dir, "to-assets"));
      symlinkSync(join(dir, ".finisher"), join(dir, "to-finisher"));
      symlinkSync(sd, join(dir, "to-sd"));
      for (const out of ["to-assets/x.mp4", "to-finisher/y/x.mp4", "to-sd/x.mp4"]) expect(await problem(out), out).toBe("protected");
    }
    // Nothing made by any of them.
    expect(readdirSync(dir).filter((n) => !n.startsWith("to-")).sort()).toEqual([".finisher", "assets"]);
    expect(readdirSync(sd)).toEqual([]);
    // A file named like a protected folder is just a file; an unprotected server-data path is a folder.
    expect(await problem("assets.mp4")).toBeUndefined();
    expect((await exportDestination(dir, join(sd, "x.mp4"), "export", "x", false)).problem).toBeUndefined();
  });

  test("export_destination_exists_without_overwrite", async () => {
    const dir = project();
    mkdirSync(join(dir, "out"));
    writeFileSync(join(dir, "out", "a.mp4"), "old");
    expect((await exportDestination(dir, "out/a.mp4", "export", "x", false)).problem).toBe("exists");
    expect((await exportDestination(dir, "out/a.mp4", "export", "x", true)).problem).toBeUndefined();
    // Overwrite replaces a file, never a folder or a link.
    mkdirSync(join(dir, "out", "d.mp4"));
    expect((await exportDestination(dir, "out/d.mp4", "export", "x", true)).problem).toBe("exists");
    if (process.platform !== "win32") {
      symlinkSync(join(dir, "out", "a.mp4"), join(dir, "out", "l.mp4"));
      expect((await exportDestination(dir, "out/l.mp4", "export", "x", true)).problem).toBe("exists");
    }
    // The default name too.
    mkdirSync(join(dir, "workspace", "shared", "exports"), { recursive: true });
    writeFileSync(join(dir, "workspace", "shared", "exports", "tl1-av1-web.mp4"), "old");
    expect((await exportDestination(dir, undefined, "export", "tl1-av1-web", false)).problem).toBe("exists");
  });

  test("export_destination_bad_name", async () => {
    const dir = project();
    for (const name of ["a/b", "a\\b", "CON", "con", "LPT1", "nul", "a\u0007b", "a\u202eb", "", ".", "..", "x".repeat(300)]) {
      expect((await exportDestination(dir, undefined, "export", name, false)).problem, JSON.stringify(name)).toBe("name");
    }
    for (const out of ["CON.mp4", "sub/aux.mp4", "a\u0001.mp4", "clip.mov", "clip", "dir/\u0000x.mp4", "a\nb/x.mp4"]) {
      expect((await exportDestination(dir, out, "export", "x", false)).problem, JSON.stringify(out)).toBe("name");
    }
    // A control character never reaches the reported form.
    const bad = await exportDestination(dir, "a\u0001.mp4", "export", "x", false);
    expect(JSON.stringify(bad.file)).not.toContain("\\u0001");
    // `.MP4` is still an MP4; the extension is not case-sensitive.
    expect((await exportDestination(dir, "loud.MP4", "export", "x", false)).problem).toBeUndefined();
  });

  test("export_destination_not_writable", async () => {
    const dir = project();
    writeFileSync(join(dir, "afile"), "x");
    expect((await exportDestination(dir, "afile/sub/x.mp4", "export", "x", false)).problem).toBe("notWritable");
    expect((await exportDestination(dir, "afile/sub/x.mp4", "export", "x", false, [], { create: true })).problem).toBe("notWritable");
  });

  test("export_destination_outside_project_is_external", async () => {
    const dir = project();
    const outside = realpathSync(mkdtempSync(join(work, "outside-")));
    const d = await exportDestination(dir, join(outside, "reel.mp4"), "export", "x", false);
    expect(d).toEqual({ path: join(outside, "reel.mp4"), file: { external: true, name: "reel.mp4" } });
    // The name only: no part of the folder's path is in the reported form.
    expect(JSON.stringify(d.file)).not.toContain(outside);
    // Inside the project through a link is inside, by its project-relative path.
    if (process.platform !== "win32") {
      symlinkSync(join(dir), join(outside, "back"));
      expect((await exportDestination(dir, join(outside, "back", "r.mp4"), "export", "x", false)).file).toEqual({ external: false, path: "r.mp4" });
    }
  });

  test("export_destination_out_needs_project_write", () => {
    expect(exportScopes(undefined)).toEqual(["project.read", "jobs.submit"]);
    expect(exportScopes("x.mp4")).toEqual(["project.read", "jobs.submit", "project.write"]);
  });
});

describe("free space", () => {
  test("freeBytes measures the volume of the nearest existing folder", async () => {
    const free = await freeBytes(join(work, "no", "such", "folder"));
    expect(Number.isSafeInteger(free) && free > 0).toBe(true);
  });
});

describe("the start-up sweep (Decision 16)", () => {
  test("sweep_removes_leftover_temporaries", async () => {
    const sd = realpathSync(mkdtempSync(join(work, "sd-sweep-")));
    const dest = realpathSync(mkdtempSync(join(work, "dest-sweep-")));
    const gone = join(work, "never-made", "x.mp4");
    await recordExport(sd, { job: "j1", path: join(dest, "reel.mp4") });
    await recordExport(sd, { job: "j2", path: gone });
    expect((await readExportRecord(sd)).map((e) => e.job)).toEqual(["j1", "j2"]);
    expect(existsSync(join(sd, ...EXPORTS_RECORD))).toBe(true);
    // A dead process's temporary (pid 2^31 − 2 never runs), a live one's (this process's parent),
    // the committed file, a stranger's file and a temporary of another name.
    const dead = `.reel.mp4.fin-shm-${2 ** 31 - 2}-0.tmp`;
    const live = `.reel.mp4.fin-shm-${process.ppid}-3.tmp`;
    for (const n of [dead, live, "reel.mp4", "notes.txt", `.other.mp4.fin-shm-${2 ** 31 - 2}-0.tmp`]) writeFileSync(join(dest, n), "x");
    if (process.platform !== "win32") symlinkSync(join(dest, "notes.txt"), join(dest, `.reel.mp4.fin-shm-${2 ** 31 - 2}-1.tmp`));
    const removed = await sweepExportTemporaries(sd);
    expect(removed).toEqual([join(dest, dead)]);
    expect(readdirSync(dest).sort()).toEqual(
      [live, "reel.mp4", "notes.txt", `.other.mp4.fin-shm-${2 ** 31 - 2}-0.tmp`, ...(process.platform === "win32" ? [] : [`.reel.mp4.fin-shm-${2 ** 31 - 2}-1.tmp`])].sort(),
    );
    // Nothing recorded: nothing to sweep; an unreadable record is no record.
    const empty = realpathSync(mkdtempSync(join(work, "sd-empty-")));
    expect(await sweepExportTemporaries(empty)).toEqual([]);
    mkdirSync(join(empty, "media"));
    writeFileSync(join(empty, ...EXPORTS_RECORD), "{ not json");
    expect(await sweepExportTemporaries(empty)).toEqual([]);
  });
});

describe("layer verdicts before export moves onto Pictures (Task 19)", () => {
  test("captions, graphics, images and nested items are LAYER_UNAVAILABLE {reason: notYet}; clips and adjustment layers are drawn", () => {
    const refs: RangeRefs = {
      assets: ["a1", "g1"],
      fonts: [],
      unmeasured: [],
      items: [
        { item: "c1", kind: "clip", assets: ["a1"] },
        { item: "n1", kind: "nested", assets: [] },
        { item: "cap1", kind: "caption", assets: [] },
        { item: "g1", kind: "graphic", assets: ["g1"] },
        { item: "i1", kind: "image", assets: [] },
        { item: "adj1", kind: "adjustment", assets: [] },
      ],
    };
    expect(layerFacts(refs)).toEqual(
      ["n1", "cap1", "g1", "i1"].map((item, i) => ({ code: "LAYER_UNAVAILABLE", item, details: { reason: "notYet", kind: ["nested", "caption", "graphic", "image"][i] } })),
    );
  });
});

describe("templates", () => {
  test("a bare name is first-party; a pack reference goes to the registry", async () => {
    expect((await Effect.runPromise(resolveTemplate("av1-web"))).name).toBe("av1-web");
    const nope = await Effect.runPromise(Effect.flip(resolveTemplate("reel")));
    expect(nope).toMatchObject({ code: "NOT_FOUND", details: { template: "reel" } });
    const noPacks = await Effect.runPromise(Effect.flip(resolveTemplate("@acme/pack:reel")));
    expect(noPacks.code).toBe("NOT_FOUND");
    const reel = { ...av1Web(), name: "reel" };
    const viaPack = await Effect.runPromise(resolveTemplate("@acme/pack:reel", (ref) => (ref === "@acme/pack:reel" ? Effect.succeed({ template: reel }) : Effect.die(ref))));
    expect(viaPack).toBe(reel);
  });
});

// ---- The facts over a real engine ----

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: 2, ops });

/** A 16-bit stereo WAV at 48 kHz, `frames` of silence. */
function writeWav(path: string, frames: number): void {
  const data = Buffer.alloc(frames * 4);
  const h = Buffer.alloc(44);
  h.write("RIFF", 0);
  h.writeUInt32LE(36 + data.length, 4);
  h.write("WAVE", 8);
  h.write("fmt ", 12);
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(2, 22);
  h.writeUInt32LE(48_000, 24);
  h.writeUInt32LE(48_000 * 4, 28);
  h.writeUInt16LE(4, 32);
  h.writeUInt16LE(16, 34);
  h.write("data", 36);
  h.writeUInt32LE(data.length, 40);
  writeFileSync(path, Buffer.concat([h, data]));
}

/** The fast fingerprint of a file under 192 KiB: BLAKE3 of size, mtime and the whole file. */
function smallFingerprint(path: string): string {
  const bytes = readFileSync(path);
  const head = Buffer.alloc(16);
  head.writeBigUInt64LE(BigInt(bytes.length), 0);
  head.writeBigInt64LE(statSync(path, { bigint: true }).mtimeNs, 8);
  return `fp1:${blake3Hex(Buffer.concat([head, bytes]))}`;
}

/** Every entry below `dir`, as relative paths. */
function tree(dir: string): string[] {
  if (!existsSync(dir)) return [];
  return (readdirSync(dir, { recursive: true }) as string[]).sort();
}

/** A real engine over a project whose audio track holds a 1 s WAV (ok, decodable). */
async function setup() {
  const serverData = realpathSync(mkdtempSync(join(work, "sd-")));
  const dir = join(realpathSync(mkdtempSync(join(work, "p-"))), "p");
  const engine = await Engine.create(serverData, dir, "Render", "30");
  engines.push(engine);
  const wav = join(work, `tone-${engines.length}.wav`);
  writeWav(wav, 24_000);
  await engine.commit(tx("t1", 0, [{ op: "asset.add", id: "$a1", path: wav, duration: "1/2", audio: { sampleRate: 48000, channels: 2 }, fingerprint: smallFingerprint(wav) }]));
  const snap = JSON.parse(await engine.snapshot("main")) as { rev: number; project: { assets: object } };
  const asset = Object.keys(snap.project.assets)[0]!;
  await engine.commit(tx("t2", snap.rev, [{ op: "item.insert", id: "$i1", track: "t2", at: "0", duration: "1/2", mode: "overwrite", kind: "clip", asset, sourceIn: "0" }]));
  const projects = {
    onBranch: <A>(projectId: string, branch: string, f: (e: Engine, b: string) => Promise<string>) =>
      projectId !== engine.projectId ? Effect.fail(toFinError(new Error("unknown project"))) : Effect.tryPromise({ try: async () => JSON.parse(await f(engine, branch)) as A, catch: toFinError }),
    dirOf: () => dir,
  };
  // A capability cache over an engine that counts what it is asked to run: preflight reads the
  // cached answer only, never asks (asking is a job).
  const submits: unknown[] = [];
  const caps = mediaCapabilities({
    engine: {
      submit: (_owner, spec) => {
        submits.push(spec);
        return Effect.die("preflight submitted a job");
      },
      wait: () => Effect.die("preflight waited on a job"),
    },
  });
  return { serverData, dir, engine, projects, caps, submits, pid: engine.projectId };
}

const run = <A>(e: Effect.Effect<A, FinError>) => Effect.runPromise(e);

describe("the facts gathered (Decision 9)", () => {
  test("preflight_touches_no_job_dir_and_submits_nothing", async () => {
    const s = await setup();
    const before = { sd: tree(s.serverData), dir: tree(s.dir) };
    const deps = { serverData: s.serverData, projects: s.projects, caps: s.caps.current, freeBytes: async () => 1e12 };
    const ok = await run(exportPreflightOf(deps, { projectId: s.pid, branch: "main", timeline: "tl1", template: av1Web(), purpose: "export" }));
    expect(ok.report).toEqual({ refusals: [], warnings: [] });
    expect(ok.facts).toMatchObject({ purpose: "export", template: { name: "av1-web" }, destination: { file: { external: false, path: "workspace/shared/exports/tl1-av1-web.mp4" }, freeBytes: 1e12, serverDataFreeBytes: 1e12 } });
    expect(ok.facts.layers ?? []).toEqual([]);
    expect(ok.destination.path).toBe(join(s.dir, "workspace", "shared", "exports", "tl1-av1-web.mp4"));
    // One with refusals: an existing destination and a protected one.
    const refused = await run(exportPreflightOf(deps, { projectId: s.pid, branch: "main", timeline: "tl1", template: av1Web(), purpose: "export", out: "assets/x.mp4" }));
    expect(refused.report.refusals.map((r) => [r.code, (r.details as { reason?: string }).reason])).toEqual([["EXPORT_DESTINATION", "protected"]]);
    expect(s.submits).toEqual([]);
    expect({ sd: tree(s.serverData), dir: tree(s.dir) }).toEqual(before);
    expect(existsSync(join(s.serverData, "jobs"))).toBe(before.sd.includes("jobs"));
  });

  test("free_space_refused", async () => {
    const s = await setup();
    const asked: string[] = [];
    const freeBytesStub = async (dir: string) => {
      asked.push(dir);
      return dir.startsWith(s.serverData) ? 1e12 : 1000;
    };
    const r = await run(exportPreflightOf({ serverData: s.serverData, projects: s.projects, freeBytes: freeBytesStub }, { projectId: s.pid, branch: "main", timeline: "tl1", template: av1Web(), purpose: "export" }));
    expect(r.facts.destination).toMatchObject({ freeBytes: 1000, serverDataFreeBytes: 1e12 });
    expect(r.report.refusals.map((e) => e.code)).toEqual(["EXPORT_DESTINATION"]);
    expect(r.report.refusals[0]?.details).toMatchObject({ reason: "space" });
    expect(asked).toContain(s.serverData);
  });

  test("layer verdicts reach the report; renderFacts' own refusals fail typed", async () => {
    const s = await setup();
    const snap = JSON.parse(await s.engine.snapshot("main")) as { rev: number };
    // An adjustment layer (drawn on the export path) over the range: no verdict.
    await s.engine.commit(tx("t3", snap.rev, [{ op: "item.insert", id: "$adj", track: "t1", at: "0", duration: "1/2", mode: "overwrite", kind: "adjustment" }]));
    const deps = { serverData: s.serverData, projects: s.projects, freeBytes: async () => 1e12 };
    const req = { projectId: s.pid, branch: "main", timeline: "tl1", template: av1Web(), purpose: "export" } as const;
    const adjusted = await run(exportPreflightOf(deps, req));
    expect(adjusted.facts.layers ?? []).toEqual([]);
    expect(adjusted.report.refusals).toEqual([]);
    // An image (not drawn on the export path yet) on another video track: refused before submit.
    const snap2 = JSON.parse(await s.engine.snapshot("main")) as { rev: number };
    await s.engine.commit(
      tx("t4", snap2.rev, [
        { op: "track.add", id: "$v2", timeline: "tl1", kind: "video" },
        { op: "asset.add", id: "$img", kind: "image", path: join(work, "gone.png"), fingerprint: "fp1:x", image: { width: 4, height: 3 } },
        { op: "item.insert", id: "$im", track: "$v2", at: "0", duration: "1/2", mode: "overwrite", kind: "image", asset: "$img" },
      ]),
    );
    const r = await run(exportPreflightOf(deps, req));
    expect(r.facts.layers).toEqual([{ code: "LAYER_UNAVAILABLE", item: expect.any(String), details: { reason: "notYet", kind: "image" } }]);
    expect(r.report.refusals.map((e) => e.code)).toEqual(["ORIGINALS_MISSING", "LAYER_UNAVAILABLE"]);
    const past = await Effect.runPromise(Effect.flip(exportPreflightOf(deps, { projectId: s.pid, branch: "main", timeline: "tl1", from: "0", to: "9", template: av1Web(), purpose: "export" })));
    expect(past.code).toBe("INVALID_RANGE");
  });
});

describe("the look destination, moved", () => {
  test("look_destination_unchanged", async () => {
    expect(lookFromKind).toBe(lookDestination);
    const dir = project();
    expect(await lookDestination(dir, undefined)).toBe(join(dir, "workspace", "shared", "look"));
    const code = async (out: string): Promise<string> => ((await lookDestination(dir, out).catch((e: FinError) => e)) as FinError).code;
    for (const out of [".finisher", "assets/frames", ".FINISHER/x"]) expect(await code(out), out).toBe("EXPORT_DESTINATION");
  });
});
