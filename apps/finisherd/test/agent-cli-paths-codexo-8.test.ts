// Review 8: dummy-only adversarial characterizations; GAP means unsafe ALLOW, not success.
import { mkdirSync, mkdtempSync, writeFileSync, rmSync, realpathSync, linkSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { deflateSync } from "node:zlib";
import { createHash } from "node:crypto";
import { performance } from "node:perf_hooks";
import { beforeEach, afterEach, expect, test } from "vitest";
import { linkOrSkip } from "./support/link-or-skip.ts";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor, encodeProjectPath } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv, insideAsOpened } from "../src/agent/cli-paths.ts";
import { inventory, SCAN_BUDGET } from "../src/agent/cli-inventory.ts";
import { CLAUDE_SUBFOLDERS, CODEX_SUBFOLDERS, TOP_LEVEL_ALLOWED } from "../src/agent/cli-secrets.ts";
let root:string, home:string, cfg:string, ws:string;
const dummy='{"authToken":"DUMMY-REVIEW-8"}';
function put(p:string, value=dummy){mkdirSync(dirname(p),{recursive:true});writeFileSync(p,value);return p;}
beforeEach(()=>{root=realpathSync.native(mkdtempSync(join(tmpdir(),"fin-codexo-8-")));home=join(root,"home");cfg=join(home,".claude");ws=join(root,"workspace");mkdirSync(cfg,{recursive:true});mkdirSync(ws);});
afterEach(()=>rmSync(root,{recursive:true,force:true}));
async function rule(mode:boolean,parent:NodeJS.ProcessEnv={},harness:"claudeCode"|"codex"="claudeCode"){
 const h=(await resolveCliHome(harness,process.platform,{HOME:home,USERPROFILE:home,...parent}))!;
 return ruleFor(cliHomeRule(h,ws,process.platform),mode);
}
for(const mode of [false,true]) {
 for(const [harness,table] of [["claudeCode",CLAUDE_SUBFOLDERS],["codex",CODEX_SUBFOLDERS]] as const) {
  for(const [name,row] of Object.entries(table).filter(([,v])=>v.walk==="path")) {
   for(const kind of ["hardlink","symlink"] as const) test(`path-only ${harness}/${name} ${kind} dummy residual (${mode})`,async()=>{
    const dir=harness==="codex"?join(home,".codex"):cfg;
    const source=put(join(dir,name,"nested","dummy-token.json"));
    const alias=harness==="codex"?join(ws,"alias"):join(dir,"skills","alias");mkdirSync(dirname(alias),{recursive:true});
    // Outbound source link into allowed content, as well as ordinary hardlink aliases.
    if(kind==="hardlink")linkSync(source,alias);
    else {put(alias);rmSync(source);linkOrSkip(alias,source);}
    const r=await rule(mode,{},harness);
    expect(inventory(r,hostEnv()).incomplete).toEqual([]);
    expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe(false);
    expect(readFileSync(alias,"utf8")).toBe(dummy);
   });
   for(const kind of ["hardlink","symlink"] as const) test(`planted known-credential ${harness}/${name} ${kind} denied (${mode})`,async()=>{
    const dir=harness==="codex"?join(home,".codex"):cfg;
    const secret=put(join(dir,harness==="codex"?"auth.json":".credentials.json"));
    const alias=join(dir,name,"planted");mkdirSync(dirname(alias),{recursive:true});
    if(kind==="hardlink")linkSync(secret,alias);else linkOrSkip(secret,alias);
    expect(cliHomeVerdict(await rule(mode,{},harness),ws,"Read",{file_path:alias})).not.toBe(false);
   });
  }
 }
 test(`GAP plugin cache keeps tokenized git remote directly readable (${mode})`,async()=>{
  const cache=put(join(cfg,"plugins","cache","market","plugin","1.0.0",".git","config"),'[remote "origin"]\n url = https://dummy:DUMMY-REVIEW-8@example.invalid/private.git\n');
  const marketplace=put(join(cfg,"plugins","marketplaces","market",".git","config"));
  const r=await rule(mode);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:cache})).toBe(false);
  expect(cliHomeVerdict(r,ws,"Grep",{path:dirname(cache),pattern:"DUMMY"})).toBe(false);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:marketplace})).toBe("home");
 });
 for(const name of TOP_LEVEL_ALLOWED) test(`GAP allow-listed file name used as unknown folder ${name} (${mode})`,async()=>{
  const source=put(join(cfg,name,"nested","token"));const alias=join(cfg,"skills","alias");mkdirSync(dirname(alias),{recursive:true});linkSync(source,alias);
  expect(cliHomeVerdict(await rule(mode),ws,"Read",{file_path:alias})).toBe(false);
 });
 for(const folder of ["ide","session-env","scratch","a-new-folder"]) test(`ordinary walked ${folder} cannot be grown by native Write (${mode})`,async()=>{
  put(join(cfg,folder,"existing","x"));const r=await rule(mode);
  expect(cliHomeVerdict(r,ws,"Write",{file_path:join(cfg,folder,"existing","new")})).not.toBe(false);
 });
 test(`recursive secure-storage overlap grows only in unconfined inventory (${mode})`,async()=>{
  const memory=join(cfg,"projects",encodeProjectPath(ws),"memory");
  const child=join(memory,"existing");put(join(child,"seed"));
  const r=await rule(mode,{CLAUDE_SECURESTORAGE_CONFIG_DIR:memory});
  const dest=join(child,"new");
  expect(cliHomeVerdict(r,ws,"Write",{file_path:dest})).toBe(false);
  // Full provider policy still rejects this outside-workspace Write unconfined (Q3a).
  expect(insideAsOpened(ws,dest,home,true)).toBe(false);
  const env=hostEnv();let checks=0;
  const synthetic={...env,readdir:(p:string)=>p===child?(function*(){for(let i=0;i<=SCAN_BUDGET;i++)yield {name:`f${i}`,isDir:false,isSymbolicLink:false};})():env.readdir(p)};
  const inv=inventory(r,synthetic);checks=inv.incomplete.length;
  expect(checks>0).toBe(mode);
 });
}
test("heavy fake home bounded work and timings",async()=>{
 // Measure selected recursive trees separately from fixture creation.
 for(let i=0;i<2000;i++){put(join(cfg,"session-env",`${i}`,"env"));put(join(home,".codex","shell_snapshots",`${i}.sh`));}
 for(let i=0;i<3;i++)put(join(cfg,"ide",`${i}.lock`));
 const r=await rule(true),plain=put(join(ws,"plain"));const env=hostEnv();let entries=0;
 const times:number[]=[];
 for(let i=0;i<5;i++){const t=performance.now();expect(cliHomeVerdict(r,ws,"Read",{file_path:plain})).toBe(false);times.push(performance.now()-t);}
 inventory(r,{...env,readdir:(p:string)=>{const es=env.readdir(p);if(es===null)return null;return(function*(){for(const e of es){entries++;yield e;}})();}});
 console.log("PERF review8 heavy ms",times,"entries",entries);
 expect(entries).toBeLessThan(12000);expect(Math.max(...times)).toBeLessThan(2000);
 // Each newly walked root still fails closed on its own budget.
 const child=join(cfg,"scratch");mkdirSync(child);
 const overflow={...env,readdir:(p:string)=>p===child?(function*(){for(let i=0;i<=SCAN_BUDGET;i++)yield {name:`f${i}`,isDir:false,isSymbolicLink:false};})():env.readdir(p)};
 expect(cliHomeVerdict(r,ws,"Read",{file_path:plain},overflow)).toBe("incomplete");
},60000);

