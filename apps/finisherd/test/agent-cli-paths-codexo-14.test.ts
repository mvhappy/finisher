// Review-only characterisations at d1d1919e. Dummy temporary homes; no CLI execution.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv } from "../src/agent/cli-paths.ts";
import { homeOverlapProblem, refuseWritableInventory, serverWideOverlap, serverWideRoots } from "../src/agent/cli-overlap.ts";
let root: string, home: string, cfg: string, ws: string;
const dir = (p: string) => { mkdirSync(p, { recursive: true }); return p; };
const put = (p: string) => { dir(dirname(p)); writeFileSync(p, "DUMMY-14"); return p; };
beforeEach(() => { root = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-review14-"))); home = dir(join(root, "home")); cfg = dir(join(home, ".claude")); ws = dir(join(root, "current")); });
afterEach(() => rmSync(root, { recursive: true, force: true }));
async function rule() { return cliHomeRule((await resolveCliHome("claudeCode", process.platform, { HOME: home, USERPROFILE: home }))!, ws, process.platform); }
async function provider() { return homeOverlapProblem("claudeCode", join(root, "data"), process.platform, { HOME: home, USERPROFILE: home }); }

for (const mode of [false, true]) for (const layout of ["no-marker", "linked-workspace", "linked-session"]) test.skipIf(process.platform !== "linux")(`GAP cross-session ${layout} (${mode})`, async () => {
  const project = dir(join(root, "project")), backing = dir(join(root, "disk"));
  if (layout !== "no-marker") put(join(project, "finisher.project.json"));
  if (layout === "linked-workspace") symlinkSync(backing, join(project, "workspace"));
  else if (layout === "linked-session") { dir(join(project, "workspace")); symlinkSync(backing, join(project, "workspace", "OTHER")); }
  const other = dir(layout === "no-marker" ? join(project, "workspace", "OTHER") : layout === "linked-session" ? backing : join(backing, "OTHER"));
  symlinkSync(other, join(cfg, "unknown-folder"));
  const ordinary = put(join(cfg, "skills", "ordinary")), r = { ...await rule(), writable: [ws] };
  // The owning session is refused, but providers and another session miss its write grant.
  expect(() => refuseWritableInventory(r, [other], "claudeCode")).toThrow();
  expect(() => refuseWritableInventory(r, [ws], "claudeCode")).not.toThrow();
  expect(await provider()).toBeUndefined();
  expect(cliHomeVerdict(ruleFor(r, mode), ws, "Read", { file_path: ordinary })).toBe(false);
  const planted = join(other, "plant"); symlinkSync("/proc/self/fd/222", planted);
  expect(cliHomeVerdict(ruleFor(r, mode), ws, "Read", { file_path: ordinary })).toBe("incomplete");
  unlinkSync(planted);
  expect(cliHomeVerdict(ruleFor(r, mode), ws, "Read", { file_path: ordinary })).toBe(false);
});

for (const platform of ["darwin", "win32"] as const) test(`GAP structural case-folded workspace ${platform} (metadata model)`, async () => {
  const project = dir(join(root, "project")); put(join(project, "finisher.project.json"));
  symlinkSync(dir(join(project, "WORKSPACE", "OTHER")), join(cfg, "unknown-folder"));
  const r = await rule(), env = { ...hostEnv(), platform };
  // Filesystem metadata is real Linux; inject only case-insensitive platform semantics.
  expect(serverWideOverlap(r, [], env)).toBeUndefined();
  expect(() => refuseWritableInventory(r, [join(project, "workspace")], "claudeCode", env)).toThrow();
});

for (const mode of [false, true]) test.skipIf(process.platform !== "linux")(`GAP whole source above a marked workspace (${mode})`, async () => {
  const project = dir(join(root, "project")); put(join(project, "finisher.project.json"));
  const other = dir(join(project, "workspace/OTHER"));
  symlinkSync(project, join(cfg, "unknown-folder"));
  const ordinary = put(join(cfg, "skills/ordinary")), r = { ...await rule(), writable: [ws] };
  expect(await provider()).toBeUndefined();
  expect(() => refuseWritableInventory(r, [other], "claudeCode")).toThrow();
  expect(cliHomeVerdict(ruleFor(r, mode), ws, "Read", { file_path: ordinary })).toBe(false);
  symlinkSync("/proc/self/fd/222", join(other, "plant"));
  expect(cliHomeVerdict(ruleFor(r, mode), ws, "Read", { file_path: ordinary })).toBe("inventoryWritable");
  // The late symbolic child is now a separately checked source, so the report also changes.
  expect(await provider()).toBeDefined();
});

test("GAP workspace-local marker toggles provider report (requires prior admission or layout drift)", async () => {
  const project = dir(join(root, "project")); put(join(project, "finisher.project.json"));
  const backing = dir(join(root, "disk")); symlinkSync(backing, join(project, "workspace"));
  const nested = dir(join(backing, "OTHER", "nested"));
  symlinkSync(dir(join(nested, "workspace", "store")), join(cfg, "unknown-folder"));
  expect(await provider()).toBeUndefined();
  const marker = put(join(nested, "finisher.project.json"));
  expect(JSON.stringify(await provider())).toContain("inventoryWritable");
  unlinkSync(marker); expect(await provider()).toBeUndefined();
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
    symlinkSync(dir(join(writable, "OTHER/store")), join(cfg, "unknown-folder"));
    expect(await provider()).toBeDefined();
    unlinkSync(join(cfg, "unknown-folder"));
  }
});

for (const mode of [false, true]) test(`documented post-check race with production writable roots (${mode})`, async () => {
  const target = put(join(cfg, ".credentials.json"));
  const folder = dir(join(ws, "swap")), requested = put(join(folder, ".credentials.json"));
  const r = ruleFor({ ...await rule(), writable: [ws, join(root, "data/agents"), join(cfg, "projects")] }, mode);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: requested })).toBe(false);
  rmSync(folder, { recursive: true }); symlinkSync(cfg, folder);
  // A plain open, not Claude Code: its own no-follow/stash checks may reject this swap.
  expect(readFileSync(requested, "utf8")).toBe(readFileSync(target, "utf8"));
  expect(cliHomeVerdict(r, ws, "Read", { file_path: requested })).not.toBe(false);
});

