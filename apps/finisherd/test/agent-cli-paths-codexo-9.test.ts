// Re-check 9: only temporary fake homes and dummy credentials; no real CLI invocation.
import { mkdirSync, mkdtempSync, writeFileSync, rmSync, realpathSync, linkSync, symlinkSync, readFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, dirname } from "node:path";
import { performance } from "node:perf_hooks";
import { afterEach, beforeEach, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor, encodeProjectPath } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv, insideAsOpened, guarded } from "../src/agent/cli-paths.ts";
import { inventory, SCAN_BUDGET } from "../src/agent/cli-inventory.ts";
let root:string, home:string, cfg:string, ws:string;
const dummy="DUMMY-REVIEW-9";
function put(p:string, value=dummy){mkdirSync(dirname(p),{recursive:true});writeFileSync(p,value);return p;}
beforeEach(()=>{root=realpathSync.native(mkdtempSync(join(tmpdir(),"fin-review9-")));home=join(root,"home");cfg=join(home,".claude");ws=join(root,"workspace");mkdirSync(cfg,{recursive:true});mkdirSync(ws);});
afterEach(()=>rmSync(root,{recursive:true,force:true}));
async function rule(mode:boolean,harness:"claudeCode"|"codex"="claudeCode"){
 const h=(await resolveCliHome(harness,process.platform,{HOME:home,USERPROFILE:home}))!;
 return ruleFor(cliHomeRule(h,ws,process.platform),mode);
}
for(const mode of [false,true]) {
 for(const git of [".git",".GIT",".gIt"]) for(const layout of ["config","modules/lib/config","modules/libs/sub/config","modules/outer/modules/inner/config","worktrees/child/config.worktree"]) test(`git component ${git}/${layout} denied (${mode})`,async()=>{
  const p=put(join(cfg,"plugins","cache","m","p","1",git,layout));
  expect(cliHomeVerdict(await rule(mode),ws,"Read",{file_path:p})).toBe("home");
 });
 for(const name of [".NETRC","_NeTrC",".NPMRC",".PYPIRC",".YARNRC.YML",".ENV","server.PEM","client.kEy"]) test(`folded name and many-file content search ${name} (${mode})`,async()=>{
  const base=join(cfg,"skills","s");for(let i=0;i<80;i++)put(join(base,`${i}.md`),"ordinary");
  const p=put(join(base,"deep","deeper",name)); const r=await rule(mode);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:p})).toBe("home");
  for(const output_mode of ["content","files_with_matches","count"])expect(cliHomeVerdict(r,ws,"Grep",{path:base,pattern:dummy,output_mode,hidden:true})).toBe("home");
  expect(cliHomeVerdict(r,ws,"Glob",{path:base,pattern:"**/*"})).toBe("home");
 });
 for(const name of ["credentials.json",".docker/config.json","token","id_rsa",".env.local"]) test(`plugin-owned data residual ${name} (${mode})`,async()=>{
  const p=put(join(cfg,"plugins","cache","m","p","1",name)); const r=await rule(mode);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:p})).toBe(false);
  expect(cliHomeVerdict(r,ws,"Grep",{path:dirname(p),pattern:dummy,output_mode:"content"})).toBe(false);
  const data=put(join(cfg,"plugins","data","p",name));
  expect(cliHomeVerdict(r,ws,"Read",{file_path:data})).not.toBe(false);
 });
 for(const layout of ["config","modules/simple/config","modules/libs/sub/config","modules/outer/modules/inner/config"]) test(`git config identity ${layout} (${mode})`,async()=>{
  const p=put(join(cfg,"plugins","cache","m","p","1",".git",layout),'[remote "origin"]\n url = https://dummy:DUMMY-REVIEW-9@example.invalid/repo.git\n');
  const alias=join(cfg,"skills","alias");mkdirSync(dirname(alias),{recursive:true});linkSync(p,alias);
  const r=await rule(mode);expect(inventory(r,hostEnv()).incomplete).toEqual([]);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:p})).toBe("home");
  const gap=layout.includes("libs/sub")||layout.includes("outer/modules");
  // GAP characterization: these supported submodule gitdirs are missed by the one-level glob.
  expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe(gap?false:"aliased");
  expect(cliHomeVerdict(r,ws,"Grep",{path:dirname(alias),pattern:dummy,output_mode:"content"})).toBe(gap?false:"aliased");
  expect(readFileSync(alias,"utf8")).toContain(dummy);
 });
 test(`gitdir file and GIT_DIR-style relocated metadata (${mode})`,async()=>{
  const base=join(cfg,"skills","repo");const meta=join(base,"metadata");const config=put(join(meta,"config"));
  const gitfile=put(join(base,".git"),`gitdir: ${meta}\n`);const r=await rule(mode);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:gitfile})).toBe("home");
  expect(cliHomeVerdict(r,ws,"Grep",{path:base,pattern:dummy})).toBe("home");
  // Relocated metadata isn't parsed: documented path-only/custom-layout residual.
  expect(cliHomeVerdict(r,ws,"Read",{file_path:config})).toBe(false);
 });
 test(`writes Edit mkdir-through-Write and symlink targets (${mode})`,async()=>{
  ws=root;const memory=join(cfg,"projects",encodeProjectPath(ws),"memory");
  const walked=join(cfg,"scratch","existing");const existing=put(join(walked,"old"));
  const alias=join(memory,"to-walked");mkdirSync(memory,{recursive:true});symlinkSync(walked,alias,"dir");
  const r=await rule(mode);
  for(const tool of ["Write","Edit","MultiEdit","NotebookEdit"])for(const dest of [existing,join(walked,"new","deep","file"),join(alias,"new"),join(cfg,"new-top","deep","file")]) {
   expect(insideAsOpened(ws,dest,home,true)).toBe(true);
   expect(cliHomeVerdict(r,ws,tool,{file_path:dest,notebook_path:dest,content:dummy,old_string:dummy,new_string:"x"})).not.toBe(false);
  }
  // Native Write only receives file_path/content: extra rename/mkdir/symlink fields confer no operation.
  const safe=join(memory,"new","note");
  expect(cliHomeVerdict(r,ws,"Write",{file_path:safe,content:"symlink: target",rename_to:existing,symlink:existing,mkdir:walked})).toBe(false);
  expect(existsSync(safe)).toBe(false); // the guard is pure policy, never a filesystem writer.
  for(const name of ["Rename","Mkdir","Symlink"]) expect(guarded(name)).toBe(false);
 });
 test(`symlink search does not follow outbound directory (${mode})`,async()=>{
  const base=join(cfg,"skills","s");mkdirSync(base,{recursive:true});const external=join(root,"external");put(join(external,".env"));symlinkSync(external,join(base,"out"),"dir");
  expect(cliHomeVerdict(await rule(mode),ws,"Grep",{path:base,pattern:dummy})).toBe(false);
 });
 test(`new name scan overflow is local and fails closed (${mode})`,async()=>{
  const base=join(cfg,"skills","s");mkdirSync(base,{recursive:true});const r=await rule(mode),env=hostEnv();
  const overflow={...env,readdir:(p:string)=>p===base?(function*(){for(let i=0;i<=SCAN_BUDGET;i++)yield{name:`f${i}`,isDir:false,isSymbolicLink:false};})():env.readdir(p)};
  expect(cliHomeVerdict(r,ws,"Grep",{path:base,pattern:dummy},overflow)).toBe("unscannable");
  expect(cliHomeVerdict(r,ws,"Read",{file_path:put(join(ws,"plain"))},overflow)).toBe(false);
 });
}
test("path-only many-file search scan timings",async()=>{
 const base=join(cfg,"skills","s");for(let i=0;i<3000;i++)put(join(base,`${i}.md`));const r=await rule(true);const times=[];
 for(let i=0;i<5;i++){const t=performance.now();expect(cliHomeVerdict(r,ws,"Grep",{path:base,pattern:dummy,output_mode:"content"})).toBe(false);times.push(performance.now()-t);}
 console.log("PERF review9 3000-file name+alias scan ms",times);expect(Math.max(...times)).toBeLessThan(2000);
},60000);
// Real 8.3 aliases must be verified on NTFS; a Linux folder named GIT~1 proves nothing about NTFS.
test.skipIf(process.platform!=="win32")("NTFS .git short name in read exception",async(ctx)=>{
 const {spawnSync}=await import("node:child_process");const long=join(cfg,"skills","s",".git");put(join(long,"config"));
 const out=spawnSync("cmd.exe",["/d","/c",`for %I in ("${long}") do @echo %~sI`],{encoding:"utf8"});const short=out.stdout.trim();
 if(out.status!==0||short.toLowerCase()===long.toLowerCase())ctx.skip("8.3 name not available");
 expect(cliHomeVerdict(await rule(true),ws,"Read",{file_path:join(short,"config")})).not.toBe(false);
});

