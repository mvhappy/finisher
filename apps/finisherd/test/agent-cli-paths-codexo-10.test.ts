// Review 10: fake homes only. GAP tests characterize findings, not must-deny success.
import { mkdirSync, mkdtempSync, writeFileSync, rmSync, realpathSync, linkSync, readFileSync, symlinkSync, openSync, closeSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv, traversal, throughPerProcess } from "../src/agent/cli-paths.ts";
import { inventory, SCAN_BUDGET } from "../src/agent/cli-inventory.ts";
let root:string, home:string, cfg:string, ws:string;
const dummy="DUMMY-REVIEW-10";
function put(p:string,v=dummy){mkdirSync(dirname(p),{recursive:true});writeFileSync(p,v);return p;}
function link(t:string,p:string){mkdirSync(dirname(p),{recursive:true});symlinkSync(t,p);}
beforeEach(()=>{root=realpathSync.native(mkdtempSync(join(tmpdir(),"fin-review10-")));home=join(root,"home");cfg=join(home,".claude");ws=join(root,"workspace");mkdirSync(cfg,{recursive:true});mkdirSync(ws);});
afterEach(()=>rmSync(root,{recursive:true,force:true}));
async function rule(mode:boolean){const h=(await resolveCliHome("claudeCode",process.platform,{HOME:home,USERPROFILE:home}))!;return ruleFor(cliHomeRule(h,ws,process.platform),mode);}
for(const mode of [false,true]) {
 for(const base of [".git","plugins/cache/m/p/1/.git","plugins/marketplaces/m/.git"])for(const name of ["config","config.worktree"])for(const depth of [0,1,5,30])test(`fixed metadata ${base}/${name} depth ${depth} (${mode})`,async()=>{
  const secret=put(join(cfg,base,...Array(depth).fill("modules/nested"),name));const alias=join(cfg,"skills","alias");mkdirSync(dirname(alias),{recursive:true});linkSync(secret,alias);
  const r=await rule(mode);expect(inventory(r,hostEnv()).incomplete).toEqual([]);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe("aliased");
 });
 for(const part of ["modules","modules/outer/modules","worktrees"])test(`GAP B linked git directory ${part} (${mode})`,async()=>{
  const g=join(cfg,"plugins/cache/m/p/1/.git");mkdirSync(g,{recursive:true});const backing=join(cfg,"skills","metadata");const secret=put(join(backing,"child","config"),'[remote "origin"]\n url = https://dummy:DUMMY-REVIEW-10@example.invalid/repo.git\n');
  link(backing,join(g,part));const alias=join(cfg,"skills","alias");linkSync(secret,alias);const r=await rule(mode);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:join(g,part,"child","config")})).toBe("home");
  expect(inventory(r,hostEnv()).incomplete).toEqual([]);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe(false);
  expect(cliHomeVerdict(r,ws,"Grep",{path:backing,pattern:dummy})).toBe(false);
  expect(readFileSync(alias,"utf8")).toContain(dummy);
 });
 for(const fault of ["null","throw","partial","stat","resolve"])test(`nested git failure ${fault} (${mode})`,async()=>{
  const g=join(cfg,"plugins/cache/m/p/1/.git");const d=join(g,"modules/outer/modules/inner");const secret=put(join(d,"config"));const alias=join(cfg,"skills/alias");mkdirSync(dirname(alias),{recursive:true});linkSync(secret,alias);
  const env=hostEnv();const fail=()=>{throw Object.assign(new Error("dummy error"),{code:"EACCES"});};
  const bad={...env,readdir:(p:string)=>p===d&&["null","throw","partial"].includes(fault)?fault==="null"?null:fault==="throw"?fail():(function*(){yield {name:"ordinary",isDir:false,isSymbolicLink:false};fail();})():env.readdir(p),fileId:(p:string)=>p===secret&&fault==="stat"?fail():env.fileId(p),realpath:(p:string)=>p===secret&&fault==="resolve"?fail():env.realpath(p)};
  const r=await rule(mode);expect(inventory(r,bad).incomplete.length).toBeGreaterThan(0);expect(cliHomeVerdict(r,ws,"Read",{file_path:alias},bad)).toBe("incomplete");
 });
 test(`objects are not listed and gitdir file contents are not read (${mode})`,async()=>{
  const g=join(cfg,"plugins/cache/m/p/1/.git");put(join(g,"config"));put(join(g,"objects/aa/object"));put(join(cfg,"plugins/marketplaces/m/.git"),`gitdir: ${ws}/never-follow\n`);
  const env=hostEnv();const bad={...env,readdir:(p:string)=>{if(p.includes("/objects")||p.includes("never-follow"))throw new Error("must not visit");return env.readdir(p);}};
  expect(inventory(await rule(mode),bad).incomplete).toEqual([]);
 });
 for(const absolute of [false,true])for(const dots of [1,2,4])test(`link-before-dotdot ${absolute} ${dots} (${mode})`,async()=>{
  let dest=ws;for(let i=0;i<dots;i++)dest=join(dest,`d${i}`);mkdirSync(dest,{recursive:true});put(join(ws,"plain"));mkdirSync(join(cfg,"skills"));link(dest,join(cfg,"skills","out"));link(join(cfg,"skills/out"),join(ws,"bridge"));
  const target=`${absolute?ws+"/":""}bridge/${"../".repeat(dots)}plain`;const alias=join(ws,"alias");link(target,alias);expect(realpathSync.native(alias)).toBe(join(ws,"plain"));
  const r=await rule(mode);expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe("linkOut");expect(cliHomeVerdict(r,ws,"Write",{file_path:alias})).toBe("home");
 });
 test.skipIf(process.platform!=="linux")(`GAP C relative dotdot erases per-process passage (${mode})`,async()=>{
  const dir=join(ws,"dir");mkdirSync(dir);const plain=put(join(ws,"plain"));const fd=openSync(dir,"r");
  try{link(`/proc/self/fd/${fd}`,join(ws,"bridge"));link("bridge/../plain",join(ws,"alias"));const alias=join(ws,"alias");
   expect(realpathSync.native(alias)).toBe(plain);expect(readFileSync(alias,"utf8")).toBe(dummy);
   expect(throughPerProcess(alias,hostEnv())).toBe(false);
   expect(traversal(alias,hostEnv())!.some(p=>p.startsWith("/proc/"))).toBe(true);
   expect(cliHomeVerdict(await rule(mode),ws,"Read",{file_path:alias})).toBe(false);
   // Absolute stored target retains the components: same endpoint, now correctly refused.
   link(`${ws}/bridge/../plain`,join(ws,"absolute"));expect(cliHomeVerdict(await rule(mode),ws,"Read",{file_path:join(ws,"absolute")})).toBe("unresolvable");
  }finally{closeSync(fd);}
 });
 test.skipIf(process.platform!=="linux")(`GAP A per-process alias resolves to dummy sign-in in another process (${mode})`,async()=>{
  const safeDir=join(ws,"dir"),secretDir=join(cfg,"dir");mkdirSync(safeDir);mkdirSync(secretDir);
  put(join(ws,".credentials.json"),"ordinary workspace fixture");const secret=put(join(cfg,".credentials.json"),"DUMMY-OAUTH-REVIEW-10");
  const fd=openSync(safeDir,"r"),other=openSync(secretDir,"r");
  try {link(`/proc/self/fd/${fd}`,join(ws,"bridge"));const alias=join(ws,"alias");link("bridge/../.credentials.json",alias);
   const r=await rule(mode);expect(cliHomeVerdict(r,ws,"Read",{file_path:secret})).toBe("home");expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe(false);
   expect(readFileSync(alias,"utf8")).toBe("ordinary workspace fixture");
   const stdio:any[]=Array(Math.max(fd,2)+1).fill("ignore");stdio[1]="pipe";stdio[2]="pipe";stdio[fd]=other;
   // A plain unsigned Node child, not Claude/Codex: demonstrates kernel resolution only.
   const child=spawnSync(process.execPath,["-e","process.stdout.write(require('node:fs').readFileSync(process.argv[1],'utf8'))",alias],{stdio});
   expect(child.status,child.stderr?.toString()).toBe(0);expect(child.stdout?.toString()).toBe("DUMMY-OAUTH-REVIEW-10");
  } finally {closeSync(fd);closeSync(other);}
 });
 test(`git budget is separate from non-git files (${mode})`,async()=>{
  const g=join(cfg,".git");put(join(g,"config"));const r=await rule(mode),env=hostEnv();
  const big={...env,readdir:(p:string)=>p===g?(function*(){for(let i=0;i<=SCAN_BUDGET;i++)yield {name:`f${i}`,isDir:false,isSymbolicLink:false};})():env.readdir(p)};
  expect(inventory(r,big).incomplete.length).toBeGreaterThan(0);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:put(join(cfg,"skills/plain"))},big)).toBe("incomplete");
 });
}
