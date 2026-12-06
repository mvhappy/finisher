// The codex-o probing re-check 7D codexo-6 (at 6f646852, `home/review-7d-guard-codexo-6`): its GAP
// characterisations are now must-deny regressions; all data is dummy. B1: every regular file at a
// CLI home's top level is an identity but for a documented allow-list, and the credential folders
// are walked whole (`cli-secrets.ts`, whose table the last tests pin); S1: name prefixes fold as the
// platform does; S2: a credential root is never an agent-writable exception; S3: every error denies.
import { mkdirSync, mkdtempSync, writeFileSync, rmSync, realpathSync, linkSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { beforeEach, afterEach, expect, test } from "vitest";
import { linkOrSkip } from "./support/link-or-skip.ts";
import { withMountTable } from "./support/mount-table.ts";
import { CLI_SECRET_NAMES } from "../src/agent/cli-secrets.ts";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor, encodeProjectPath } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv } from "../src/agent/cli-paths.ts";
import { inventory, SCAN_BUDGET } from "../src/agent/cli-inventory.ts";
let root: string, home: string, cfg: string, ws: string;
const dummy = "DUMMY-CODEXO-6";
function put(p: string) { mkdirSync(dirname(p), { recursive: true }); writeFileSync(p, dummy); return p; }
beforeEach(() => { root = realpathSync.native(mkdtempSync(join(tmpdir(), "fin-codexo-6-"))); home = join(root,"home"); cfg = join(home,".claude"); ws = join(root,"workspace"); mkdirSync(cfg,{recursive:true}); mkdirSync(ws); });
afterEach(() => rmSync(root,{recursive:true,force:true}));
async function rule(mode: boolean, parent: NodeJS.ProcessEnv = {}, harness: "claudeCode" | "codex" = "claudeCode") {
 const h = (await resolveCliHome(harness,process.platform,{ HOME: home, USERPROFILE: home, ...parent }))!;
 return ruleFor(cliHomeRule(h,ws,process.platform),mode);
}
for (const mode of [false,true]) {
 for (const name of ["auth.json",".credentials.json","mcp-auth.json",".env","config.toml"]) test(`Codex fixed identity ${name} (${mode})`,async()=>{
  const source=put(join(home,".codex",name)); const alias=join(ws,"alias"); linkSync(source,alias);
  const r=await rule(mode,{},"codex");
  expect(cliHomeVerdict(r,ws,"Read",{file_path:source})).not.toBe(false);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe(mode?"aliased":false);
 });
 for (const name of [".credentials.json.tmp.abcdef12","hfi-auth.json","daemon/auth/session.json",".session_ingress_token",".claude-custom-oauth.json"]) test(`B1 a top-level or credential-folder secret ${name} is an identity (${mode})`,async()=>{
  const source=put(join(cfg,name)); const alias=join(cfg,"skills","alias"); mkdirSync(dirname(alias)); linkSync(source,alias);
  const r=await rule(mode);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:source})).not.toBe(false);
  expect(inventory(r,hostEnv()).incomplete).toEqual([]);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe("aliased");
  expect(cliHomeVerdict(r,ws,"Grep",{path:dirname(alias),pattern:"DUMMY"})).toBe("aliased");
  expect(readFileSync(alias,"utf8")).toBe(dummy);
 });
 for(const name of [".credentials.json.tmp.abcdef12","hfi-auth.json","daemon/auth/session.json",".claude-custom-oauth.json"]) test(`B1 a top-level or credential-folder secret ${name} that links into skills/ is refused at its target (${mode})`,async()=>{
  const backing=put(join(cfg,"skills","backing"));const source=join(cfg,name);linkOrSkip(backing,source);
  expect(cliHomeVerdict(await rule(mode),ws,"Read",{file_path:backing})).toBe("aliased");
  expect(readFileSync(source,"utf8")).toBe(dummy);
 });
 for (const suffix of [".tmp.1.ab",".tmp.1.é",".tmp.1.e\u0301","X","\uff0etmp"]) test(`literal prefix includes suffix ${suffix} (${mode})`,async()=>{
  const source=put(join(home,`.claude.json${suffix}`)); const alias=join(cfg,"skills","alias");mkdirSync(dirname(alias));linkSync(source,alias);
  expect(cliHomeVerdict(await rule(mode),ws,"Read",{file_path:alias})).toBe("aliased");
 });
 test(`never walk transcripts or Codex trees (${mode})`,async()=>{
  put(join(cfg,"projects","old","session.jsonl"));put(join(home,".codex","sessions","x.jsonl"));const plain=put(join(cfg,"skills","plain"));
  const env=hostEnv();const visited:string[]=[];
  const tracking={...env,readdir:(p:string)=>{visited.push(p);return env.readdir(p);}};
  expect(cliHomeVerdict(await rule(mode),ws,"Read",{file_path:plain},tracking)).toBe(false);
  // `~/.codex` is listed at its top only (its files are identities, review 7D codexo-6 B1), never below.
  expect(visited.some(p=>p.includes("projects")||p.includes(join(".codex","sessions")))).toBe(false);
 });
 test(`S3 a failure in the middle of a listing denies, never throws (${mode})`,async()=>{
  const creds=join(home,".config","anthropic","credentials");mkdirSync(creds,{recursive:true});const plain=put(join(cfg,"skills","plain"));
  const env=withMountTable(hostEnv());const failing={...env,readdir:(p:string)=>p===creds?(function*(){throw Object.assign(new Error("injected EIO"),{code:"EIO"});yield {name:"x",isDir:false,isSymbolicLink:false};})():env.readdir(p)};
  const r=await rule(mode);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:plain},failing)).toBe("incomplete");
  // A search scan's listing failing the same way is unscannable, never thrown.
  const alias=join(ws,"alias");linkSync(put(join(cfg,".credentials.json")),alias);
  const scanFailing={...env,readdir:(p:string)=>p===ws?(function*(){throw Object.assign(new Error("injected EIO"),{code:"EIO"});yield {name:"x",isDir:false,isSymbolicLink:false};})():env.readdir(p)};
  expect(cliHomeVerdict(r,ws,"Grep",{path:ws,pattern:"x"},scanFailing)).toBe(mode?"unscannable":false);
  // darwin without a mount table (the guard loaded without fin-node) reads the search's folders
  // itself (`searchCrossing`): the same failing listing is unscannable there in either mode.
  if(process.platform==="darwin")expect(cliHomeVerdict(r,ws,"Grep",{path:ws,pattern:"x"},{...scanFailing,mounts:undefined})).toBe("unscannable");
 });
 test(`S2 a credential root is never an agent-writable exception, so the agent cannot grow it (${mode})`,async()=>{
  // Supported configured store overlaps an existing read/write exception; no edits to protected names.
  const memory=join(cfg,"projects",encodeProjectPath(ws),"memory");mkdirSync(memory,{recursive:true});
  const r=await rule(mode,{CLAUDE_SECURESTORAGE_CONFIG_DIR:memory});
  const ordinary=put(join(memory,"ordinary.md"));
  // Unconfined the folder is a credential root (the guard lists it): the memory write exception
  // does not reach into it. Confined it is outside the CLI home's own scope, never listed.
  expect(cliHomeVerdict(r,ws,"Write",{file_path:ordinary})).toBe(mode?"home":false);
  // Grown by someone else (the user), not the agent: the unconfined check still fails closed.
  // Under a test budget (#1010's `scanBudget`, as codexo-7 does): `SCAN_BUDGET`'s fifty thousand
  // files took past a minute to create on GitHub's Windows runner. The overflow is the same code path.
  const budget=2000;
  expect(SCAN_BUDGET).toBeGreaterThan(budget);
  for(let i=0;i<=budget;i++) writeFileSync(join(memory,`ordinary-${i}`), "");
  const inflated={...hostEnv(),scanBudget:budget};
  // The guard's own part of this test's time.
  const started=performance.now();
  expect(cliHomeVerdict(r,ws,"Read",{file_path:ordinary},inflated)).toBe(mode?"incomplete":false);
  console.log(JSON.stringify({ mode, s2InflatedReadMs: performance.now()-started }));
  // The incomplete inventory is the folder's overflow, not some other unreadable path.
  expect(inventory(r,inflated).incomplete.some(s=>s.includes(`more than ${budget} entries`))).toBe(mode);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:put(join(ws,"plain"))},inflated)).toBe(mode?"incomplete":false);
  expect(cliHomeVerdict(r,ws,"Write",{file_path:ordinary},inflated)).toBe(mode?"home":false);
 }, 60_000);
}
for (const platform of ["darwin","win32"] as const) test(`S1 name prefixes fold as ${platform} folds them`,async()=>{
 // Real dummy metadata and dirents; injected OS folding policy. This is not a native OS run.
 const source=put(join(home,".CLAUDE.JSON.tmp.1.ab"));const alias=join(cfg,"skills","alias");mkdirSync(dirname(alias));linkSync(source,alias);
 const r=await rule(true);const env={...hostEnv(),platform};
 // win32's spelling rejects POSIX paths; use inventory directly for both policies.
 expect(inventory(r,env).ids.size).toBeGreaterThan(0);
 if(platform==="darwin") expect(cliHomeVerdict(r,ws,"Read",{file_path:alias},env)).toBe("aliased");
 // Linux keeps case: the uppercase name is no `.claude*` file there.
 if(process.platform==="linux") expect(inventory(r,hostEnv()).ids.size).toBe(0);
});

// The secret-name table (`cli-secrets.ts`, bundle-cited): every name in it is an identity in both
// modes, and its hardlink in `skills/` is refused (a Claude name) or in the workspace unconfined (Codex).
for (const mode of [false,true]) for (const e of CLI_SECRET_NAMES) test(`table: ${e.home} ${e.example} is an identity (${mode})`,async()=>{
  const base = e.home === "codex" ? join(home,".codex") : e.home === "home" ? home : e.home === "anthropic" ? join(home,".config","anthropic") : cfg;
  const source = put(join(base, e.example));
  const harness = e.home === "codex" ? "codex" : "claudeCode";
  const r = await rule(mode, {}, harness);
  const id = hostEnv().fileId(source)!;
  const alias = harness === "codex" ? join(ws,"alias") : join(cfg,"skills","alias");
  mkdirSync(dirname(alias), { recursive: true }); linkSync(source, alias);
  expect(inventory(r,hostEnv()).ids.has(hostEnv().fileId(source)!.key), `${e.example} ${id.key}`).toBe(true);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe(harness === "codex" && !mode ? false : "aliased");
});