for (const mode of [false,true]) {
 test(`traversal chain denies write through read-only skills (${mode})`,async()=>{
  const dest=put(join(ws,"dest"));
  symlinkSync(ws,join(cfg,"skills"),"dir");
  symlinkSync(cfg,join(ws,"home-link"),"dir");
  symlinkSync(join(ws,"home-link","skills"),join(ws,"chain"),"dir");
  const r=await rule(mode);
  for(const tool of ["Read","Write","Edit"])expect(cliHomeVerdict(r,ws,tool,{file_path:join(ws,"chain","dest")})).not.toBe(false);
 });
 test(`legitimate read traverses linked home into skills (${mode})`,async()=>{
  const dest=put(join(cfg,"skills","s","note.md"));symlinkSync(cfg,join(ws,"home-link"),"dir");
  const r=await rule(mode);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:join(ws,"home-link","skills","s","note.md")})).toBe(false);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:dest})).toBe(false);
 });
 test(`GAP dotdot in symlink target hides home traversal (${mode})`,async()=>{
  put(join(ws,"file"));mkdirSync(join(ws,"dir"));mkdirSync(join(cfg,"skills"));
  symlinkSync(join(ws,"dir"),join(cfg,"skills","out"),"dir");
  symlinkSync(join(cfg,"skills","out"),join(ws,"bridge"),"dir");
  const alias=join(ws,"alias");symlinkSync(`${ws}/bridge/../file`,alias);
  const r=await rule(mode);
  expect(realpathSync.native(alias)).toBe(join(ws,"file"));
  expect(insideAsOpened(ws,alias,home,true)).toBe(true);
  // GAP: path.join in traversal removes bridge/.. before walking the link target.
  for(const tool of ["Read","Write","Edit"])expect(cliHomeVerdict(r,ws,tool,{file_path:alias})).toBe(false);
  // Literal dotdot in the request itself is normalized by the CLI before open.
  expect(cliHomeVerdict(r,ws,"Write",{file_path:`${ws}/bridge/../file`})).toBe(false);
 });
}

for(const mode of [false,true])for(const fault of ["stat-error","listing-null"])test(`GAP git expansion failure silently skips identities ${fault} (${mode})`,async()=>{
 const cache=join(cfg,"plugins","cache");const secret=put(join(cache,"m","p","1",".git","config"));
 const alias=join(cfg,"skills","alias");mkdirSync(dirname(alias),{recursive:true});linkSync(secret,alias);
 const r=await rule(mode),env=hostEnv();
 expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe("aliased");
 const bad={...env,fileId:(p:string)=>{if(fault==="stat-error"&&p===cache)throw Object.assign(new Error("dummy denied"),{code:"EACCES"});return env.fileId(p);},readdir:(p:string)=>fault==="listing-null"&&p===cache?null:env.readdir(p)};
 expect(inventory(r,bad).incomplete).toEqual([]);
 expect(cliHomeVerdict(r,ws,"Read",{file_path:alias},bad)).toBe(false);
});
