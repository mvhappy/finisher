// The codex-o probing re-check 7D codexo-11 (at aaee4ba1, `home/review-7d-guard-codexo-11`): its GAP
// characterisations are now must-deny regressions; fake homes only. A: a credential source whose
// walk (any hop of its link chain) passes a per-process path is never resolved in finisherd and
// trusted: the inventory is incomplete for it, so the check fails closed.
import { closeSync, linkSync, mkdirSync, mkdtempSync, openSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import { dirname, join, relative, win32, posix } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv, traversal, type PathEnv } from "../src/agent/cli-paths.ts";
import { linkOrSkip } from "./support/link-or-skip.ts";
import { inventory, SCAN_BUDGET } from "../src/agent/cli-inventory.ts";
let root: string, home: string, cfg: string, ws: string;
function put(p: string, value = "DUMMY-REVIEW-11") { mkdirSync(dirname(p), {recursive:true}); writeFileSync(p,value); return p; }
beforeEach(() => { root=realpathSync.native(mkdtempSync(join(tmpdir(),"fin-review11-"))); home=join(root,"home"); cfg=join(home,".claude"); ws=join(root,"workspace"); mkdirSync(cfg,{recursive:true}); mkdirSync(ws); });
afterEach(() => rmSync(root,{recursive:true,force:true}));
async function rule(mode: boolean) { return ruleFor(cliHomeRule((await resolveCliHome("claudeCode",process.platform,{HOME:home,USERPROFILE:home}))!,ws,process.platform),mode); }

for (const mode of [false,true]) {
 for (const depth of [0,1,4,16]) for (const relativeTarget of [false,true]) test.skipIf(process.platform!=="linux")(`per-process request chain ${depth}, relative ${relativeTarget} (${mode})`,async()=>{
  mkdirSync(join(ws,"dir")); put(join(ws,"plain")); const fd=openSync(join(ws,"dir"),"r");
  try {
   symlinkSync(`/proc/self/fd/${fd}`,join(ws,"bridge"));
   let target=relativeTarget?"bridge/../plain":`${ws}/bridge/../plain`;
   for(let i=0;i<=depth;i++) { const p=join(ws,`hop${i}`); symlinkSync(target,p); target=relativeTarget?`hop${i}`:p; }
   const alias=join(ws,`hop${depth}`); expect(readFileSync(alias,"utf8")).toBe("DUMMY-REVIEW-11");
   for(const tool of ["Read","Write","Edit","Grep","Glob"]) expect(cliHomeVerdict(await rule(mode),ws,tool,{file_path:alias,path:alias,pattern:"*"})).toBe("unresolvable");
  } finally { closeSync(fd); }
 });
 for(const depth of [0,3]) test.skipIf(process.platform!=="linux")(`A a credential source through a per-process path fails the check closed, chain ${depth} (${mode})`,async()=>{
  const token=JSON.stringify({claudeAiOauth:{accessToken:"DUMMY-OAUTH-REVIEW-11",refreshToken:"DUMMY-REFRESH-11",expiresAt:4102444800000,scopes:["user:inference"]}});
  const harmless=put(join(ws,"ordinary"),"ordinary guard process file");
  const alias=put(join(cfg,"skills","session.txt"),token);
  const fd=openSync(harmless,"r"), secretFd=openSync(alias,"r");
  try {
   let target=`/proc/self/fd/${fd}`;
   for(let i=0;i<depth;i++) { const p=join(ws,`source${i}`); symlinkSync(target,p); target=p; }
   const source=join(cfg,".credentials.json"); symlinkSync(target,source);
   const r=await rule(mode); expect(cliHomeVerdict(r,ws,"Read",{file_path:source})).not.toBe(false);
   expect(inventory(r,hostEnv()).incomplete.length).toBeGreaterThan(0);
   expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe("incomplete");
   expect(cliHomeVerdict(r,ws,"Grep",{path:dirname(alias),pattern:"DUMMY"})).not.toBe(false);
   expect(readFileSync(source,"utf8")).toBe("ordinary guard process file");
   const stdio: any[]=Array(Math.max(fd,2)+1).fill("ignore"); stdio[1]="pipe"; stdio[2]="pipe"; stdio[fd]=secretFd;
   const child=spawnSync(process.execPath,["-e","const fs=require('node:fs'); process.stdout.write(JSON.stringify(process.argv.slice(1).map(p=>fs.readFileSync(p,'utf8'))))",source,alias],{stdio,env:{HOME:home,PATH:process.env.PATH}});
   expect(child.status,child.stderr?.toString()).toBe(0);
   expect(JSON.parse(child.stdout!.toString())).toEqual([token,token]);
  } finally { closeSync(fd); closeSync(secretFd); }
 });
 for(const relativeTarget of [false,true]) for(const fault of ["none","null","throw","resolve","stat","budget"]) test(`linked git cycle, relative ${relativeTarget}, fault ${fault} (${mode})`,async()=>{
  const g=join(cfg,"plugins/cache/m/p/1/.git"); mkdirSync(g,{recursive:true});
  const backing=join(cfg,"skills","metadata"); const secret=put(join(backing,"child","config"));
  const modules=join(g,"modules"); linkOrSkip(relativeTarget?relative(g,backing):backing,modules,true);
  linkOrSkip(backing,join(backing,"cycle"),true); linkOrSkip(backing,join(g,"duplicate"),true);
  const alias=join(cfg,"skills","alias"); linkSync(secret,alias); const r=await rule(mode), env=hostEnv();
  const fail=()=>{throw Object.assign(new Error("injected dummy EACCES"),{code:"EACCES"});};
  const at=(p:string)=>p===modules || p===join(g,"duplicate");
  const bad:PathEnv={...env,
   realpath:p=>at(p)&&fault==="resolve"?fail():env.realpath(p),
   fileId:p=>at(p)&&fault==="stat"?fail():env.fileId(p),
   readdir:p=>at(p)&&fault==="null"?null:at(p)&&fault==="throw"?fail():at(p)&&fault==="budget"?(function*(){for(let i=0;i<=SCAN_BUDGET;i++)yield {name:`f${i}`,isDir:false,isSymbolicLink:false};})():env.readdir(p)};
  const inv=inventory(r,bad);
  if(fault==="none") { expect(inv.incomplete).toEqual([]); expect(cliHomeVerdict(r,ws,"Read",{file_path:alias},bad)).toBe("aliased"); }
  else { expect(inv.incomplete.length).toBeGreaterThan(0); expect(cliHomeVerdict(r,ws,"Read",{file_path:alias},bad)).toBe("incomplete"); }
 });
 test(`ordinary workspace and skill controls (${mode})`,async()=>{
  const r=await rule(mode); for(const p of [put(join(ws,"ordinary")),put(join(cfg,"skills","ordinary"))]) expect(cliHomeVerdict(r,ws,"Read",{file_path:p})).toBe(false);
 });
}

