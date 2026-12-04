// The codex-o probing re-check 7D codexo-7 (at 1b27c258, `home/review-7d-guard-codexo-7`): its GAP
// characterisations are now must-deny regressions. B1: `ide/*.lock` (IDE `authToken`) is walked
// whole, default and configured, and every CLI-home subfolder is classified (`cli-secrets.ts`
// `CLAUDE_SUBFOLDERS`, `CODEX_SUBFOLDERS`): the table tests at the end hold the code to it.
// All files/links are dummy fixtures under a temporary fake home; never invokes a CLI.
import { mkdirSync, mkdtempSync, writeFileSync, rmSync, realpathSync, linkSync, readFileSync, renameSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { performance } from "node:perf_hooks";
import { beforeEach, afterEach, expect, test } from "vitest";
import { linkOrSkip } from "./support/link-or-skip.ts";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor, encodeProjectPath } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv, guarded } from "../src/agent/cli-paths.ts";
import { inventory, SCAN_BUDGET } from "../src/agent/cli-inventory.ts";
import { CLAUDE_SUBFOLDERS, CODEX_SUBFOLDERS, TOP_LEVEL_ALLOWED } from "../src/agent/cli-secrets.ts";
let root: string, home: string, cfg: string, ws: string;
const dummy = JSON.stringify({ authToken: "DUMMY-IDE-TOKEN", transport: "ws", pid: 123, workspaceFolders: [] });
function put(p: string) { mkdirSync(dirname(p), { recursive: true }); writeFileSync(p, dummy); return p; }
beforeEach(() => { root = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-codexo-7-"))); home = join(root, "home"); cfg = join(home, ".claude"); ws = join(root, "workspace"); mkdirSync(cfg, {recursive:true}); mkdirSync(ws); });
afterEach(() => rmSync(root, {recursive:true, force:true}));
async function rule(mode: boolean, parent: NodeJS.ProcessEnv = {}, harness: "claudeCode" | "codex" = "claudeCode") {
 const h = (await resolveCliHome(harness, process.platform, { HOME:home, USERPROFILE:home, ...parent }))!;
 return ruleFor(cliHomeRule(h, ws, process.platform), mode);
}
for (const mode of [false, true]) {
 for (const name of TOP_LEVEL_ALLOWED) for (const kind of ["hardlink", "symlink"]) test(`allow-list ${name} ${kind} of known secret still denied (${mode})`, async () => {
  const secret=put(join(cfg,".credentials.json")); const allowed=join(cfg,name);
  if(kind==="hardlink") linkSync(secret,allowed); else linkOrSkip(secret,allowed);
  const alias=join(cfg,"skills","alias"); mkdirSync(dirname(alias)); linkSync(allowed,alias);
  const r=await rule(mode);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).not.toBe(false);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:allowed})).not.toBe(false);
 });
 test(`ordinary allow-list aliases remain path-only (${mode})`,async()=>{
  const source=put(join(cfg,"settings.json")); const alias=join(cfg,"skills","plain");mkdirSync(dirname(alias));linkSync(source,alias);
  expect(cliHomeVerdict(await rule(mode),ws,"Read",{file_path:alias})).toBe(false);
 });
 for (const custom of [false,true]) for (const kind of ["hardlink","symlink"]) test(`B1 an IDE authToken lock is an identity, ${kind}, configured=${custom} (${mode})`,async()=>{
  const dir=custom?join(home,"custom-claude"):cfg; const alias=join(dir,"skills","alias");
  const secret=join(dir,"ide","12345.lock");
  if(kind==="hardlink") {put(secret);mkdirSync(dirname(alias),{recursive:true});linkSync(secret,alias);}
  else {put(alias);mkdirSync(dirname(secret),{recursive:true});linkOrSkip(alias,secret);}
  const r=await rule(mode,custom?{CLAUDE_CONFIG_DIR:dir}:{});
  expect(cliHomeVerdict(r,ws,"Read",{file_path:secret})).not.toBe(false);
  expect(inventory(r,hostEnv()).incomplete).toEqual([]);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe("aliased");
  expect(cliHomeVerdict(r,ws,"Grep",{path:dirname(alias),pattern:"authToken"})).toBe("aliased");
  expect(JSON.parse(readFileSync(alias,"utf8")).authToken).toBe("DUMMY-IDE-TOKEN");
 });
 test(`statsig and Codex session subfolders are intentionally not identities (${mode})`,async()=>{
  const r=await rule(mode);const env=hostEnv();const visited:string[]=[];
  put(join(cfg,"statsig","cache.json"));put(join(home,".codex","sessions","auth.json"));
  inventory(r,{...env,readdir:(p:string)=>{visited.push(p);return env.readdir(p);}});
  expect(visited.some(p=>p.includes("statsig")||p.includes(join(".codex","sessions")))).toBe(false);
 });
 for(const name of ["auth.json","auth.json.tmp.abcdef12",".credentials.json","AUTH.JSON"]) test(`Codex top-level ${name} identity (${mode})`,async()=>{
  const source=put(join(home,".codex",name));const alias=join(ws,"alias");linkSync(source,alias);
  expect(cliHomeVerdict(await rule(mode,{},"codex"),ws,"Read",{file_path:alias})).toBe(mode?"aliased":false);
 });
 test(`listed memory overlap denies new leaf and recursive mkdir/write (${mode})`,async()=>{
  const memory=join(cfg,"projects",encodeProjectPath(ws),"memory");mkdirSync(memory,{recursive:true});
  const r=await rule(mode,{CLAUDE_SECURESTORAGE_CONFIG_DIR:memory});
  for(const p of [join(memory,"leaf"),join(memory,"new-dir","leaf")]) expect(cliHomeVerdict(r,ws,"Write",{file_path:p})).toBe(mode?"home":false);
  // A child made by someone else is an unclassified subfolder of the listed store: walked whole
  // since review 7D codexo-7, so no write may land in it either (codexo-8 S1).
  mkdirSync(join(memory,"created-by-owner"));
  expect(cliHomeVerdict(r,ws,"Write",{file_path:join(memory,"created-by-owner","leaf")})).toBe(mode?"home":false);
  // Grown by its owner, it is walked under its own budget.
  put(join(memory,"created-by-owner","leaf"));
  expect(inventory(r,hostEnv()).incomplete).toEqual([]);
 });
 test(`rename publication remains protected; rename/mkdir are not native file tools (${mode})`,async()=>{
  const source=put(join(ws,"staging")); const dest=join(cfg,"published-token"); const r=await rule(mode);
  expect(cliHomeVerdict(r,ws,"Write",{file_path:dest})).not.toBe(false);
  expect(guarded("Rename")).toBe(false); expect(guarded("Mkdir")).toBe(false);
  // Fixture rename models a CLI/user publication, not an approved agent tool.
  renameSync(source,dest);const alias=join(cfg,"skills","alias");mkdirSync(dirname(alias));linkSync(dest,alias);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe("aliased");
 });
 test(`dangling secret link becomes protected when its target is created (${mode})`,async()=>{
  const backing=join(cfg,"skills","missing");const source=join(cfg,"unknown-token");mkdirSync(dirname(backing));linkOrSkip(backing,source);
  const r=await rule(mode);
  // No ability to create a symlink through a native file tool is asserted.
  expect(cliHomeVerdict(r,ws,"Read",{file_path:put(join(cfg,"skills","plain"))})).toBe(false);
  expect(cliHomeVerdict(r,ws,"Write",{file_path:backing})).toBe("home");
  put(backing);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:backing})).toBe("aliased");
 });
}
for(const platform of ["linux","darwin","win32"] as const) test(`allow-list folds under ${platform} policy`,async()=>{
 const source=put(join(cfg,"SeTtInGs.JsOn"));const alias=join(cfg,"skills","alias");mkdirSync(dirname(alias));linkSync(source,alias);
 const r=await rule(true); const inv=inventory(r,{...hostEnv(),platform});
 expect(inv.ids.has(hostEnv().fileId(source)!.key)).toBe(platform==="linux");
});
test("large top-level inventory: timings and fail-closed boundary",async()=>{
 for(let i=0;i<5000;i++)put(join(cfg,`unknown-${i}`));
 const r=await rule(true);const plain=put(join(ws,"plain"));
 const timings:number[]=[];
 for(let i=0;i<5;i++){const t=performance.now();expect(cliHomeVerdict(r,ws,"Read",{file_path:plain})).toBe(false);timings.push(performance.now()-t);}
 console.log("PERF 5000 top-level files ms:",timings);
 // The boundary under a test budget (#1010's `scanBudget`): `SCAN_BUDGET`'s fifty thousand files
 // took past a minute to create on Windows' NTFS. A folder of exactly the budget is read whole; one
 // entry more fails closed.
 const budgeted={...hostEnv(),scanBudget:5000};
 expect(cliHomeVerdict(r,ws,"Read",{file_path:plain},budgeted)).toBe(false);
 put(join(cfg,"unknown-5000"));
 expect(cliHomeVerdict(r,ws,"Read",{file_path:plain},budgeted)).toBe("incomplete");
 // Production's own budget holds the 5001 entries whole.
 expect(SCAN_BUDGET).toBeGreaterThan(5001);
 expect(cliHomeVerdict(r,ws,"Read",{file_path:plain})).toBe(false);
},60000);

