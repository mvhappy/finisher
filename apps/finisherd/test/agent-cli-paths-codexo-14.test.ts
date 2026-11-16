// Review 7D codexo-14 at d1d1919e, turned into must-refuse tests: the authoritative session roots
// (every known project's workspace and its sessions, by their real places), a whole source's
// descendants, and the platform's case folding. Dummy temporary homes; no CLI execution.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { linkOrSkip } from "./support/link-or-skip.ts";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv } from "../src/agent/cli-paths.ts";
import { bothSpellings, homeOverlapProblem, refuseWritableInventory, serverWideOverlap, serverWideRoots } from "../src/agent/cli-overlap.ts";
let root: string, home: string, cfg: string, ws: string;
const dir = (p: string) => { mkdirSync(p, { recursive: true }); return p; };
const put = (p: string) => { dir(dirname(p)); writeFileSync(p, "DUMMY-14"); return p; };
beforeEach(() => { root = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-review14-"))); home = dir(join(root, "home")); cfg = dir(join(home, ".claude")); ws = dir(join(root, "current")); });
afterEach(() => rmSync(root, { recursive: true, force: true }));
async function rule() { return cliHomeRule((await resolveCliHome("claudeCode", process.platform, { HOME: home, USERPROFILE: home }))!, ws, process.platform); }
async function provider(projects: readonly string[] = []) { return homeOverlapProblem("claudeCode", join(root, "data"), process.platform, { HOME: home, USERPROFILE: home }, projects); }
/** Another session's rule: its own workspace plus the server-wide roots of the known `projects`, read at each check. */
async function session(projects: () => readonly string[]) {
  const r = await rule(), h = (await resolveCliHome("claudeCode", process.platform, { HOME: home, USERPROFILE: home }))!;
  return { ...r, writableNow: () => bothSpellings([ws, ...serverWideRoots(join(root, "data"), h, projects())], hostEnv()) };
}

for (const mode of [false, true]) for (const layout of ["no-marker", "linked-workspace", "linked-session"]) test.skipIf(process.platform !== "linux")(`cross-session ${layout} is refused by the known projects (${mode})`, async () => {
  const project = dir(join(root, "project")), backing = dir(join(root, "disk"));
  if (layout !== "no-marker") put(join(project, "finisher.project.json"));
  if (layout === "linked-workspace") linkOrSkip(backing, join(project, "workspace"), true);
  else if (layout === "linked-session") { dir(join(project, "workspace")); linkOrSkip(backing, join(project, "workspace", "OTHER"), true); }
  const other = dir(layout === "no-marker" ? join(project, "workspace", "OTHER") : layout === "linked-session" ? backing : join(backing, "OTHER"));
  linkOrSkip(other, join(cfg, "unknown-folder"), true);
  const ordinary = put(join(cfg, "skills", "ordinary")), r = await session(() => [project]);
  // The owning session, the providers line and another session all see the write grant.
  expect(() => refuseWritableInventory(r, [other], "claudeCode")).toThrow();
  expect(() => refuseWritableInventory(r, r.writableNow(), "claudeCode")).toThrow();
  expect(JSON.stringify(await provider([project]))).toContain("inventoryWritable");
  expect(cliHomeVerdict(ruleFor(r, mode), ws, "Read", { file_path: ordinary })).toBe("inventoryWritable");
  const planted = join(other, "plant"); linkOrSkip("/proc/self/fd/222", planted);
  expect(cliHomeVerdict(ruleFor(r, mode), ws, "Read", { file_path: ordinary })).toBe("inventoryWritable");
  unlinkSync(planted);
  expect(cliHomeVerdict(ruleFor(r, mode), ws, "Read", { file_path: ordinary })).toBe("inventoryWritable");
});

for (const mode of [false, true]) test.skipIf(process.platform !== "linux")(`the known projects are read at each check (${mode})`, async () => {
  const project = dir(join(root, "project")), other = dir(join(project, "workspace", "OTHER"));
  linkOrSkip(other, join(cfg, "unknown-folder"), true);
  const ordinary = put(join(cfg, "skills", "ordinary"));
  let known: string[] = [];
  const r = ruleFor(await session(() => known), mode);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary })).toBe(false);
  known = [project]; // opened
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary })).toBe("inventoryWritable");
  known = []; // closed
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary })).toBe(false);
  const moved = join(root, "moved"); rmSync(join(cfg, "unknown-folder")); renameSync(project, moved);
  linkOrSkip(join(moved, "workspace", "OTHER"), join(cfg, "unknown-folder"), true);
  known = [moved]; // relocated
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary })).toBe("inventoryWritable");
});