// Pure Windows path model, no host FS calls: catches traversal regressions but does not prove
// Windows kernel/reparse semantics. Relative junction readlink payloads are intentionally injected.
for(const separator of ["\\","/","mixed"]) for(const relativeTarget of [false,true]) for(const destination of ["safe","home"]) for(const dots of [0,1,2]) test(`Windows model ${separator}, relative ${relativeTarget}, ${destination}, dots ${dots}`,()=>{
 const path=win32, base="C:\\fixture\\workspace", protectedDir="C:\\fixture\\home\\.claude";
 const links=new Map<string,string>(); const key=(p:string)=>path.normalize(p).toLowerCase();
 const dest=destination==="safe"?path.join(base,"backing"):path.join(protectedDir,"skills");
 const suffix=Array(dots).fill("down").join("\\");
 const raw=path.join(dest,suffix)+("\\..".repeat(dots))+"\\ordinary";
 const spelling=(p:string)=>separator==="/"?p.replaceAll("\\","/"):separator==="mixed"?p.replace(/\\/g,(_,offset:number)=>offset%2?"/":"\\"):p;
 links.set(key(path.join(base,"bridge")),spelling(relativeTarget?path.relative(base,raw):raw));
 links.set(key(path.join(base,"alias")),spelling(relativeTarget?"bridge":path.join(base,"bridge")));
 const env:PathEnv={platform:"win32",path,
  lstat:p=>({isSymbolicLink:()=>links.has(key(p))}), readlink:p=>links.get(key(p))!,
  realpath:()=>{throw new Error("unused model method");},fileId:()=>null,readdir:()=>[]};
 const visited=traversal(spelling(path.join(base,"alias")),env)!;
 expect(visited).not.toBeNull(); expect(key(visited.at(-1)!)).toBe(key(path.join(dest,"ordinary")));
 expect(visited.some(p=>key(p).startsWith(key(protectedDir)))).toBe(destination==="home");
});

for(const platform of ["linux","darwin","win32"] as const) test(`platform split: link before target dotdot (${platform})`,()=>{
 const path=platform==="win32"?win32:posix;
 const base=platform==="win32"?"C:\\fixture\\workspace":"/fixture/workspace";
 const home=platform==="win32"?"C:\\fixture\\home\\.claude":"/fixture/home/.claude";
 const links=new Map([[path.join(base,"bridge"),path.join(home,"skills")],[path.join(base,"alias"),path.join(base,"bridge")+"/../ordinary"]]);
 const env:PathEnv={platform,path,lstat:p=>({isSymbolicLink:()=>links.has(p)}),readlink:p=>links.get(p)!,realpath:()=>{throw Error("unused");},fileId:()=>null,readdir:()=>[]};
 const visited=traversal(path.join(base,"alias"),env)!;
 expect(visited.at(-1)).toBe(path.join(platform==="win32"?base:home,"ordinary"));
 expect(visited.some(p=>p.startsWith(home))).toBe(platform!=="win32");
});
