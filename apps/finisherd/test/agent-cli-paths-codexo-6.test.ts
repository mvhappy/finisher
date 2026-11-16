// Review characterizations only. GAP cases assert observed unsafe behavior; all data is dummy.
import { mkdirSync, mkdtempSync, writeFileSync, symlinkSync, rmSync, realpathSync, linkSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { beforeEach, afterEach, expect, test } from "vitest";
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
 for (const name of [".credentials.json.tmp.abcdef12","hfi-auth.json","daemon/auth/session.json",".session_ingress_token",".claude-custom-oauth.json"]) test(`GAP omitted secret identity ${name} (${mode})`,async()=>{
  const source=put(join(cfg,name)); const alias=join(cfg,"skills","alias"); mkdirSync(dirname(alias)); linkSync(source,alias);
  const r=await rule(mode);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:source})).not.toBe(false);
  expect(inventory(r,hostEnv()).incomplete).toEqual([]);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe(false);
  expect(cliHomeVerdict(r,ws,"Grep",{path:dirname(alias),pattern:"DUMMY"})).toBe(false);
  expect(readFileSync(alias,"utf8")).toBe(dummy);
 });
 for(const name of [".credentials.json.tmp.abcdef12","hfi-auth.json","daemon/auth/session.json",".claude-custom-oauth.json"]) test(`GAP omitted secret symlink target ${name} (${mode})`,async()=>{
  const backing=put(join(cfg,"skills","backing"));const source=join(cfg,name);mkdirSync(dirname(source),{recursive:true});symlinkSync(backing,source);
  expect(cliHomeVerdict(await rule(mode),ws,"Read",{file_path:backing})).toBe(false);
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
  expect(visited.some(p=>p.includes("projects")||p.includes(".codex"))).toBe(false);
 });
 test(`GAP mid-enumeration failure escapes fail-closed (${mode})`,async()=>{
  const creds=join(home,".config","anthropic","credentials");mkdirSync(creds,{recursive:true});const plain=put(join(cfg,"skills","plain"));
  const env=hostEnv();const failing={...env,readdir:(p:string)=>p===creds?(function*(){throw Object.assign(new Error("injected EIO"),{code:"EIO"});yield {name:"x",isDir:false,isSymbolicLink:false};})():env.readdir(p)};
  const r=await rule(mode);
  expect(()=>cliHomeVerdict(r,ws,"Read",{file_path:plain},failing)).toThrow("injected EIO");
 });
 test(`GAP session writes can overflow a prefix-root shared with writable memory (${mode})`,async()=>{
  // Supported configured store overlaps an existing read/write exception; no edits to protected names.
  const memory=join(cfg,"projects",encodeProjectPath(ws),"memory");mkdirSync(memory,{recursive:true});
  const r=await rule(mode,{CLAUDE_SECURESTORAGE_CONFIG_DIR:memory});
  const ordinary=put(join(memory,"ordinary.md"));
  expect(cliHomeVerdict(r,ws,"Write",{file_path:ordinary})).toBe(false);
  // Agent creates unrelated names through the allowed memory write exception.
  for(let i=0;i<=SCAN_BUDGET;i++) writeFileSync(join(memory,`ordinary-${i}`), "");
  const inflated=hostEnv();
  expect(cliHomeVerdict(r,ws,"Read",{file_path:ordinary},inflated)).toBe(mode?"incomplete":false);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:put(join(ws,"plain"))},inflated)).toBe(mode?"incomplete":false);
  expect(cliHomeVerdict(r,ws,"Write",{file_path:ordinary},inflated)).toBe(mode?"incomplete":false);
 }, 60_000);
}
for (const platform of ["darwin","win32"] as const) test(`GAP prefix enumeration is case sensitive on ${platform}`,async()=>{
 // Real dummy metadata and dirents; injected OS folding policy. This is not a native OS run.
 const source=put(join(home,".CLAUDE.JSON.tmp.1.ab"));const alias=join(cfg,"skills","alias");mkdirSync(dirname(alias));linkSync(source,alias);
 const r=await rule(true);const env={...hostEnv(),platform};
 // win32's spelling rejects POSIX paths; use inventory directly for both policies.
 expect(inventory(r,env).ids.size).toBe(0);
 if(platform==="darwin") expect(cliHomeVerdict(r,ws,"Read",{file_path:alias},env)).toBe(false);
});
