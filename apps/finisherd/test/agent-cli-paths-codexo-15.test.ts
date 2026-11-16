// Review 7D codexo-15 at af4889d3, turned into must-refuse / must-correct tests: a swap that lands
// inside a decision (S1) and the authoritative workspace roots (S2). Only fake homes, deterministic
// metadata hooks; never launch a CLI.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { linkOrSkip } from "./support/link-or-skip.ts";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv } from "../src/agent/cli-paths.ts";
import { oneCheck } from "../src/agent/cli-kernel.ts";
import { bothSpellings, homeOverlapProblem, serverWideRoots, serverWideOverlap, workspaceRoots } from "../src/agent/cli-overlap.ts";
import { ProjectIndex } from "../src/project-index.ts";
let root: string, home: string, cfg: string, ws: string;
const dir = (p: string) => { mkdirSync(p, { recursive: true }); return p; };
const put = (p: string, text = "DUMMY-15") => { dir(dirname(p)); writeFileSync(p, text); return p; };
beforeEach(() => { root = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-review15-"))); home = dir(join(root, "home")); cfg = dir(join(home, ".claude")); ws = dir(join(root, "current")); });
afterEach(() => rmSync(root, { recursive: true, force: true }));
async function rule(projects: () => string[] = () => []) {
  const h = (await resolveCliHome("claudeCode", process.platform, { HOME: home, USERPROFILE: home }))!;
  return { ...cliHomeRule(h, ws), writableNow: () => bothSpellings([ws, ...serverWideRoots(join(root, "data"), h, projects())], hostEnv()) };
}

for (const fresh of [false, true]) test.skipIf(process.platform !== "linux")(`S1 a swap inside the decision is refused, fresh traversal=${fresh}`, async () => {
  const secretDir = cfg; put(join(secretDir, ".credentials.json"), "DUMMY-TOKEN-15");
  const folder = dir(join(ws, "swap")), requested = put(join(folder, ".credentials.json"), "ORDINARY");
  const base = hostEnv(); let changed = false;
  const env = { ...base, realpath: (p: string) => {
    const real = base.realpath(p);
    // Change AFTER the request's realpath snapshot, BEFORE judge's traversal and inventory.
    if (p === requested && !changed) { changed = true; renameSync(folder, join(ws, "old")); linkOrSkip(secretDir, folder, true); }
    return real;
  } };
  // Carry oneCheck's marker but restore fresh metadata functions for a same-code control.
  const used = fresh ? { ...oneCheck(env), lstat: env.lstat, readlink: env.readlink } : env;
  const r = ruleFor(await rule(), true);
  const answer = cliHomeVerdict(r, ws, "Read", { file_path: requested }, used);
  expect(changed).toBe(true);
  // Refused: the credential by identity (54f9b306), or the fresh pass before the allow.
  expect(answer).not.toBe(false);
  expect(readFileSync(requested, "utf8")).toBe("DUMMY-TOKEN-15");
  expect(cliHomeVerdict(r, ws, "Read", { file_path: requested }, base)).not.toBe(false);
});

for (const mode of [false, true]) test.skipIf(process.platform !== "linux")(`S1 a swap into a path-only folder, no identity to catch it, is refused as drift (${mode})`, async () => {
  // `projects/other/t.jsonl` is a transcript: a path-only folder, not walked, so no identity.
  const secretDir = dir(join(cfg, "projects", "other")); put(join(secretDir, "t.jsonl"), "DUMMY-TRANSCRIPT-15");
  const folder = dir(join(ws, "swap")), requested = put(join(folder, "t.jsonl"), "ORDINARY");
  const base = hostEnv(); let changed = false;
  const env = { ...base, realpath: (p: string) => {
    const real = base.realpath(p);
    if (p === requested && !changed) { changed = true; renameSync(folder, join(ws, "old")); linkOrSkip(secretDir, folder, true); }
    return real;
  } };
  const r = ruleFor(await rule(), mode);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: requested }, env)).toBe("drift");
  expect(changed).toBe(true);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: requested }, base)).not.toBe(false);
});

for (const mode of [false, true]) test(`metadata and failures do not survive another decision (${mode})`, async () => {
  const ordinary = put(join(cfg, "skills/ordinary")); const r = ruleFor(await rule(), mode);
  const base = hostEnv(); let bad = true, reads = 0;
  const env = { ...base, lstat: (p: string) => { if (p === ordinary) { reads++; if (bad) throw Object.assign(new Error("dummy"), { code: "EACCES" }); } return base.lstat(p); } };
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary }, env)).toBe("unresolvable");
  const first = reads;
  bad = false;
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary }, env)).toBe(false);
  // The next decision read it again (the fresh pass before an allow reads it once more).
  expect(reads).toBeGreaterThan(first);
  const target = put(join(cfg, "unknown/secret")); unlinkSync(ordinary); linkOrSkip(target, ordinary);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary }, env)).not.toBe(false);
  unlinkSync(ordinary); put(ordinary);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary }, env)).toBe(false);
});

