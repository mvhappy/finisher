// The export preflight in finisherd (6E plan Task 8b, Decisions 9, 16 and 17): the destination
// rules (`media/destination.ts`, shared with looks), free space (`media/space.ts`), the start-up
// sweep of commit temporaries, the layer verdicts this build can give before 6D, and the facts
// gathered over a real engine (`media/preflight.ts`) into fin-node's `exportPreflight`.
import { chmodSync, existsSync, watch, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, writeFileSync } from "node:fs";
import { hostname, tmpdir } from "node:os";
import { basename, join } from "node:path";
import type { FinError } from "@finisher/contracts";
import { type FormatTemplate, type OriginalFact, type RangeRefs, SCHEMA_VERSION } from "@finisher/core-types";
import { blake3Hex, Engine } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, describe, expect, test, vi } from "vitest";
import { toFinError } from "../src/errors.ts";
import { lookDestination as lookFromKind } from "../src/jobs/kinds/media.look.ts";
import { mediaCapabilities } from "../src/media/caps.ts";
import { EXPORT_NAME_MAX, EXPORTS_RECORD, exportDestination, exportScopes, lookDestination, readExportRecord, recordExport } from "../src/media/destination.ts";
import { sweepExportTemporaries } from "../src/media/export-sweep.ts";
import { ORIGINAL_FS } from "../src/media/original-fs.ts";
import { exportPreflightOf, layerFacts, resolveTemplate, UNKNOWN_FREE_BYTES } from "../src/media/preflight.ts";
import { freeBytes } from "../src/media/space.ts";
import { packTemplate } from "./support/pack-templates.ts";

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
  const t = packTemplate("av1-web");
  if (t === null) throw new Error("av1-web is in the formats pack");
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
    // The project's state files (fin-sandbox PROJECT_STATE, #678 review): no folder is made at their names.
    for (const out of ["finisher.remembered.json/x.mp4", "finisher.rules.json/x.mp4", "finisher.project.json/x.mp4", "./shots/../finisher.remembered.json/y/x.mp4"]) {
      expect(await problem(out), out).toBe("protected");
      expect((await exportDestination(dir, out, "export", "x", false, [sd], { create: true })).problem, out).toBe("protected");
    }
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

  test("export_destination_windows_names_refused_everywhere (review 3)", async () => {
    const dir = project();
    // `assets:x.mp4` is an alternate data stream of the protected `assets` folder on NTFS.
    for (const out of ["assets:x.mp4", "a<b.mp4", "a>b.mp4", 'a"b.mp4', "a|b.mp4", "a?b.mp4", "a*b.mp4", "d:ir/x.mp4", "x.mp4/", "x.mp4\\", "dir./x.mp4", "dir /x.mp4", "sub/dir../x.mp4"]) {
      expect((await exportDestination(dir, out, "export", "x", false)).problem, JSON.stringify(out)).toBe("name");
    }
    for (const name of ["a:b", "a?b", "a*"]) expect((await exportDestination(dir, undefined, "export", name, false)).problem, name).toBe("name");
    // `.` and `..` components are a path's own spelling, not a name.
    expect((await exportDestination(dir, "./sub/../x.mp4", "export", "x", false)).problem).toBeUndefined();
  });

  test("export_destination_name_leaves_room_for_the_commit_temporary (review 2)", async () => {
    // `fin_shm::temp_name`: `.<name>.fin-shm-<pid>-<n>.tmp`, pid a u32 (10 digits), n a u64 (20).
    const worst = (name: string) => Buffer.byteLength(`.${name}.fin-shm-${2 ** 32 - 1}-${2n ** 64n - 1n}.tmp`);
    expect(EXPORT_NAME_MAX).toBe(210);
    const dir = project();
    const fits = `${"a".repeat(EXPORT_NAME_MAX - 4)}.mp4`;
    const over = `${"a".repeat(EXPORT_NAME_MAX - 3)}.mp4`;
    expect(worst(fits)).toBe(255);
    expect((await exportDestination(dir, fits, "export", "x", false)).problem).toBeUndefined();
    expect((await exportDestination(dir, over, "export", "x", false)).problem).toBe("name");
    expect((await exportDestination(dir, undefined, "export", "a".repeat(EXPORT_NAME_MAX - 4), false)).problem).toBeUndefined();
    expect((await exportDestination(dir, undefined, "export", "a".repeat(EXPORT_NAME_MAX - 3), false)).problem).toBe("name");
    // Bytes, not characters: a two-byte character counts twice.
    expect((await exportDestination(dir, `${"\u00e9".repeat((EXPORT_NAME_MAX - 4) / 2)}.mp4`, "export", "x", false)).problem).toBeUndefined();
    expect((await exportDestination(dir, `${"\u00e9".repeat((EXPORT_NAME_MAX - 4) / 2)}a.mp4`, "export", "x", false)).problem).toBe("name");
  });

  test.skipIf(process.platform === "win32")("export_destination_dangling_link_into_a_protected_place (review, optional)", async () => {
    const dir = project();
    symlinkSync(join(dir, "assets", "not-yet"), join(dir, "dangle"));
    symlinkSync(join(dir, "dangle"), join(dir, "dangle2"));
    for (const out of ["dangle/x.mp4", "dangle/deeper/x.mp4", "dangle2/x.mp4"]) expect((await exportDestination(dir, out, "export", "x", false)).problem, out).toBe("protected");
    // A dangling link elsewhere resolves to where it points.
    const outside = realpathSync(mkdtempSync(join(work, "outside-")));
    symlinkSync(join(outside, "later"), join(dir, "elsewhere"));
    expect(await exportDestination(dir, "elsewhere/x.mp4", "export", "x", false)).toEqual({ path: join(outside, "later", "x.mp4"), file: { external: true, name: "x.mp4" } });
    // A loop of links is not writable, never a hang.
    symlinkSync(join(dir, "loop-b"), join(dir, "loop-a"));
    symlinkSync(join(dir, "loop-a"), join(dir, "loop-b"));
    expect((await exportDestination(dir, "loop-a/x.mp4", "export", "x", false)).problem).toBe("notWritable");
    // Looks share the rule.
    const code = ((await lookDestination(dir, "dangle/frames").catch((e: FinError) => e)) as FinError).code;
    expect(code).toBe("EXPORT_DESTINATION");
    expect(existsSync(join(dir, "assets", "not-yet"))).toBe(false);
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

describe("confinement by file identity (Task 14 review)", () => {
  // macOS and Windows fold names when comparing paths (`inside`); on a case-sensitive volume
  // `Project` and `project` are two folders. Confinement asks the file system instead.
  test.skipIf(process.platform === "win32")("confined_case_sibling_refused_under_case_folding: `Project` beside `project` is outside", async () => {
    const base = realpathSync(mkdtempSync(join(work, "case-")));
    const dir = join(base, "project");
    const sibling = join(base, "Project");
    mkdirSync(dir);
    let oneFolder = false;
    try {
      mkdirSync(sibling);
      oneFolder = statSync(dir).ino === statSync(sibling).ino;
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code !== "EEXIST") throw e;
      oneFolder = true; // a case-insensitive volume (APFS's default): `Project` is `project`
    }
    if (oneFolder) {
      // Here `Project` is the project folder itself, spelled otherwise: a confined export there
      // passes, and its commit walks from the project's real root, never from the other spelling.
      const st = statSync(dir, { bigint: true });
      expect(statSync(sibling, { bigint: true }).ino).toBe(st.ino);
      const there = await exportDestination(dir, join(sibling, "x.mp4"), "export", "x", false, [], { confine: true });
      expect(there.problem).toBeUndefined();
      expect(there.confined).toEqual({ root: realpathSync(dir), rootId: `${st.dev}:${st.ino}`, path: join(realpathSync(dir), "x.mp4") });
      return;
    }
    const before = process.env.FIN_TEST_FOLD_PATHS;
    process.env.FIN_TEST_FOLD_PATHS = "1";
    vi.resetModules();
    try {
      const folded = await import("../src/media/destination.ts");
      // The simulated macOS branch folds names: the sibling reads as the project...
      expect(folded.inside(join(sibling, "x.mp4"), dir)).toBe(true);
      // ...but a confined destination there is refused, and one inside still passes.
      expect((await folded.exportDestination(dir, join(sibling, "x.mp4"), "export", "x", false, [], { confine: true })).problem).toBe("protected");
      const ok = await folded.exportDestination(dir, join(dir, "cuts", "x.mp4"), "export", "x", false, [], { confine: true });
      expect(ok.problem).toBeUndefined();
      // What the confined commit takes: the real root, its identity, and the file below it.
      const st = statSync(dir, { bigint: true });
      expect(ok.confined).toEqual({ root: realpathSync(dir), rootId: `${st.dev}:${st.ino}`, path: join(realpathSync(dir), "cuts", "x.mp4") });
      expect((await folded.exportDestination(dir, join(dir, "cuts", "x.mp4"), "export", "x", false)).confined).toBeUndefined();
      // A person's export may go there (Decision 17).
      expect((await folded.exportDestination(dir, join(sibling, "x.mp4"), "export", "x", false)).problem).toBeUndefined();
    } finally {
      if (before === undefined) delete process.env.FIN_TEST_FOLD_PATHS;
      else process.env.FIN_TEST_FOLD_PATHS = before;
      vi.resetModules();
    }
  });

  test("export_destination_pin_for_person_commit (#1057)", async () => {
    const dir = project();
    const dirSt = statSync(dir, { bigint: true });
    // Inside the project: pinned to the project root, without creating folders.
    const inProj = await exportDestination(dir, "deliver/sub/x.mp4", "export", "x", false, [], { pin: true });
    expect(inProj.problem).toBeUndefined();
    expect(inProj.confined).toEqual({ root: dir, rootId: `${dirSt.dev}:${dirSt.ino}`, path: join(dir, "deliver", "sub", "x.mp4") });
    expect(existsSync(join(dir, "deliver"))).toBe(false);
    // Outside the project: pinned to the nearest existing folder, without creating folders.
    const outside = realpathSync(mkdtempSync(join(work, "pin-ext-")));
    const outSt = statSync(outside, { bigint: true });
    const extMissing = await exportDestination(dir, join(outside, "nested", "x.mp4"), "export", "x", false, [], { pin: true });
    expect(extMissing.problem).toBeUndefined();
    expect(extMissing.confined).toEqual({ root: outside, rootId: `${outSt.dev}:${outSt.ino}`, path: join(outside, "nested", "x.mp4") });
    expect(existsSync(join(outside, "nested"))).toBe(false);
    const existingSub = join(outside, "here");
    mkdirSync(existingSub);
    const subSt = statSync(existingSub, { bigint: true });
    const extHere = await exportDestination(dir, join(existingSub, "x.mp4"), "export", "x", false, [], { pin: true });
    expect(extHere.problem).toBeUndefined();
    expect(extHere.confined).toEqual({ root: existingSub, rootId: `${subSt.dev}:${subSt.ino}`, path: join(existingSub, "x.mp4") });
  });

  test.skipIf(process.platform === "win32")("export_destination_guard_refuses_link_to_protected_descendant_after_resolve (#1057)", async () => {
    const dir = project();
    const assetsDeep = join(dir, "assets", "deep");
    mkdirSync(join(assetsDeep, "sub"), { recursive: true });
    const outside = realpathSync(mkdtempSync(join(work, "guard-gap-")));
    const deliver = join(outside, "deliver");
    const sub = join(deliver, "sub");
    mkdirSync(sub, { recursive: true });
    // Between `resolveThroughLinks` and `guard()`'s ancestor identity scan, swap `deliver`
    // for a symlink directly to `assets/deep` (a protected descendant not itself in `guarded`).
    let swapped = false;
    const origRealpath = ORIGINAL_FS.realpath.bind(ORIGINAL_FS);
    const spy = vi.spyOn(ORIGINAL_FS, "realpath").mockImplementation(async (p, o) => {
      const res = await origRealpath(p, o);
      if (!swapped && res === sub) {
        swapped = true;
        rmSync(deliver, { recursive: true });
        symlinkSync(assetsDeep, deliver);
      }
      return res;
    });
    try {
      const d = await exportDestination(dir, join(sub, "x.mp4"), "export", "x", false, [], { pin: true });
      expect(swapped).toBe(true);
      expect(d.problem).toBe("protected");
      expect(d.confined).toBeUndefined();
    } finally {
      spy.mockRestore();
    }
  });
});

describe("free space", () => {
  test("freeBytes measures the volume of the nearest existing folder", async () => {
    const free = await freeBytes(join(work, "no", "such", "folder"));
    expect(Number.isSafeInteger(free) && free > 0).toBe(true);
  });
});

describe("the start-up sweep (Decision 16)", () => {
  test("sweep_removes_only_this_hosts_recorded_temporaries (review 4)", async () => {
    const sd = realpathSync(mkdtempSync(join(work, "sd-sweep-")));
    const dest = realpathSync(mkdtempSync(join(work, "dest-sweep-")));
    const gone = join(work, "never-made", "x.mp4");
    // pid 2^31 − 2 and − 3 never run here.
    const dead = 2 ** 31 - 2;
    const otherDead = 2 ** 31 - 3;
    await recordExport(sd, { job: "j1", path: join(dest, "reel.mp4"), host: hostname(), pid: dead });
    await recordExport(sd, { job: "j2", path: gone, host: hostname(), pid: dead });
    // A shared folder: another host's finisherd copies `clip.mp4` there.
    await recordExport(sd, { job: "j3", path: join(dest, "clip.mp4"), host: "another-host", pid: dead });
    // This host, but a copy whose process still runs (this process's parent).
    await recordExport(sd, { job: "j4", path: join(dest, "live.mp4"), host: hostname(), pid: process.ppid });
    expect((await readExportRecord(sd)).map((e) => [e.job, e.pid])).toEqual([
      ["j1", dead],
      ["j2", dead],
      ["j3", dead],
      ["j4", process.ppid],
    ]);
    expect(existsSync(join(sd, ...EXPORTS_RECORD))).toBe(true);
    const ours = `.reel.mp4.fin-shm-${dead}-0.tmp`;
    const ours2 = `.reel.mp4.fin-shm-${dead}-17.tmp`;
    // Same name, another process (another host's copy into the shared folder): never ours.
    const stranger = `.reel.mp4.fin-shm-${otherDead}-0.tmp`;
    const otherHost = `.clip.mp4.fin-shm-${dead}-0.tmp`;
    const live = `.live.mp4.fin-shm-${process.ppid}-3.tmp`;
    for (const n of [ours, ours2, stranger, otherHost, live, "reel.mp4", "notes.txt", `.other.mp4.fin-shm-${dead}-0.tmp`]) writeFileSync(join(dest, n), "x");
    if (process.platform !== "win32") symlinkSync(join(dest, "notes.txt"), join(dest, `.reel.mp4.fin-shm-${dead}-1.tmp`));
    const removed = await sweepExportTemporaries(sd);
    expect(removed).toEqual([join(dest, ours), join(dest, ours2)].sort());
    expect(readdirSync(dest).sort()).toEqual(
      [stranger, otherHost, live, "reel.mp4", "notes.txt", `.other.mp4.fin-shm-${dead}-0.tmp`, ...(process.platform === "win32" ? [] : [`.reel.mp4.fin-shm-${dead}-1.tmp`])].sort(),
    );
    // An entry without its host and pid (written before they were recorded) matches nothing.
    writeFileSync(join(sd, ...EXPORTS_RECORD), JSON.stringify({ version: 1, exports: [{ job: "old", path: join(dest, "reel.mp4") }] }));
    writeFileSync(join(dest, ours), "x");
    expect(await sweepExportTemporaries(sd)).toEqual([]);
    expect(existsSync(join(dest, ours))).toBe(true);
    // Nothing recorded: nothing to sweep; an unreadable record is no record.
    const empty = realpathSync(mkdtempSync(join(work, "sd-empty-")));
    expect(await sweepExportTemporaries(empty)).toEqual([]);
    mkdirSync(join(empty, "media"));
    writeFileSync(join(empty, ...EXPORTS_RECORD), "{ not json");
    expect(await sweepExportTemporaries(empty)).toEqual([]);
  });

  test.skipIf(process.platform === "win32")("sweep_refuses_swapped_folder_link_and_leaves_target_untouched (#1057)", async () => {
    const sd = realpathSync(mkdtempSync(join(work, "sd-sweep-swap-")));
    const dir = project();
    const assetsDir = join(dir, "assets");
    const deliver = join(dir, "deliver");
    mkdirSync(deliver);
    const dead = 2 ** 31 - 5;
    const victim = join(assetsDir, `.reel.mp4.fin-shm-${dead}-0.tmp`);
    writeFileSync(victim, "must survive");
    const dirSt = statSync(dir, { bigint: true });
    await recordExport(sd, { job: "j-pinned", path: join(deliver, "reel.mp4"), host: hostname(), pid: dead, root: dir, rootId: `${dirSt.dev}:${dirSt.ino}` });
    // Also an older entry without root/rootId: walking from `/` without following links still refuses.
    await recordExport(sd, { job: "j-legacy", path: join(deliver, "reel.mp4"), host: hostname(), pid: dead });
    rmSync(deliver, { recursive: true });
    symlinkSync(assetsDir, deliver);
    expect(await sweepExportTemporaries(sd)).toEqual([]);
    expect(readFileSync(victim, "utf8")).toBe("must survive");
  });
});

describe("layer verdicts on the export path over Pictures (Task 19)", () => {
  test("clips, captions, graphics, images, nested items and adjustment layers are drawn: no verdict", () => {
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
    expect(layerFacts(refs)).toEqual([]);
  });

  test("a generator item is LAYER_UNAVAILABLE {reason: notYet} (arch D47: no source until 8H)", () => {
    const refs: RangeRefs = { assets: [], fonts: [], unmeasured: [], items: [{ item: "gen1", kind: "generator", assets: [] }] };
    expect(layerFacts(refs)).toEqual([{ code: "LAYER_UNAVAILABLE", item: "gen1", details: { reason: "notYet", kind: "generator" } }]);
  });

  test("both sides of each listed transition are LAYER_UNAVAILABLE {reason: notYet, transition, transitionKind}, an audio track's too", () => {
    const refs: RangeRefs = {
      assets: ["a1"],
      fonts: [],
      unmeasured: [],
      items: [
        { item: "c1", kind: "clip", assets: ["a1"] },
        { item: "c2", kind: "clip", assets: ["a1"] },
        { item: "s1", kind: "clip", assets: ["a1"] },
        { item: "s2", kind: "clip", assets: ["a1"] },
      ],
      transitions: [
        { id: "tr1", between: ["c1", "c2"], kind: "@acme/fx:wipe" },
        { id: "tr2", between: ["s1", "s2"], kind: "@acme/fx:swoosh" },
      ],
    };
    const side = (item: string, transition: string, transitionKind: string) => ({ code: "LAYER_UNAVAILABLE", item, details: { reason: "notYet", transition, transitionKind } });
    expect(layerFacts(refs)).toEqual([side("c1", "tr1", "@acme/fx:wipe"), side("c2", "tr1", "@acme/fx:wipe"), side("s1", "tr2", "@acme/fx:swoosh"), side("s2", "tr2", "@acme/fx:swoosh")]);
  });

  test("a range without transitions (an older engine's refs) has no transition facts", () => {
    expect(layerFacts({ assets: [], fonts: [], unmeasured: [], items: [] })).toEqual([]);
  });
});

describe("the mask list's verdicts (arch D47, #314)", () => {
  const ok = (asset: string, kind: OriginalFact["kind"] = "matte"): OriginalFact => ({ asset, kind, state: "ok" });
  const refsOf = (items: RangeRefs["items"], more: Partial<RangeRefs> = {}): RangeRefs => ({ assets: [], fonts: [], unmeasured: [], items, ...more });

  test("each list entry whose matte is unavailable is MATTE_MISSING {item, mask, matte, reason}; a legacy mask's stays the worker's", () => {
    const masks = [
      { mask: "mk1", matte: "m1" },
      { mask: "mk2", matte: "m2" },
      { mask: "mk3", matte: "m3" },
      { mask: "mk4", matte: "m4" },
      { mask: "mk5" },
      { mask: "mk6", track: "t9" },
    ];
    const refs = refsOf([
      { item: "c1", kind: "clip", assets: [], masks },
      { item: "c2", kind: "clip", assets: ["m2"] },
    ]);
    const originals = [ok("m1"), { asset: "m2", kind: "matte", state: "missing" }, ok("m3", "media"), { asset: "m4", state: "missing" }] satisfies OriginalFact[];
    const missing = (mask: string, matte: string, reason: string) => ({ code: "MATTE_MISSING", item: "c1", details: { matte, mask, reason } });
    expect(layerFacts(refs, originals)).toEqual([missing("mk2", "m2", "missing"), missing("mk3", "m3", "notAMatte"), missing("mk4", "m4", "notAMatte")]);
  });

  test("a list past 16 entries is MEDIA_LIMIT {limit: masks} and no entry of it is checked; a frame past 4 composites is MEDIA_LIMIT {limit: matteTracks}", () => {
    const over = Array.from({ length: 17 }, (_, i) => ({ mask: `mk${i}`, matte: "gone" }));
    const refs = refsOf([{ item: "c1", kind: "clip", assets: [], masks: over }], { composites: 5 });
    expect(layerFacts(refs, [])).toEqual([
      { code: "MEDIA_LIMIT", item: "c1", details: { limit: "masks", count: 17, max: 16 } },
      { code: "MEDIA_LIMIT", details: { limit: "matteTracks", count: 5, max: 4 } },
    ]);
    expect(layerFacts(refsOf([], { composites: 4 }), [])).toEqual([]);
  });

  test("a layer a matte track holds that an export cannot draw is reported on each reader, through nested tracks with via", () => {
    const refs = refsOf(
      [
        { item: "c1", kind: "clip", assets: [], masks: [{ mask: "mk1", track: "t3" }] },
        { item: "g1", kind: "generator", assets: [] },
        { item: "c3", kind: "clip", assets: [], masks: [{ mask: "mk2", track: "t4" }] },
        { item: "i4", kind: "generator", assets: [] },
        { item: "i5", kind: "image", assets: [] },
        { item: "c5", kind: "clip", assets: [], masks: [{ mask: "mk5", track: "t3" }] },
      ],
      {
        mattes: [
          { item: "c1", mask: "mk1", track: "t3", items: ["g1", "c3"] },
          { item: "c3", mask: "mk2", track: "t4", items: ["i4", "i5"] },
          { item: "c5", mask: "mk5", track: "t3", items: ["c3"] },
        ],
      },
    );
    const own = (item: string, kind: string) => ({ code: "LAYER_UNAVAILABLE", item, details: { reason: "notYet", kind } });
    const on = (item: string, details: object) => ({ code: "LAYER_UNAVAILABLE", item, details: { reason: "notYet", ...details } });
    const via = [{ track: "t3", source: "c3", mask: "mk2" }];
    expect(layerFacts(refs, [])).toEqual([
      own("g1", "generator"),
      own("i4", "generator"),
      on("c1", { mask: "mk1", track: "t3", source: "g1" }),
      on("c1", { mask: "mk1", track: "t4", source: "i4", via }),
      on("c3", { mask: "mk2", track: "t4", source: "i4" }),
      on("c5", { mask: "mk5", track: "t4", source: "i4", via }),
    ]);
  });
});

describe("templates", () => {
  test("a bare name goes through the bundled-name step; a pack reference to the registry", async () => {
    // P0 Task 8: no step, no template (the kernel keeps none of its own).
    const none = await Effect.runPromise(Effect.flip(resolveTemplate("av1-web")));
    expect(none).toMatchObject({ code: "NAME_UNQUALIFIED", details: { kind: "formatTemplate", name: "av1-web", candidates: [] } });
    const packOf = (ref: string) => (ref === "@acme/pack:av1-web" ? Effect.succeed({ id: "@acme/pack", version: "1.0.0", template: av1Web() }) : Effect.die(ref));
    expect(await Effect.runPromise(resolveTemplate("av1-web", packOf, (n) => Effect.succeed(`@acme/pack:${n}`)))).toEqual(av1Web());
    const noPacks = await Effect.runPromise(Effect.flip(resolveTemplate("@acme/pack:reel")));
    expect(noPacks.code).toBe("NOT_FOUND");
    const reel = { ...av1Web(), name: "reel" };
    const viaPack = await Effect.runPromise(resolveTemplate("@acme/pack:reel", (ref) => (ref === "@acme/pack:reel" ? Effect.succeed({ id: "@acme/pack", version: "1.0.0", template: reel }) : Effect.die(ref))));
    expect(viaPack).toBe(reel);
  });
});

// ---- The facts over a real engine ----

const tx = (txId: string, baseRev: number, ops: unknown[]) => JSON.stringify({ txId, author: "test", branch: "main", baseRev, schemaVersion: SCHEMA_VERSION, ops });
/** The linked folder at `work` the fixtures' files outside the project are named below (arch D40). */
const WORK_FOLDER = "01jf0000000000000000000wk1";
const inWork = (name: string) => ({ root: { kind: "folder", id: WORK_FOLDER }, path: name });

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

/** The fast fingerprint of a file under 192 KiB (`fp2`): BLAKE3 of its size and the whole file. */
function smallFingerprint(path: string): string {
  const bytes = readFileSync(path);
  const head = Buffer.alloc(8);
  head.writeBigUInt64LE(BigInt(bytes.length), 0);
  return `fp2:${blake3Hex(Buffer.concat([head, bytes]))}`;
}

/** Every entry below `dir`, as relative paths. */
function tree(dir: string): string[] {
  if (!existsSync(dir)) return [];
  return (readdirSync(dir, { recursive: true }) as string[]).sort();
}

/**
 * Resolves once the project's lease folder holds this server's beat (`leases/<deviceHash>.beat`,
 * created by the lease's first beat, then rewritten in place): the beat thread writes it some
 * time after the engine takes the lease, so a tree snapshot before it can see a file appear that
 * nothing under test wrote (#1044's race, here in TS). Event-driven: no polling, the test's
 * timeout the only guard.
 */
async function beaten(projectDir: string): Promise<void> {
  const leases = join(projectDir, ".finisher", "leases");
  const has = () => readdirSync(leases).some((n) => n.endsWith(".beat"));
  await new Promise<void>((resolve, reject) => {
    const w = watch(leases, () => {
      if (has()) {
        w.close();
        resolve();
      }
    });
    w.on("error", reject);
    // Checked after the watch is armed, so a beat between the two is not missed.
    if (has()) {
      w.close();
      resolve();
    }
  });
}

/** A real engine over a project whose audio track holds a 1 s WAV (ok, decodable). */
async function setup() {
  const serverData = realpathSync(mkdtempSync(join(work, "sd-")));
  const dir = join(realpathSync(mkdtempSync(join(work, "p-"))), "p");
  const engine = await Engine.create(serverData, dir, "Render", "30");
  engines.push(engine);
  const wav = join(work, `tone-${engines.length}.wav`);
  writeWav(wav, 24_000);
  const roots = JSON.stringify({ project: dir, libraries: {}, folders: { [WORK_FOLDER]: work } });
  await engine.commit(tx("t1", 0, [{ op: "asset.add", id: "$a1", location: inWork(basename(wav)), duration: "1/2", audio: { sampleRate: 48000, channels: 2 }, fingerprint: smallFingerprint(wav) }]));
  const snap = JSON.parse(await engine.snapshot("main")) as { rev: number; project: { assets: object } };
  const asset = Object.keys(snap.project.assets)[0]!;
  await engine.commit(tx("t2", snap.rev, [{ op: "item.insert", id: "$i1", track: "t2", at: "0", duration: "1/2", mode: "overwrite", kind: "clip", asset, sourceIn: "0" }]));
  const projects = {
    onBranch: <A>(projectId: string, branch: string, f: (e: Engine, b: string, roots: string) => Promise<string>) =>
      projectId !== engine.projectId ? Effect.fail(toFinError(new Error("unknown project"))) : Effect.tryPromise({ try: async () => JSON.parse(await f(engine, branch, roots)) as A, catch: toFinError }),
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
    // The lease's one beat file first: it is the engine's, not the preflight's (#1044).
    await beaten(s.dir);
    const before = { sd: tree(s.serverData), dir: tree(s.dir) };
    const deps = { serverData: s.serverData, projects: s.projects, caps: s.caps.current, freeBytes: async () => 1e12 };
    const ok = await run(exportPreflightOf(deps, { projectId: s.pid, branch: "main", timeline: "tl1", template: av1Web(), purpose: "export" }));
    expect(ok.report).toEqual({ refusals: [], warnings: [] });
    expect(ok.facts).toMatchObject({ purpose: "export", template: { name: "av1-web" }, destination: { file: { external: false, path: "workspace/shared/exports/tl1-av1-web.mp4" }, freeBytes: 1e12, serverDataFreeBytes: 1e12 } });
    expect(ok.facts.layers ?? []).toEqual([]);
    expect(ok.destination.path).toBe(join(s.dir, "workspace", "shared", "exports", "tl1-av1-web.mp4"));
    // One with refusals: a protected destination.
    const refused = await run(exportPreflightOf(deps, { projectId: s.pid, branch: "main", timeline: "tl1", template: av1Web(), purpose: "export", out: "assets/x.mp4" }));
    expect(refused.report.refusals.map((r) => [r.code, (r.details as { reason?: string }).reason])).toEqual([["EXPORT_DESTINATION", "protected"]]);
    expect(s.submits).toEqual([]);
    expect({ sd: tree(s.serverData), dir: tree(s.dir) }).toEqual(before);
    expect(existsSync(join(s.serverData, "jobs"))).toBe(before.sd.includes("jobs"));
    // And an existing one (made here, after the tree was compared).
    mkdirSync(join(s.dir, "workspace", "shared", "exports"), { recursive: true });
    writeFileSync(join(s.dir, "workspace", "shared", "exports", "tl1-av1-web.mp4"), "old");
    const exists = await run(exportPreflightOf(deps, { projectId: s.pid, branch: "main", timeline: "tl1", template: av1Web(), purpose: "export" }));
    expect(exists.report.refusals.map((r) => [r.code, (r.details as { reason?: string }).reason])).toEqual([["EXPORT_DESTINATION", "exists"]]);
    expect(s.submits).toEqual([]);
    // `--overwrite` onto it: allowed on macOS and Linux; on Windows refused before any work, for
    // a person's export and an agent's alike, until plan 6E Batch G (#1057 ruling).
    const req = { projectId: s.pid, branch: "main", timeline: "tl1", template: av1Web(), purpose: "export", overwrite: true } as const;
    const replaces = await run(exportPreflightOf({ ...deps, platform: "linux" }, req));
    expect(replaces.report.refusals).toEqual([]);
    expect(replaces.destination.replaces).toBe(true);
    for (const confine of [false, true]) {
      const refused = await Effect.runPromise(Effect.flip(exportPreflightOf({ ...deps, platform: "win32" }, { ...req, confine })));
      expect(refused, String(confine)).toMatchObject({ code: "EXPORT_DESTINATION", message: "an export does not replace a file on Windows yet", details: { reason: "exists", file: { external: false, path: "workspace/shared/exports/tl1-av1-web.mp4" } }, fix: "remove the existing file or export under a new name" });
    }
    // A new name on Windows is no replace: not refused.
    const fresh = await run(exportPreflightOf({ ...deps, platform: "win32" }, { ...req, out: "workspace/shared/exports/new.mp4" }));
    expect(fresh.report.refusals).toEqual([]);
    expect(readFileSync(join(s.dir, "workspace", "shared", "exports", "tl1-av1-web.mp4"), "utf8")).toBe("old");
    expect(s.submits).toEqual([]);
  });

  // Not as root (it enters every folder), not on Windows (no mode bits).
  test.skipIf(process.platform === "win32" || process.getuid?.() === 0)("a destination under a folder this process cannot enter is listed, never thrown (review 1)", async () => {
    const s = await setup();
    const locked = join(work, `locked-${Date.now()}`);
    mkdirSync(join(locked, "sub"), { recursive: true });
    chmodSync(locked, 0o000);
    try {
      const master = packTemplate("master-16x9-1080p");
      if (master === null) throw new Error("master-16x9-1080p is in the formats pack");
      // The real free-space measure, which cannot stat below `locked`.
      const r = await run(exportPreflightOf({ serverData: s.serverData, projects: s.projects }, { projectId: s.pid, branch: "main", timeline: "tl1", template: master, purpose: "export", out: join(locked, "sub", "x.mp4") }));
      expect(r.destination.problem).toBe("notWritable");
      expect(r.facts.destination.freeBytes).toBe(UNKNOWN_FREE_BYTES);
      // Every refusal together: the template (no H.264 encoder here before Batch G) and the destination.
      expect(r.report.refusals.map((e) => [e.code, (e.details as { reason?: string }).reason])).toEqual([
        ["EXPORT_TEMPLATE_UNSUPPORTED", expect.anything()],
        ["EXPORT_DESTINATION", "notWritable"],
      ]);
    } finally {
      chmodSync(locked, 0o700);
    }
  });

  test("a failed free-space measure is unknown, not a failure", async () => {
    const s = await setup();
    const failing = async (dir: string) => {
      if (dir === s.serverData) throw Object.assign(new Error("EIO"), { code: "EIO" });
      return 1e12;
    };
    const r = await run(exportPreflightOf({ serverData: s.serverData, projects: s.projects, freeBytes: failing }, { projectId: s.pid, branch: "main", timeline: "tl1", template: av1Web(), purpose: "export" }));
    expect(r.facts.destination).toMatchObject({ freeBytes: 1e12, serverDataFreeBytes: UNKNOWN_FREE_BYTES });
    expect(r.report.refusals).toEqual([]);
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
    // An image (drawn on the export path since Task 19) whose original is gone: only that is refused.
    const snap2 = JSON.parse(await s.engine.snapshot("main")) as { rev: number };
    await s.engine.commit(
      tx("t4", snap2.rev, [
        { op: "track.add", id: "$v2", timeline: "tl1", kind: "video" },
        { op: "asset.add", id: "$img", kind: "image", location: inWork("gone.png"), fingerprint: `fp2:${"0".repeat(64)}`, image: { width: 4, height: 3 } },
        { op: "item.insert", id: "$im", track: "$v2", at: "0", duration: "1/2", mode: "overwrite", kind: "image", asset: "$img" },
      ]),
    );
    const r = await run(exportPreflightOf(deps, req));
    expect(r.facts.layers ?? []).toEqual([]);
    expect(r.report.refusals.map((e) => e.code)).toEqual(["ORIGINALS_MISSING"]);
    const past = await Effect.runPromise(Effect.flip(exportPreflightOf(deps, { projectId: s.pid, branch: "main", timeline: "tl1", from: "0", to: "9", template: av1Web(), purpose: "export" })));
    expect(past.code).toBe("INVALID_RANGE");
  });

  test("a matte track holding an image is drawn on the export path (Task 19): only its gone original refuses, on no reader (arch D47 plan step 7.1)", async () => {
    const s = await setup();
    const snap = JSON.parse(await s.engine.snapshot("main")) as { rev: number };
    // A hidden video track holding an image (drawn through `Pictures` since Task 19), read by an
    // adjustment layer's track mask.
    await s.engine.commit(
      tx("t3", snap.rev, [
        { op: "track.add", id: "$v2", timeline: "tl1", kind: "video" },
        { op: "track.set", track: "$v2", path: "mute", value: true },
        { op: "asset.add", id: "$img", kind: "image", location: inWork("gone.png"), fingerprint: `fp2:${"0".repeat(64)}`, image: { width: 4, height: 3 } },
        { op: "item.insert", id: "$im", track: "$v2", at: "0", duration: "1/2", mode: "overwrite", kind: "image", asset: "$img" },
        { op: "item.insert", id: "$adj", track: "t1", at: "0", duration: "1/2", mode: "overwrite", kind: "adjustment" },
        { op: "mask.add", item: "$adj", id: "$mk", mask: { source: { kind: "track", track: "$v2", channel: "alpha" } } },
      ]),
    );
    const deps = { serverData: s.serverData, projects: s.projects, freeBytes: async () => 1e12 };
    const r = await run(exportPreflightOf(deps, { projectId: s.pid, branch: "main", timeline: "tl1", template: av1Web(), purpose: "export" }));
    const items = r.facts.render.refs.items;
    const image = items.find((i) => i.kind === "image")?.item;
    const reader = items.find((i) => i.kind === "adjustment");
    const track = reader?.masks?.[0]?.track;
    expect(reader?.masks).toEqual([{ mask: expect.stringMatching(/^mk/), track: expect.any(String) }]);
    // The reader's folded list reads the hidden track, which holds the image: the walk saw it, and it is drawn.
    expect(r.facts.render.refs.mattes).toEqual([{ item: reader?.item, mask: reader?.masks?.[0]?.mask, track, items: [image] }]);
    expect(r.facts.layers ?? []).toEqual([]);
    expect(r.report.refusals.map((e) => e.code)).toEqual(["ORIGINALS_MISSING"]);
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

describe("a check that is running (6E Task 31 review)", () => {
  test("not_qualified_while_its_check_runs_says_so", async () => {
    // No export waits for a check: while the only H.264 encoder's check runs, the refusal says so.
    const s = await setup();
    const vt = { name: "videotoolbox", class: "os", direction: "encode", hw: true };
    const caps = {
      codecs: [{ codec: "h264", profile: "high", bitDepth: 8, decode: "hw", encode: "hw", backends: [{ ...vt, direction: "decode" }, vt] }],
      audio: [{ codec: "aac", decode: "sw", encode: "sw", backends: [{ name: "vo-aacenc", class: "software", direction: "encode", hw: false }] }],
      encoders: [{ backend: "videotoolbox", class: "os", codec: "h264", hw: true, intraOnly: false }],
      gpu: null,
      worker: { version: "0", renderVersion: 2, sandbox: "none", qualityCheck: 1 },
    } as never;
    const social = packTemplate("social-9x16-1080p") as FormatTemplate;
    const req = { projectId: s.pid, branch: "main", timeline: "tl1", template: social, purpose: "export" } as const;
    const deps = { serverData: s.serverData, projects: s.projects, caps: () => caps, freeBytes: async () => 1e12 };
    const asked: string[] = [];
    const checking = (codec: string) => (asked.push(codec), codec === "h264" ? ["videotoolbox"] : []);
    const r = await run(exportPreflightOf({ ...deps, checking }, req));
    const e = r.report.refusals.find((x) => x.code === "EXPORT_TEMPLATE_UNSUPPORTED");
    expect((e?.details as { missing: Array<{ reason: string }> }).missing[0]?.reason).toBe("notQualified");
    expect(e?.details).toMatchObject({ checking: true });
    expect(e?.fix).toMatch(/^a quality check of videotoolbox is running; retry in a minute, or `fin media caps --requalify`/);
    expect(asked).toEqual(["h264"]);
    // No check running: the plain refusal.
    const plain = await run(exportPreflightOf({ ...deps, checking: () => [] }, req));
    const p = plain.report.refusals.find((x) => x.code === "EXPORT_TEMPLATE_UNSUPPORTED");
    expect(p?.details).not.toHaveProperty("checking");
  });
});