for (const platform of ["darwin", "win32"] as const) test(`structural workspace is folded as ${platform} folds (metadata model)`, async () => {
  const project = dir(join(root, "project")); put(join(project, "finisher.project.json"));
  linkOrSkip(dir(join(project, "WORKSPACE", "OTHER")), join(cfg, "unknown-folder"), true);
  const r = await rule(), env = { ...hostEnv(), platform };
  // Filesystem metadata is real Linux; inject only case-insensitive platform semantics.
  expect(serverWideOverlap(r, [], env)).toBeDefined();
  expect(() => refuseWritableInventory(r, [join(project, "workspace")], "claudeCode", env)).toThrow();
});

for (const mode of [false, true]) test.skipIf(process.platform !== "linux")(`whole source above a workspace counts its descendants (${mode})`, async () => {
  const project = dir(join(root, "project")); put(join(project, "finisher.project.json"));
  const other = dir(join(project, "workspace/OTHER"));
  linkOrSkip(project, join(cfg, "unknown-folder"), true);
  const ordinary = put(join(cfg, "skills/ordinary")), r = { ...await rule(), writable: [ws] };
  // Structural supplement alone (no known projects), and the authoritative list, both see it.
  expect(await provider()).toBeDefined();
  expect(await provider([project])).toBeDefined();
  expect(() => refuseWritableInventory(r, [other], "claudeCode")).toThrow();
  expect(cliHomeVerdict(ruleFor(r, mode), ws, "Read", { file_path: ordinary })).toBe("inventoryWritable");
  const markerless = await session(() => [project]); rmSync(join(project, "finisher.project.json"));
  expect(await provider([project])).toBeDefined();
  expect(cliHomeVerdict(ruleFor(markerless, mode), ws, "Read", { file_path: ordinary })).toBe("inventoryWritable");
  linkOrSkip("/proc/self/fd/222", join(other, "plant"));
  expect(cliHomeVerdict(ruleFor(markerless, mode), ws, "Read", { file_path: ordinary })).toBe("inventoryWritable");
  expect(await provider([project])).toBeDefined();
});

test("a workspace-local marker cannot toggle the provider report", async () => {
  const project = dir(join(root, "project")); put(join(project, "finisher.project.json"));
  const backing = dir(join(root, "disk")); linkOrSkip(backing, join(project, "workspace"), true);
  const nested = dir(join(backing, "OTHER", "nested"));
  linkOrSkip(dir(join(nested, "workspace", "store")), join(cfg, "unknown-folder"), true);
  expect(JSON.stringify(await provider([project]))).toContain("inventoryWritable");
  const marker = put(join(nested, "finisher.project.json"));
  expect(JSON.stringify(await provider([project]))).toContain("inventoryWritable");
  unlinkSync(marker); expect(JSON.stringify(await provider([project]))).toContain("inventoryWritable");
});

for (const mode of [false, true]) test(`a whole source holding a known project's workspace not yet made is refused (${mode})`, async () => {
  // The walk cannot see a root that is not there yet; the landing place holding it still counts.
  const project = dir(join(root, "project"));
  linkOrSkip(project, join(cfg, "unknown-folder"), true);
  const ordinary = put(join(cfg, "skills/ordinary")), r = ruleFor(await session(() => [project]), mode);
  expect(JSON.stringify(await provider([project]))).toContain("inventoryWritable");
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary })).toBe("inventoryWritable");
});

test("held ordinary home, memory and plugin Git sources without writable aliases", async () => {
  put(join(cfg, ".credentials.json")); put(join(cfg, "plugins/marketplaces/m/.git/config"));
  const ordinary = put(join(cfg, "skills/ordinary")), h = (await resolveCliHome("claudeCode", process.platform, { HOME: home }))!;
  dir(join(cfg, "projects/other/memory"));
  const r = { ...await rule(), writable: [ws, ...serverWideRoots(join(root, "data"), h)] };
  expect(await provider()).toBeUndefined();
  expect(() => refuseWritableInventory(r, r.writable, "claudeCode")).not.toThrow();
  for (const mode of [false, true]) expect(cliHomeVerdict(ruleFor(r, mode), ws, "Read", { file_path: ordinary })).toBe(false);
});

test("held every server-data and Claude projects root overlap", async () => {
  const h = (await resolveCliHome("claudeCode", process.platform, { HOME: home }))!;
  for (const writable of serverWideRoots(join(root, "data"), h)) {
    linkOrSkip(dir(join(writable, "OTHER/store")), join(cfg, "unknown-folder"), true);
    expect(await provider()).toBeDefined();
    unlinkSync(join(cfg, "unknown-folder"));
  }
});