for (const mode of [false, true]) test(`S2 a workspace past the listing bound is refused, and the server's session metadata catches the relocated root (${mode})`, async () => {
  const project = dir(join(root, "project")), parent = dir(join(project, "workspace"));
  const backing = dir(join(root, "relocated")); linkOrSkip(backing, join(parent, "LAST"), true);
  linkOrSkip(backing, join(cfg, "unknown"), true); const ordinary = put(join(cfg, "skills/ordinary"));
  const base = hostEnv();
  // Actual link metadata; deterministic directory order with 10,000 preceding entries.
  const env = { ...base, readdir: (p: string) => p === parent ? (function* () {
    for (let n = 0; n < 10000; n++) yield { name: `S${n}`, isDir: true, isSymbolicLink: false };
    yield { name: "LAST", isDir: true, isSymbolicLink: true };
  })() : base.readdir(p) };
  const h = (await resolveCliHome("claudeCode", process.platform, { HOME: home }))!;
  const roots = () => bothSpellings(serverWideRoots(join(root, "data"), h, [project], env), env);
  const r = ruleFor({ ...await rule(), writableNow: roots }, mode);
  // No metadata: the listing is never taken as complete past its bound; every in-scope check refuses, whatever lies in the backing folder.
  expect(() => workspaceRoots([project], env)).toThrow(/could not be listed in full \(more than 10000 entries\)/);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary }, env)).toBe("incomplete");
  linkOrSkip("/proc/self/fd/222", join(backing, "plant"));
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary }, env)).toBe("incomplete");
  unlinkSync(join(backing, "plant"));
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary }, env)).toBe("incomplete");
  // The server's metadata (the sessions it grants) names LAST whatever the listing: caught, stably.
  const meta = () => bothSpellings(serverWideRoots(join(root, "data"), h, [project], env, [join(parent, "LAST")]), env);
  const m = ruleFor({ ...await rule(), writableNow: meta }, mode);
  expect(serverWideOverlap(m, meta(), env)).toBeDefined();
  expect(cliHomeVerdict(m, ws, "Read", { file_path: ordinary }, env)).toBe("inventoryWritable");
  linkOrSkip("/proc/self/fd/222", join(backing, "plant"));
  expect(cliHomeVerdict(m, ws, "Read", { file_path: ordinary }, env)).toBe("inventoryWritable");
});

for (const layout of ["unknown", "indexed", "moved-stale", "moved-updated"]) test(`project authority ${layout}`, async () => {
  const index = new ProjectIndex(join(root, "index"));
  try {
    const project = dir(join(root, "project")); let other = dir(join(project, "workspace/OTHER"));
    if (layout !== "unknown") index.touch("P", project);
    if (layout.startsWith("moved")) { renameSync(project, join(root, "moved")); other = join(root, "moved/workspace/OTHER"); }
    if (layout === "moved-updated") index.touch("P", join(root, "moved"));
    linkOrSkip(other, join(cfg, "unknown"), true);
    const r = await rule(() => index.dirs()), ordinary = put(join(cfg, "skills/ordinary"));
    const covered = layout === "indexed" || layout === "moved-updated";
    expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary })).toBe(covered ? "inventoryWritable" : false);
  } finally { index.close(); }
});

test.skipIf(process.platform !== "linux")("S2 native filesystem: 10,001 session entries are refused without metadata and caught with it", async () => {
  const project = dir(join(root, "project")), parent = dir(join(project, "workspace"));
  const disk = dir(join(root, "disk"));
  for (let n = 0; n < 10001; n++) linkOrSkip(dir(join(disk, `S${n}`)), join(parent, `S${n}`), true);
  const omitted = [...hostEnv().readdir(parent)!].at(-1)!.name;
  const backing = join(disk, omitted);
  expect(() => workspaceRoots([project])).toThrow(/more than 10000 entries/);
  linkOrSkip(backing, join(cfg, "unknown"), true); const ordinary = put(join(cfg, "skills/ordinary"));
  const r = await rule(() => [project]);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary })).toBe("incomplete");
  // The providers line names the bounded listing (not a silent omission).
  expect(JSON.stringify(await homeOverlapProblem("claudeCode", join(root, "data"), process.platform, { HOME: home }, [project]))).toContain("workspaceUnlisted");
  const h = (await resolveCliHome("claudeCode", process.platform, { HOME: home }))!;
  const meta = ruleFor({ ...cliHomeRule(h, ws), writableNow: () => bothSpellings([ws, ...serverWideRoots(join(root, "data"), h, [project], hostEnv(), [join(parent, omitted)])], hostEnv()) }, true);
  expect(cliHomeVerdict(meta, ws, "Read", { file_path: ordinary })).toBe("inventoryWritable");
  expect(JSON.stringify(await homeOverlapProblem("claudeCode", join(root, "data"), process.platform, { HOME: home }, [project], [join(parent, omitted)]))).toContain("inventoryWritable");
});

