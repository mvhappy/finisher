// Linking and placing, and the asset limits (plan 7G Task 10, Decisions 9 and 10; OD4). A file
// under the project's `workspace/` probed with `place: true` is copied by the server into
// `assets/<stem>-<blake3:16>.<ext>` (by content, write-once, read-only) from a confined, bounded,
// hashed staging copy that is what gets probed and checked; the original is never changed. A file
// the user owns (the project folder outside `workspace/`, a library root) is linked where it lies.
// The limits (a placed copy: 2 GiB a media file or image; a linked file: none for those (#869);
// 16 MiB an SVG or Lottie template either way; fin-probe's type allow-list) are checked before
// anything probes or copies the file. A commit naming a workspace
// file as an asset's path is refused (`PATH_NOT_ALLOWED {reason: workspaceAsset}`); a commit
// naming a placement sets its `committedAt`.
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, realpathSync, rmSync, statSync, symlinkSync, truncateSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { AssetProbeAnswer, FinError, Principal } from "@finisher/contracts";
import { assetPlace, assetStageRewriteForTest, blake3Hex, probe as fileProbe } from "@finisher/fin-node";
import { Effect } from "effect";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { manualClock, systemIds } from "../src/agent/clock.ts";
import { AgentStore } from "../src/agent/store.ts";
import { type PlaceDeps, placingCommit, STAGING_DIR } from "../src/agent/workspace/place.ts";
import type { ChainProjects } from "../src/chain/resolve.ts";
import { type ControlStore, openControlStore } from "../src/control/db.ts";
import { type AssetProbeDeps, assetProbe } from "../src/handlers-asset.ts";
import { registerMediaKinds } from "../src/jobs/kinds/media.register.ts";
import { makeSvgChecks, type SvgChecks } from "../src/media/svg-check.ts";
import { makeTemplateChecks, type TemplateChecks } from "../src/media/template-check.ts";
import { probeFor } from "../src/probe.ts";
import { LOCAL } from "../src/principal.ts";
import { AgentServer } from "./support/agent-server.ts";
import { lottieTemplate, writeDotLottie } from "./support/dotlottie.ts";
import { closeTestEngines, type TestEngine, testEngine } from "./support/jobs.ts";
import { commit, generationOf, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";
import { DIR_LINK, symlinkOrSkip } from "./support/link-or-skip.ts";

const u32 = (n: number) => {
  const b = Buffer.alloc(4);
  b.writeUInt32BE(n);
  return b;
};
/** A PNG header of `w`×`h` (all the probe reads), then `pad` bytes. */
const png = (w: number, h: number, pad = 0, fill = 0) => {
  const ihdr = Buffer.concat([u32(w), u32(h), Buffer.from([8, 6, 0, 0, 0])]);
  return Buffer.concat([Buffer.from("89504e470d0a1a0a", "hex"), u32(13), Buffer.from("IHDR"), ihdr, u32(0), Buffer.alloc(pad, fill)]);
};
/** A sparse file of `size` bytes starting with `head`: `truncate` extends it with a hole, so no 2 GiB is ever written. */
const sparse = (path: string, head: Buffer | string, size: number) => {
  writeFileSync(path, head);
  truncateSync(path, size);
};
const svg = (body: string) => `<svg xmlns="http://www.w3.org/2000/svg" width="64" height="32">${body}</svg>`;
const MIB = 2 ** 20;

let work: string;
let projectDir: string;
let control: ControlStore;
let store: AgentStore;
let probes: string[];
let checked: number;

const projects = { isOpen: () => true, dirOf: () => projectDir, resolveBranch: (_: string, b: string) => Effect.succeed(b), branches: () => Effect.succeed([]) } as unknown as ChainProjects;
/** `s1`..`s4` are the project's sessions; any other folder under `workspace/` is none. */
const placing = (): PlaceDeps => ({ placements: store.placements, ensure: () => Effect.void, dirOf: () => projectDir, isSession: (p, s) => p === "p1" && /^s[1-4]$/.test(s), now: () => 1_000, lock: store.placements.lock });

/** `assetProbe`'s deps: the real probe, counted, and checks that count their calls (`checks` replaces them). */
function deps(over: Partial<AssetProbeDeps> = {}): AssetProbeDeps {
  return {
    registry: { ensure: () => Effect.void, snapshot: () => Effect.succeed({ rev: 1, project: {}, generation: { incarnation: "i", n: 0 } }) } as unknown as AssetProbeDeps["registry"],
    projects,
    place: placing(),
    probe: (who, d, id, path, as, stage) => {
      probes.push(path);
      return probeFor(who, d, id, path, as, stage);
    },
    svgChecks: { stagePath: () => join(work, `stage-${Math.random()}`), discard: async () => {}, check: () => ((checked += 1), Effect.die("no svg worker here")) } as unknown as SvgChecks,
    ...over,
  };
}
const run = (path: string, o: { place?: boolean; d?: AssetProbeDeps; who?: Principal } = {}) =>
  Effect.runPromise(assetProbe(o.d ?? deps(), o.who ?? LOCAL, "p1", path, undefined, "main", o.place === false ? undefined : true));
const fail = (path: string, o: { place?: boolean; d?: AssetProbeDeps } = {}) =>
  Effect.runPromise(Effect.flip(assetProbe(o.d ?? deps(), LOCAL, "p1", path, undefined, "main", o.place === false ? undefined : true))) as Promise<FinError>;

const ws = (...p: string[]) => join(projectDir, "workspace", ...p);
const write = (path: string, bytes: Buffer | string) => {
  mkdirSync(join(path, ".."), { recursive: true });
  writeFileSync(path, bytes);
  return path;
};
const assets = () => (existsSync(join(projectDir, "assets")) ? readdirSync(join(projectDir, "assets")) : []);
const staging = () => (existsSync(join(projectDir, STAGING_DIR)) ? readdirSync(join(projectDir, STAGING_DIR)) : []);
const blake3 = (bytes: Buffer) => blake3Hex(bytes);

beforeAll(() => {
  work = realpathSync(mkdtempSync(join(tmpdir(), "fin-asset-place-")));
});
afterAll(async () => {
  await closeTestEngines();
  rmSync(work, { recursive: true, force: true });
});
beforeEach(() => {
  projectDir = mkdtempSync(join(work, "P-"));
  mkdirSync(ws("s1"), { recursive: true });
  mkdirSync(ws("shared"), { recursive: true });
  const sd = mkdtempSync(join(work, "sd-"));
  const clock = manualClock(Date.now());
  control = openControlStore(sd, { serverId: "sid", checkpoint: false });
  store = new AgentStore(control, sd, clock, systemIds(clock));
  probes = [];
  checked = 0;
});
afterEach(async () => {
  await control.close();
});

describe("placing a workspace file", () => {
  test("workspace_file_is_copied_into_assets", async () => {
    const bytes = png(64, 48, 100);
    const src = write(ws("s1", "Logo v1.PNG"), bytes);
    const a: AssetProbeAnswer = await run(src);
    const hash = blake3(bytes);
    expect(a.placed).toEqual({ path: `assets/Logo-v1-${hash.slice(0, 16)}.png`, blake3: hash, copied: true });
    expect([a.kind, a.image]).toEqual(["image", { width: 64, height: 48 }]);
    const placed = join(projectDir, a.placed!.path);
    expect(readFileSync(placed)).toEqual(bytes);
    expect(statSync(placed).mode & 0o222).toBe(0);
    // The asset's fingerprint is the placed file's (its own modification time).
    expect(a.fingerprint).toBe((JSON.parse(await fileProbe(placed)) as { fingerprint: string }).fingerprint);
    // Probed once: the staged copy, never the workspace file.
    expect(probes).toHaveLength(1);
    expect(probes[0]!.startsWith(join(realpathSync(projectDir), STAGING_DIR))).toBe(true);
    expect(staging()).toEqual([]);
  });

  test("same_bytes_same_path", async () => {
    mkdirSync(ws("s2"));
    const bytes = png(8, 8, 10);
    const first = await run(write(ws("s1", "logo.png"), bytes));
    const second = await run(write(ws("s2", "logo.png"), bytes));
    expect(second.placed).toEqual({ ...first.placed, copied: false });
    expect(second.fingerprint).toBe(first.fingerprint);
    // A retry copies nothing either.
    expect((await run(ws("s1", "logo.png"))).placed?.copied).toBe(false);
    expect(assets()).toEqual([first.placed!.path.slice("assets/".length)]);
    // The stem is part of the name: other words for the same bytes are another (equal) copy.
    const other = await run(write(ws("shared", "brand.png"), bytes));
    expect(other.placed?.path).toBe(`assets/brand-${first.placed!.blake3.slice(0, 16)}.png`);
    // Other bytes under the same name are another file.
    const changed = await run(write(ws("s1", "logo.png"), png(8, 8, 11)));
    expect(changed.placed?.path).not.toBe(first.placed?.path);
    expect(staging()).toEqual([]);
  });

  test("source_mutated_during_copy", async () => {
    // Larger than the copy's first piece (1 MiB), so the rewrite lands while it is copied.
    const before = png(64, 48, 2 * MIB, 1);
    const after = png(640, 480, 3 * MIB, 2);
    const src = write(ws("s1", "swap.png"), before);
    assetStageRewriteForTest!(src, after);
    const a = await run(src);
    const placed = readFileSync(join(projectDir, a.placed!.path));
    // The probe, the name and the bytes are all the staged copy's: never the file as it is now.
    expect(a.image).toEqual({ width: 64, height: 48 });
    expect(a.placed!.blake3).toBe(blake3(placed));
    expect(a.placed!.path).toBe(`assets/swap-${blake3(placed).slice(0, 16)}.png`);
    // Compared by hash: a deep toEqual of MiB buffers takes seconds (#644).
    expect(blake3(placed.subarray(0, MIB))).toBe(blake3(before.subarray(0, MIB)));
    expect(blake3(readFileSync(src))).toBe(blake3(after));
    expect(a.fingerprint).toBe((JSON.parse(await fileProbe(join(projectDir, a.placed!.path))) as { fingerprint: string }).fingerprint);
  });

  test("symlink_substitution_refused", async () => {
    const outside = mkdtempSync(join(work, "outside-"));
    writeFileSync(join(outside, "secret.png"), png(4, 4));
    // The file a link, and a folder on its path a link.
    symlinkOrSkip(join(outside, "secret.png"), ws("s1", "x.png"), false);
    symlinkSync(outside, ws("s1", "d"), DIR_LINK);
    // Windows opens through a junction above the file and refuses where it led (`fin-probe`
    // `open_beneath`: the final path is outside the root), so the folder link is `outsideRoot` there.
    const viaFolder = process.platform === "win32" ? "outsideRoot" : "symlink";
    for (const [p, reason] of [[ws("s1", "x.png"), "symlink"], [ws("s1", "d", "secret.png"), viaFolder]] as const) {
      const e = await fail(p);
      expect([e.code, (e.details as { reason?: string }).reason], p).toEqual(["PATH_NOT_ALLOWED", reason]);
    }
    expect(assets()).toEqual([]);
    expect(staging()).toEqual([]);
    expect(probes).toEqual([]);
  });

  test("original_preserved", async () => {
    const bytes = png(16, 16, 50);
    const src = write(ws("shared", "keep.png"), bytes);
    const st = statSync(src);
    await run(src);
    expect(readFileSync(src)).toEqual(bytes);
    const now = statSync(src);
    expect([now.ino, now.mtimeMs, now.mode]).toEqual([st.ino, st.mtimeMs, st.mode]);
  });

  test("staging_cleaned_on_refusal", async () => {
    sparse(ws("s1", "big.svg"), svg(""), 16 * MIB + 1);
    expect((await fail(ws("s1", "big.svg"))).code).toBe("ASSET_TOO_LARGE");
    write(ws("s1", "tool.png"), Buffer.from("7f454c4602010100", "hex"));
    expect((await fail(ws("s1", "tool.png"))).code).toBe("ASSET_TYPE_UNSUPPORTED");
    // A refusal by the probe of the staged copy (a PNG with no pixels) names the workspace file.
    const e = await fail(write(ws("s1", "empty.png"), png(0, 0)));
    expect(e.code).toBe("UNSUPPORTED_CONTAINER");
    expect((e.details as { path: string }).path).toBe(ws("s1", "empty.png"));
    expect(staging()).toEqual([]);
    expect(assets()).toEqual([]);
  });

  test("placement_recorded", async () => {
    const a = await run(write(ws("s1", "rec.png"), png(2, 2)));
    expect(store.placements.get("p1", a.placed!.path)).toEqual({ projectId: "p1", path: a.placed!.path, blake3: a.placed!.blake3, sessionId: "s1", at: 1_000 });
    const b = await run(write(ws("shared", "shared.png"), png(3, 3)));
    expect(store.placements.get("p1", b.placed!.path)?.sessionId).toBeUndefined();
    expect(store.placements.committed("p1", [a.placed!.path], 2_000)).toBe(1);
    expect(store.placements.committed("p1", [a.placed!.path], 3_000)).toBe(0);
    expect(store.placements.get("p1", a.placed!.path)?.committedAt).toBe(2_000);
  });
});

describe("placing: names, sessions, races", () => {
  test("placed_ext_is_the_contents", async () => {
    // The extension is what the bytes are, never only what the agent named the file.
    const bytes = png(8, 8, 3);
    const h = blake3(bytes).slice(0, 16);
    expect((await run(write(ws("s1", "photo.jpg"), bytes))).placed?.path).toBe(`assets/photo-${h}.png`);
    expect((await run(write(ws("s1", "photo"), bytes))).placed?.path).toBe(`assets/photo-${h}.png`);
    expect((await run(write(ws("s1", "photo.svg"), bytes))).placed?.path).toBe(`assets/photo-${h}.png`);
    expect(assets()).toEqual([`photo-${h}.png`]);
  });

  test("a_folder_that_is_no_session_records_none", async () => {
    const a = await run(write(ws("not-a-session", "x.png"), png(2, 2)));
    expect(store.placements.get("p1", a.placed!.path)?.sessionId).toBeUndefined();
    const b = await run(write(ws("s2", "y.png"), png(3, 2)));
    expect(store.placements.get("p1", b.placed!.path)?.sessionId).toBe("s2");
  });

  test("concurrent_placements_of_the_same_bytes", async () => {
    const bytes = png(8, 8, 20);
    const srcs = ["s1", "s2", "s3", "s4", "shared"].map((s) => write(ws(s, "logo.png"), bytes));
    const all = await Promise.all(srcs.map((p) => run(p)));
    expect(new Set(all.map((a) => a.placed!.path)).size).toBe(1);
    expect(all.filter((a) => a.placed!.copied)).toHaveLength(1);
    expect(new Set(all.map((a) => a.fingerprint)).size).toBe(1);
    expect([assets().length, staging()]).toEqual([1, []]);
  });

  test("place_once_race_without_the_lock", async () => {
    // fin-store's no-replace chain on its own (two servers, or the lock bypassed): one copy wins,
    // the others find the same bytes there and agree on its name.
    const bytes = png(8, 8, 30);
    const dir = join(projectDir, STAGING_DIR);
    mkdirSync(dir, { recursive: true });
    mkdirSync(join(projectDir, "assets"));
    const staged = [0, 1, 2, 3, 4, 5].map((i) => write(join(dir, `race-${i}`), bytes));
    const placed = await Promise.all(staged.map((p) => assetPlace(p, join(projectDir, "assets"), "logo", "png")));
    expect(new Set(placed.map((p) => p.name))).toEqual(new Set([`logo-${blake3(bytes).slice(0, 16)}.png`]));
    expect(placed.filter((p) => p.created)).toHaveLength(1);
    expect(readFileSync(join(projectDir, "assets", placed[0]!.name))).toEqual(bytes);
  });
});

const FP = `fp2:${"0".repeat(64)}`;

describe("placingCommit", () => {
  const ops = (path: string) => ({ ops: [{ op: "asset.add", id: "$a", kind: "image", location: { root: { kind: "project" }, path }, fingerprint: FP, image: { width: 1, height: 1 } }] });
  test("a_project_whose_folder_is_unknown_fails_closed", async () => {
    let ran = false;
    const deps: PlaceDeps = { ...placing(), dirOf: () => undefined };
    const e = await Effect.runPromise(Effect.flip(placingCommit(deps, "p1", ops("assets/x.png"), Effect.sync(() => (ran = true)))));
    expect([e.code, ran]).toEqual(["PROJECT_NOT_FOUND", false]);
  });

  // #503: the index's folder (a project not open here) counts only while it still names the project.
  test("an_indexed_folder_that_no_longer_names_the_project_fails_closed", async () => {
    let ran = false;
    const deps: PlaceDeps = { ...placing(), dirOf: () => undefined, indexedDirOf: () => projectDir };
    const e = await Effect.runPromise(Effect.flip(placingCommit(deps, "p1", ops("assets/x.png"), Effect.sync(() => (ran = true)))));
    expect([e.code, ran]).toEqual(["PROJECT_NOT_FOUND", false]);
    writeFileSync(join(projectDir, "finisher.project.json"), JSON.stringify({ id: "p2", name: "n", schemaVersion: 1 }));
    expect((await Effect.runPromise(Effect.flip(placingCommit(deps, "p1", ops("assets/x.png"), Effect.void)))).code).toBe("PROJECT_NOT_FOUND");
    // Named, it is the folder: the workspace rule is checked there.
    writeFileSync(join(projectDir, "finisher.project.json"), JSON.stringify({ id: "p1", name: "n", schemaVersion: 1 }));
    const w = await Effect.runPromise(Effect.flip(placingCommit(deps, "p1", ops("workspace/s1/x.png"), Effect.void)));
    expect((w.details as { reason?: string }).reason).toBe("workspaceAsset");
    await Effect.runPromise(placingCommit(deps, "p1", ops("assets/x.png"), Effect.sync(() => (ran = true))));
    expect(ran).toBe(true);
  });

  test("the_folder_is_read_after_the_project_is_ensured", async () => {
    // A project not open here (a restart, an eviction): the registry knows its folder only once `ensure` reopened it.
    let open = false;
    const deps: PlaceDeps = { ...placing(), ensure: () => Effect.sync(() => void (open = true)), dirOf: () => (open ? projectDir : undefined) };
    const e = await Effect.runPromise(Effect.flip(placingCommit(deps, "p1", ops("workspace/s1/x.png"), Effect.void)));
    expect((e.details as { reason?: string }).reason).toBe("workspaceAsset");
    const a = await run(write(ws("s1", "m.png"), png(2, 2)));
    open = false;
    await Effect.runPromise(placingCommit(deps, "p1", ops(a.placed!.path), Effect.void));
    expect(store.placements.get("p1", a.placed!.path)?.committedAt).toBe(1_000);
  });
});

describe("linking a file the user owns", () => {
  test("project_media_linked_not_copied", async () => {
    const media = write(join(projectDir, "media", "clip.png"), png(32, 32));
    const library = write(join(mkdtempSync(join(work, "lib-")), "take.png"), png(32, 32));
    for (const path of [media, library]) {
      const a = await run(path);
      expect(a.placed, path).toBeUndefined();
      expect(probes.at(-1)).toBe(path);
    }
    expect(existsSync(join(projectDir, "assets"))).toBe(false);
    expect(store.placements.list("p1")).toEqual([]);
    // Without `place`, a workspace file is probed where it lies (its commit is refused later).
    const w = write(ws("s1", "w.png"), png(2, 2));
    expect((await run(w, { place: false })).placed).toBeUndefined();
    expect(assets()).toEqual([]);
  });
});

describe("limits", () => {
  test("limits_before_probe", async () => {
    // #869: a placed copy (a workspace file copied into `assets/`) keeps the 2 GiB media and
    // image limit; a linked file is never copied, so only an SVG's or Lottie template's applies.
    mkdirSync(join(projectDir, "media"), { recursive: true });
    sparse(ws("s1", "big.mp4"), Buffer.from("00000018667479706973666f", "hex"), 2 * 2 ** 30 + 1);
    sparse(ws("s1", "big.png"), png(8, 8), 2 * 2 ** 30 + 1);
    sparse(join(projectDir, "media", "big.svg"), svg(""), 16 * MIB + 1);
    sparse(ws("s1", "big.svg"), svg(""), 16 * MIB + 1);
    for (const [path, kind, max] of [
      [ws("s1", "big.mp4"), "media", 2 * 2 ** 30],
      [ws("s1", "big.png"), "image", 2 * 2 ** 30],
      [join(projectDir, "media", "big.svg"), "svg", 16 * MIB],
      [ws("s1", "big.svg"), "svg", 16 * MIB],
    ] as const) {
      const e = await fail(path);
      expect([e.code, e.details], path).toEqual(["ASSET_TOO_LARGE", { path, size: max + 1, max, kind }]);
    }
    // Nothing probed, no check worker asked, nothing copied.
    expect([probes, checked, assets(), staging()]).toEqual([[], 0, [], []]);
    // At the limit: probed (and the SVG goes to its check).
    sparse(ws("s1", "edge.svg"), svg(""), 16 * MIB);
    // (the counting check here is a stand-in that dies: only that it was reached matters).
    await expect(run(ws("s1", "edge.svg"))).rejects.toThrow("no svg worker here");
    expect(checked).toBe(1);
  });

  test("linked_media_and_images_have_no_size_limit", async () => {
    // Past 2 GiB, 2^32 and 4 GiB: linked where they lie, probed, nothing copied (#869).
    mkdirSync(join(projectDir, "media"), { recursive: true });
    for (const size of [2 * 2 ** 30 + 1, 2 ** 32 + 1, 5 * 2 ** 30]) {
      const path = join(projectDir, "media", `big-${size}.png`);
      sparse(path, png(8, 8), size);
      const a = await run(path);
      expect([a.kind, a.size, a.image, a.placed], path).toEqual(["image", size, { width: 8, height: 8 }, undefined]);
    }
    expect(probes).toHaveLength(3);
    expect([assets(), staging()]).toEqual([[], []]);
  });

  test("type_not_allowed", async () => {
    const elf = write(join(projectDir, "media", "tool"), Buffer.from("7f454c4602010100", "hex"));
    const woff = write(ws("s1", "face.woff"), Buffer.from("774f4646000100000000", "hex"));
    const e = await fail(elf);
    expect([e.code, e.details]).toEqual(["ASSET_TYPE_UNSUPPORTED", { path: elf }]);
    const w = await fail(woff);
    expect([w.code, w.details]).toEqual(["ASSET_TYPE_UNSUPPORTED", { path: woff, detected: "woff" }]);
    expect(probes).toEqual([]);
  });
});

describe("the checks run on the placed copy", () => {
  let svgChecks: SvgChecks;
  let templateChecks: TemplateChecks;
  beforeAll(async () => {
    const serverData = mkdtempSync(join(work, "sd-media-"));
    let t: TestEngine | undefined;
    svgChecks = makeSvgChecks({ serverData, engine: () => t?.engine });
    templateChecks = makeTemplateChecks({ serverData, engine: () => t?.engine });
    t = await testEngine({
      serverData,
      register: (r) => registerMediaKinds(r, { serverData, projects: { prepareMediaJob: () => Effect.die("unused"), dirOf: () => undefined }, svgChecks, templateChecks }),
    });
  });
  const real = () => deps({ svgChecks, templateChecks });

  test("svg_still_sanitised", async () => {
    const good = await run(write(ws("s1", "logo.svg"), svg('<rect width="4" height="4"/>')), { d: real() });
    expect(good.placed?.path).toMatch(/^assets\/logo-[0-9a-f]{16}\.svg$/);
    expect(good.image).toEqual({ width: 64, height: 32 });
    const e = await fail(write(ws("s1", "bad.svg"), svg("<script>alert(1)</script>")), { d: real() });
    expect(e.code).toBe("SVG_UNSAFE");
    expect(assets()).toEqual([good.placed!.path.slice("assets/".length)]);
    expect(staging()).toEqual([]);
  });

  test("lottie_still_checked", async () => {
    const okPath = ws("s1", "lower.lottie");
    writeDotLottie(okPath, lottieTemplate());
    const good = await run(okPath, { d: real() });
    expect([good.kind, good.placed?.path.startsWith("assets/lower-")]).toEqual(["lottieTemplate", true]);
    const badPath = ws("s1", "broken.lottie");
    // The test-hooks worker's crash marker: the check runs on the staged copy and refuses it.
    writeDotLottie(badPath, lottieTemplate("fin-test:templateCheck:crash"));
    const e = await fail(badPath, { d: real() });
    expect(e.code).toBe("TEMPLATE_INVALID");
    expect(assets().filter((f) => f.startsWith("broken-"))).toEqual([]);
    expect(staging()).toEqual([]);
  });
});

describe("the commit handler", () => {
  let tmp: string;
  let server: AgentServer;
  let local: NdjsonClient;
  let projectId: string;
  let dir: string;
  beforeEach(async () => {
    tmp = mkdtempSync(join(tmpdir(), "fin-place-rpc-"));
    const serverData = join(tmp, "sd");
    mkdirSync(serverData, { recursive: true, mode: 0o700 });
    writeFileSync(join(serverData, "settings.json"), "{}");
    server = new AgentServer(serverData);
    await server.start();
    local = await server.local();
    dir = join(tmp, "P");
    projectId = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "Film", rate: "30" })).projectId;
    mkdirSync(join(dir, "workspace", "s1"), { recursive: true });
  });
  afterEach(async () => {
    await server.stop();
    rmSync(tmp, { recursive: true, force: true });
  });
  /** An image op naming `path` below the project folder (arch D40: the workspace rule reads the location). */
  const image = (id: string, path: string, op = "asset.add") => ({ op, id, kind: "image", location: { root: { kind: "project" }, path }, fingerprint: `fp2:${blake3Hex(Buffer.from(path))}`, image: { width: 2, height: 2 } });
  /** The `asset.add` of a placed copy: the location its probe answered. */
  const placedAdd = (probed: AssetProbeAnswer) => ({ op: "asset.add", id: "$a", kind: "image", location: probed.location, fingerprint: probed.fingerprint, image: probed.image });
  const refusal = (r: unknown) => (r as { error?: FinError }).error;

  test("commit_refuses_workspace_path", async () => {
    const abs = join(dir, "workspace", "s1", "x.png");
    writeFileSync(abs, png(2, 2));
    for (const path of ["workspace/s1/x.png", "workspace/shared/y.png"]) {
      const e = refusal(await commit(local, projectId, tx(`01WSA${String(path.length).padStart(3, "0")}000000000000000000`, 0, [image("$a", path)])));
      expect([e?.code, (e?.details as { reason?: string })?.reason], path).toEqual(["PATH_NOT_ALLOWED", "workspaceAsset"]);
    }
    // `asset.update` too, of an asset that exists.
    const added = ok<{ bindings: Record<string, string> }>(await commit(local, projectId, tx("01WSB00000000000000000000A", 0, [image("$a", "media/a.png")])));
    const e = refusal(await commit(local, projectId, tx("01WSB00000000000000000000B", 1, [image(added.bindings.$a!, "workspace/s1/x.png", "asset.update")])));
    expect([e?.code, (e?.details as { reason?: string })?.reason]).toEqual(["PATH_NOT_ALLOWED", "workspaceAsset"]);
  });

  test("placement_recorded: committedAt when the commit lands", async () => {
    writeFileSync(join(dir, "workspace", "s1", "logo.png"), png(4, 4));
    const probed = ok<AssetProbeAnswer>(await local.call("asset.probe", { projectId, path: join(dir, "workspace", "s1", "logo.png"), place: true }));
    const at = probed.placed!.path;
    const placements = server.core.store.placements;
    expect(placements.get(projectId, at)?.committedAt).toBeUndefined();
    expect(probed.location).toEqual({ root: { kind: "project" }, path: at });
    // Arch D40: the answer carries the file's whole hash over the wire (a file of at most 256 MiB).
    expect(probed.contentHash).toBe(`blake3:${blake3(png(4, 4))}`);
    ok(await commit(local, projectId, tx("01WSC00000000000000000000A", 0, [placedAdd(probed)])));
    expect(placements.get(projectId, at)?.committedAt).toBeTypeOf("number");
    // `s1` is a folder, not one of this server's sessions: no session is recorded.
    expect(placements.get(projectId, at)?.sessionId).toBeUndefined();
  });

  test("a placement probed through an alias of the project folder is marked", async () => {
    // Arch D40: the location names the copy below the project folder, however the probe spelled it.
    const alias = join(tmp, "alias");
    symlinkSync(dir, alias, DIR_LINK);
    writeFileSync(join(dir, "workspace", "s1", "logo.png"), png(4, 4));
    const probed = ok<AssetProbeAnswer>(await local.call("asset.probe", { projectId, path: join(alias, "workspace", "s1", "logo.png"), place: true }));
    const at = probed.placed!.path;
    expect(probed.location).toEqual({ root: { kind: "project" }, path: at });
    ok(await commit(local, projectId, tx("01WSF00000000000000000000A", 0, [placedAdd(probed)])));
    expect(server.core.store.placements.get(projectId, at)?.committedAt).toBeTypeOf("number");
  });

  test("a placement concurrent with a commit naming it", async () => {
    writeFileSync(join(dir, "workspace", "s1", "logo.png"), png(4, 4));
    const probe = () => local.call("asset.probe", { projectId, path: join(dir, "workspace", "s1", "logo.png"), place: true });
    const probed = ok<AssetProbeAnswer>(await probe());
    const at = probed.placed!.path;
    const add = placedAdd(probed);
    const [committed, again] = await Promise.all([commit(local, projectId, tx("01WSG00000000000000000000A", 0, [add])), probe(), probe()]);
    ok(committed);
    expect(ok<AssetProbeAnswer>(again).placed).toEqual({ ...probed.placed, copied: false });
    expect(server.core.store.placements.get(projectId, at)?.committedAt).toBeTypeOf("number");
    expect(readdirSync(join(dir, "assets"))).toEqual([at.slice("assets/".length)]);
  });

  test("a project not open here (a restart) is checked too", async () => {
    writeFileSync(join(dir, "workspace", "s1", "logo.png"), png(4, 4));
    const probed = ok<AssetProbeAnswer>(await local.call("asset.probe", { projectId, path: join(dir, "workspace", "s1", "logo.png"), place: true }));
    const at = probed.placed!.path;
    const generation = await generationOf(local, projectId);
    // After a restart nothing is open: the commit (sent straight away, no read first) reopens the project from `app.db`.
    const restarted = async (t: Record<string, unknown>) => {
      await server.stop();
      await server.start();
      local = await server.local();
      return local.call("tx.commit", { projectId, tx: t, generation });
    };
    const e = refusal(await restarted(tx("01WSE00000000000000000000A", 0, [image("$a", "workspace/s1/logo.png")])));
    expect([e?.code, (e?.details as { reason?: string })?.reason]).toEqual(["PATH_NOT_ALLOWED", "workspaceAsset"]);
    ok(await restarted(tx("01WSE00000000000000000000B", 0, [placedAdd(probed)])));
    expect(server.core.store.placements.get(projectId, at)?.committedAt).toBeTypeOf("number");
  }, 120_000); // two restarts

  test("dry_run_refuses_workspace_path_and_marks_nothing", async () => {
    writeFileSync(join(dir, "workspace", "s1", "x.png"), png(2, 2));
    const dry = async (t: Record<string, unknown>) => local.call("tx.commit", { projectId, tx: t, generation: await generationOf(local, projectId), dryRun: true });
    const e = refusal(await dry(tx("01WSD00000000000000000000A", 0, [image("$a", "workspace/s1/x.png")])));
    expect([e?.code, (e?.details as { reason?: string })?.reason]).toEqual(["PATH_NOT_ALLOWED", "workspaceAsset"]);
    // A plan naming a placement keeps nothing: no `committedAt`.
    writeFileSync(join(dir, "workspace", "s1", "logo.png"), png(4, 4));
    const probed = ok<AssetProbeAnswer>(await local.call("asset.probe", { projectId, path: join(dir, "workspace", "s1", "logo.png"), place: true }));
    const at = probed.placed!.path;
    ok(await dry(tx("01WSD00000000000000000000B", 0, [placedAdd(probed)])));
    expect(server.core.store.placements.get(projectId, at)?.committedAt).toBeUndefined();
  });
});