for (const mode of [false, true]) test(`documented post-check race with production writable roots (${mode})`, async () => {
  const target = put(join(cfg, ".credentials.json"));
  const folder = dir(join(ws, "swap")), requested = put(join(folder, ".credentials.json"));
  const r = ruleFor({ ...await rule(), writable: [ws, join(root, "data/agents"), join(cfg, "projects")] }, mode);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: requested })).toBe(false);
  rmSync(folder, { recursive: true }); linkOrSkip(cfg, folder, true);
  // A plain open, not Claude Code: its own no-follow/stash checks may reject this swap.
  expect(readFileSync(requested, "utf8")).toBe(readFileSync(target, "utf8"));
  expect(cliHomeVerdict(r, ws, "Read", { file_path: requested })).not.toBe(false);
});

test("a session's sandbox reads the server's known projects at each check", async () => {
  const { Effect, Exit, Scope } = await import("effect");
  const { sandboxStatus } = await import("@finisher/fin-node");
  const { openSessionSandbox } = await import("../src/agent/sandbox.ts");
  const project = dir(join(root, "project")), second = dir(join(root, "second")), scope = await Effect.runPromise(Scope.make());
  let known = [project];
  try {
    const opened = await Effect.runPromiseExit(Scope.provide(scope)(openSessionSandbox({ id: "01S0000000000000000000000D", projectId: "P", harness: "claudeCode", mode: "draft" } as any, "claudeCode", {
      serverData: join(root, "data"), projectDirOf: () => project, finPath: process.execPath, localEndpoint: join(root, "fin.sock"),
      status: () => ({ ...sandboxStatus(), agent: { kind: "disabled" as const, reason: "profileNotReady" as const } }),
      platform: process.platform, parent: { HOME: home, USERPROFILE: home }, projectDirs: () => known,
    })));
    expect(Exit.isSuccess(opened)).toBe(true);
    if (Exit.isFailure(opened)) return;
    // A markerless second project's session folder, linked from the home after this session opened.
    linkOrSkip(dir(join(second, "workspace", "OTHER")), join(cfg, "unknown-folder"), true);
    const ordinary = put(join(cfg, "skills/ordinary")), r = ruleFor(opened.value.cliHome!, true);
    expect(cliHomeVerdict(r, opened.value.workspace, "Read", { file_path: ordinary })).toBe(false);
    known = [project, second];
    expect(cliHomeVerdict(r, opened.value.workspace, "Read", { file_path: ordinary })).toBe("inventoryWritable");
  } finally { await Effect.runPromise(Scope.close(scope, Exit.void)); }
});

test("a markerless writable workspace is seen by the providers line and other sessions", async () => {
  const { Effect, Exit, Scope } = await import("effect");
  const { sandboxStatus } = await import("@finisher/fin-node");
  const { openSessionSandbox } = await import("../src/agent/sandbox.ts");
  const project = dir(join(root, "project")), scope = await Effect.runPromise(Scope.make());
  try {
    const opened = await Effect.runPromiseExit(Scope.provide(scope)(openSessionSandbox({ id: "01S0000000000000000000000D", projectId: "P", harness: "claudeCode", mode: "draft" } as any, "claudeCode", {
      serverData: join(root, "data"), projectDirOf: () => project, finPath: process.execPath, localEndpoint: join(root, "fin.sock"),
      status: () => ({ ...sandboxStatus(), agent: { kind: "disabled" as const, reason: "profileNotReady" as const } }),
      platform: process.platform, parent: { HOME: home, USERPROFILE: home }, projectDirs: () => [project],
    })));
    expect(Exit.isSuccess(opened)).toBe(true);
    if (Exit.isFailure(opened)) return;
    expect(opened.value.workspace).toBe(join(project, "workspace/01S0000000000000000000000D"));
    linkOrSkip(dir(join(opened.value.workspace, "store")), join(cfg, "unknown-folder"), true);
    expect(await provider([project])).toBeDefined();
    const ordinary = put(join(cfg, "skills/ordinary"));
    expect(cliHomeVerdict(ruleFor(opened.value.cliHome!, true), opened.value.workspace, "Read", { file_path: ordinary })).toBe("inventoryWritable");
    const r = await session(() => [project]);
    expect(() => refuseWritableInventory(r, r.writableNow(), "claudeCode")).toThrow();
    expect(cliHomeVerdict(ruleFor(r, false), ws, "Read", { file_path: ordinary })).toBe("inventoryWritable");
  } finally { await Effect.runPromise(Scope.close(scope, Exit.void)); }
});