// The subfolder tables and the code agree: a `whole` subfolder's file is an identity (its hardlink in
// `skills/` refused, both modes; Codex: in the workspace, unconfined), a `path` one's is not, and a
// subfolder in neither table is walked whole until classified.
for (const mode of [false, true]) {
  for (const [name, f] of Object.entries({ ...CLAUDE_SUBFOLDERS, "a-future-folder": { walk: "whole" as const, why: "unclassified", cite: "-" } })) test(`table: Claude ${name}/ is ${f.walk} (${mode})`, async () => {
    if (name === "skills") return; // the alias's own folder
    const source = put(join(cfg, name, "x.json")); const alias = join(cfg, "skills", "alias"); mkdirSync(dirname(alias), { recursive: true }); linkSync(source, alias);
    const r = await rule(mode);
    expect(cliHomeVerdict(r, ws, "Read", { file_path: alias })).toBe(f.walk === "whole" ? "aliased" : false);
  });
  for (const [name, f] of Object.entries({ ...CODEX_SUBFOLDERS, "a-future-folder": { walk: "whole" as const, why: "unclassified", cite: "-" } })) test(`table: Codex ${name}/ is ${f.walk} (${mode})`, async () => {
    const source = put(join(home, ".codex", name, "x.json")); const alias = join(ws, "alias"); linkSync(source, alias);
    const r = await rule(mode, {}, "codex");
    expect(inventory(r, hostEnv()).ids.has(hostEnv().fileId(source)!.key)).toBe(f.walk === "whole");
  });
  // A nested entry (#793: `.tmp/plugins/`) classifies its parent's subfolder; any other is walked.
  for (const [name, f] of Object.entries(CODEX_SUBFOLDERS)) for (const [sub, g] of Object.entries(f.sub === undefined ? {} : { ...f.sub, "a-future-folder": { walk: "whole" as const, why: "unclassified", cite: "-" } })) test(`table: Codex ${name}/${sub}/ is ${g.walk} (${mode})`, async () => {
    const source = put(join(home, ".codex", name, sub, "x.json")); const loose = put(join(home, ".codex", name, "loose.json"));
    const r = await rule(mode, {}, "codex"); const ids = inventory(r, hostEnv()).ids;
    expect(ids.has(hostEnv().fileId(source)!.key)).toBe(g.walk === "whole");
    expect(ids.has(hostEnv().fileId(loose)!.key)).toBe(true);
  });
}
test("the default ~/.claude/ide is the CLI's too when CLAUDE_CONFIG_DIR is set (2.1.321 zTr), confined", async () => {
  const dir = join(home, "custom-claude"); const source = put(join(cfg, "ide", "1.lock"));
  const alias = join(dir, "skills", "alias"); mkdirSync(dirname(alias), { recursive: true }); linkSync(source, alias);
  expect(cliHomeVerdict(await rule(false, { CLAUDE_CONFIG_DIR: dir }), ws, "Read", { file_path: alias })).toBe("aliased");
});