for (const platform of ["darwin", "win32"] as const) test(`authoritative case/unicode ${platform} model`, async () => {
  const base = hostEnv(), env = { ...base, platform };
  const project = dir(join(root, "Caf\u00e9")), other = dir(join(project, "workspace/OTHER"));
  linkOrSkip(other, join(cfg, "unknown"), true); const r = await rule();
  const variant = platform === "darwin" ? join(root, "CAFE\u0301/WORKSPACE") : join(root, "CAF\u00c9/WORKSPACE");
  expect(serverWideOverlap(r, [variant], env)).toBeDefined();
});

for (const mode of [false, true]) test(`ordinary layout and other-session read stays allowed (${mode})`, async () => {
  const project = dir(join(root, "project"));
  const other = put(join(project, "workspace/OTHER/file"));
  const ordinary = put(join(cfg, "skills/ordinary")); put(join(cfg, ".credentials.json"));
  put(join(cfg, "plugins/marketplaces/m/.git/config")); dir(join(cfg, "projects/other/memory"));
  const r = ruleFor(await rule(() => [project]), mode);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary })).toBe(false);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: other })).toBe(false);
  // Even a stale unused index entry should not refuse an unrelated ordinary home.
  const stale = ruleFor(await rule(() => [join(root, "absent")]), mode);
  expect(cliHomeVerdict(stale, ws, "Read", { file_path: ordinary })).toBe(false);
});

test.skipIf(process.platform !== "linux")("S2 a session's sandbox takes the server's session roots, never an unlistable workspace's listing", async () => {
  const { Effect, Exit, Scope } = await import("effect");
  const { chmodSync } = await import("node:fs");
  const { sandboxStatus } = await import("@finisher/fin-node");
  const { openSessionSandbox } = await import("../src/agent/sandbox.ts");
  const project = dir(join(root, "project")), other = dir(join(root, "other")), locked = dir(join(other, "workspace"));
  const open = async (sessionRoots?: () => readonly string[]) => {
    const scope = await Effect.runPromise(Scope.make());
    try {
      return await Effect.runPromiseExit(Scope.provide(scope)(openSessionSandbox({ id: "01S0000000000000000000000D", projectId: "P", harness: "claudeCode", mode: "draft" } as any, "claudeCode", {
        serverData: join(root, "data"), projectDirOf: () => project, finPath: process.execPath, localEndpoint: join(root, "fin.sock"),
        status: () => ({ ...sandboxStatus(), agent: { kind: "disabled" as const, reason: "profileNotReady" as const } }),
        platform: process.platform, parent: { HOME: home, USERPROFILE: home }, projectDirs: () => [project, other],
        ...(sessionRoots === undefined ? {} : { sessionRoots }),
      })));
    } finally { await Effect.runPromise(Scope.close(scope, Exit.void)); }
  };
  chmodSync(locked, 0o000);
  try {
    // No metadata: the other project's workspace cannot be listed, so the start is refused by name.
    const refused = await open();
    expect(Exit.isFailure(refused)).toBe(true);
    expect(JSON.stringify(refused)).toContain("workspaceUnlisted");
    // The server's metadata: no listing is needed, the session opens.
    expect(Exit.isSuccess(await open(() => [join(locked, "S1")]))).toBe(true);
  } finally { chmodSync(locked, 0o700); }
});

for (const mode of [false, true]) test.skipIf(process.platform !== "linux")(`S1 a swap that keeps the real place but now walks through the home is refused by the fresh walk (${mode})`, async () => {
  // `swap` was a link to `real`; it becomes a link into the home that links back to `real`. The real
  // place is the same, so only fresh `lstat`/`readlink` answers can see the walk through the home.
  const realDir = dir(join(ws, "real")), requested = put(join(realDir, "x.txt"), "ORDINARY");
  const swap = join(ws, "swap"); linkOrSkip(realDir, swap, true);
  // In a path-only folder: not walked, so its target is no protected folder by identity.
  const back = join(cfg, "projects", "back"); linkOrSkip(realDir, back, true);
  const spelled = join(swap, "x.txt");
  const base = hostEnv(); let changed = false;
  // The swap lands right after the decision first reads `swap`'s link text (its shared answer).
  const env = { ...base, readlink: (p: string) => {
    const text = base.readlink(p);
    if (p === swap && !changed) { changed = true; unlinkSync(swap); linkOrSkip(back, swap, true); }
    return text;
  } };
  const r = ruleFor(await rule(), mode);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: spelled }, env)).toBe("drift");
  expect(changed).toBe(true);
  expect(readFileSync(requested, "utf8")).toBe("ORDINARY");
});