test("GAP agent-writable recursive store in workspace can self-DoS unconfined",async()=>{
 ws=root; // Supported absolute home/config inside workspace; Q3a must also allow the write.
 const memory=join(cfg,"projects",encodeProjectPath(ws),"memory");
 const child=join(memory,"existing");put(join(child,"seed"));
 const r=await rule(true,{CLAUDE_SECURESTORAGE_CONFIG_DIR:memory});
 const plain=put(join(ws,"ordinary"));const dest=join(child,"new");
 expect(insideAsOpened(ws,dest,home,true)).toBe(true);
 expect(cliHomeVerdict(r,ws,"Write",{file_path:dest})).toBe(false);
 for(let i=0;i<SCAN_BUDGET-1;i++)writeFileSync(join(child,`f${i}`),"");
 // 50k entries: next Write is allowed, and causes the next inventory to fail closed.
 expect(cliHomeVerdict(r,ws,"Write",{file_path:dest})).toBe(false);
 put(dest);
 expect(cliHomeVerdict(r,ws,"Read",{file_path:plain})).toBe("incomplete");
 expect(cliHomeVerdict(r,ws,"Write",{file_path:join(ws,"repair")})).toBe("incomplete");
},60000);

for(const mode of [false,true]) test(`git history dummy credential blob remains an explicit residual (${mode})`,async()=>{
 const content=Buffer.from(dummy),raw=Buffer.concat([Buffer.from(`blob ${content.length}\0`),content]);
 const hash=createHash("sha1").update(raw).digest("hex");
 const object=join(cfg,".git","objects",hash.slice(0,2),hash.slice(2));
 mkdirSync(dirname(object),{recursive:true});writeFileSync(object,deflateSync(raw));
 const alias=join(cfg,"skills","credential-object");mkdirSync(dirname(alias),{recursive:true});linkSync(object,alias);
 const r=await rule(mode);
 expect(cliHomeVerdict(r,ws,"Read",{file_path:object})).toBe("home");
 expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe(false);
});