test("GAP actual sandbox opens a markerless writable workspace", async () => {
  const { Effect, Exit, Scope } = await import("effect");
  const { sandboxStatus } = await import("@finisher/fin-node");
  const { openSessionSandbox } = await import("../src/agent/sandbox.ts");
  const project = dir(join(root, "project")), scope = await Effect.runPromise(Scope.make());
  try {
    const opened = await Effect.runPromiseExit(Scope.provide(scope)(openSessionSandbox({ id: "01S0000000000000000000000D", projectId: "P", harness: "claudeCode", mode: "draft" } as any, "claudeCode", {
      serverData: join(root, "data"), projectDirOf: () => project, finPath: process.execPath, localEndpoint: join(root, "fin.sock"),
      status: () => ({ ...sandboxStatus(), agent: { kind: "disabled" as const, reason: "profileNotReady" as const } }),
      platform: process.platform, parent: { HOME: home, USERPROFILE: home },
    })));
    expect(Exit.isSuccess(opened)).toBe(true);
    if (Exit.isFailure(opened)) return;
    expect(opened.value.workspace).toBe(join(project, "workspace/01S0000000000000000000000D"));
    symlinkSync(dir(join(opened.value.workspace, "store")), join(cfg, "unknown-folder"));
    expect(await provider()).toBeUndefined();
    const ordinary = put(join(cfg, "skills/ordinary"));
    expect(cliHomeVerdict(ruleFor(opened.value.cliHome!, true), opened.value.workspace, "Read", { file_path: ordinary })).toBe("inventoryWritable");
    const r = await rule();
    expect(() => refuseWritableInventory(r, [ws], "claudeCode")).not.toThrow();
  } finally { await Effect.runPromise(Scope.close(scope, Exit.void)); }
});
