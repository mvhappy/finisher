// Review 15: only fake homes, deterministic metadata hooks; never launch a CLI.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, renameSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv } from "../src/agent/cli-paths.ts";
import { oneCheck } from "../src/agent/cli-kernel.ts";
import { bothSpellings, serverWideRoots, serverWideOverlap, workspaceRoots } from "../src/agent/cli-overlap.ts";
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

for (const fresh of [false, true]) test.skipIf(process.platform !== "linux")(`A race inside decision, fresh traversal=${fresh}`, async () => {
  const secretDir = cfg; put(join(secretDir, ".credentials.json"), "DUMMY-TOKEN-15");
  const folder = dir(join(ws, "swap")), requested = put(join(folder, ".credentials.json"), "ORDINARY");
  const base = hostEnv(); let changed = false;
  const env = { ...base, realpath: (p: string) => {
    const real = base.realpath(p);
    // Change AFTER the request's realpath snapshot, BEFORE judge's traversal and inventory.
    if (p === requested && !changed) { changed = true; renameSync(folder, join(ws, "old")); symlinkSync(secretDir, folder); }
    return real;
  } };
  // Carry oneCheck's marker but restore fresh metadata functions for a same-code control.
  const used = fresh ? { ...oneCheck(env), lstat: env.lstat, readlink: env.readlink } : env;
  const r = ruleFor(await rule(), true);
  const answer = cliHomeVerdict(r, ws, "Read", { file_path: requested }, used);
  expect(changed).toBe(true);
  expect(answer).toBe(fresh ? "home" : false);
  expect(readFileSync(requested, "utf8")).toBe("DUMMY-TOKEN-15");
  expect(cliHomeVerdict(r, ws, "Read", { file_path: requested }, base)).not.toBe(false);
});

for (const mode of [false, true]) test(`metadata and failures do not survive another decision (${mode})`, async () => {
  const ordinary = put(join(cfg, "skills/ordinary")); const r = ruleFor(await rule(), mode);
  const base = hostEnv(); let bad = true, reads = 0;
  const env = { ...base, lstat: (p: string) => { if (p === ordinary) { reads++; if (bad) throw Object.assign(new Error("dummy"), { code: "EACCES" }); } return base.lstat(p); } };
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary }, env)).toBe("unresolvable");
  bad = false;
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary }, env)).toBe(false);
  expect(reads).toBe(2);
  const target = put(join(cfg, "unknown/secret")); unlinkSync(ordinary); symlinkSync(target, ordinary);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary }, env)).not.toBe(false);
  unlinkSync(ordinary); put(ordinary);
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary }, env)).toBe(false);
});

for (const mode of [false, true]) test(`GAP C: linked session past authoritative enumeration bound (${mode})`, async () => {
  const project = dir(join(root, "project")), parent = dir(join(project, "workspace"));
  const backing = dir(join(root, "relocated")); symlinkSync(backing, join(parent, "LAST"));
  symlinkSync(backing, join(cfg, "unknown")); const ordinary = put(join(cfg, "skills/ordinary"));
  const base = hostEnv();
  // Actual link metadata; deterministic directory order with 10,000 preceding entries.
  const env = { ...base, readdir: (p: string) => p === parent ? (function* () {
    for (let n = 0; n < 10000; n++) yield { name: `S${n}`, isDir: true, isSymbolicLink: false };
    yield { name: "LAST", isDir: true, isSymbolicLink: true };
  })() : base.readdir(p) };
  const h = (await resolveCliHome("claudeCode", process.platform, { HOME: home }))!;
  const roots = () => bothSpellings(serverWideRoots(join(root, "data"), h, [project], env), env);
  const r = ruleFor({ ...await rule(), writableNow: roots }, mode);
  expect(workspaceRoots([project], env)).not.toContain(join(parent, "LAST"));
  expect(serverWideOverlap(r, roots(), env)).toBeUndefined();
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary }, env)).toBe(false);
  symlinkSync("/proc/self/fd/222", join(backing, "plant"));
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary }, env)).toBe("incomplete");
  unlinkSync(join(backing, "plant"));
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary }, env)).toBe(false);
  // Supplying the owning root, or listing LAST first, catches it.
  expect(serverWideOverlap(r, [...roots(), backing], env)).toBeDefined();
  expect(serverWideOverlap(r, bothSpellings(serverWideRoots(join(root, "data"), h, [project]), base))).toBeDefined();
});

for (const layout of ["unknown", "indexed", "moved-stale", "moved-updated"]) test(`project authority ${layout}`, async () => {
  const index = new ProjectIndex(join(root, "index"));
  try {
    const project = dir(join(root, "project")); let other = dir(join(project, "workspace/OTHER"));
    if (layout !== "unknown") index.touch("P", project);
    if (layout.startsWith("moved")) { renameSync(project, join(root, "moved")); other = join(root, "moved/workspace/OTHER"); }
    if (layout === "moved-updated") index.touch("P", join(root, "moved"));
    symlinkSync(other, join(cfg, "unknown"));
    const r = await rule(() => index.dirs()), ordinary = put(join(cfg, "skills/ordinary"));
    const covered = layout === "indexed" || layout === "moved-updated";
    expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary })).toBe(covered ? "inventoryWritable" : false);
  } finally { index.close(); }
});

test.skipIf(process.platform !== "linux")("GAP C native filesystem: 10,001 session entries omit a relocated root", async () => {
  const project = dir(join(root, "project")), parent = dir(join(project, "workspace"));
  const disk = dir(join(root, "disk"));
  for (let n = 0; n < 10001; n++) symlinkSync(dir(join(disk, `S${n}`)), join(parent, `S${n}`));
  const omitted = [...hostEnv().readdir(parent)!].at(-1)!.name;
  const backing = join(disk, omitted);
  expect(workspaceRoots([project])).not.toContain(join(parent, omitted));
  symlinkSync(backing, join(cfg, "unknown")); const ordinary = put(join(cfg, "skills/ordinary"));
  const r = await rule(() => [project]);
  expect(serverWideOverlap(r, r.writableNow())).toBeUndefined();
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary })).toBe(false);
  symlinkSync("/proc/self/fd/222", join(backing, "plant"));
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary })).toBe("incomplete");
  unlinkSync(join(backing, "plant"));
  expect(cliHomeVerdict(r, ws, "Read", { file_path: ordinary })).toBe(false);
});

for (const platform of ["darwin", "win32"] as const) test(`authoritative case/unicode ${platform} model`, async () => {
  const base = hostEnv(), env = { ...base, platform };
  const project = dir(join(root, "Caf\u00e9")), other = dir(join(project, "workspace/OTHER"));
  symlinkSync(other, join(cfg, "unknown")); const r = await rule();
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
