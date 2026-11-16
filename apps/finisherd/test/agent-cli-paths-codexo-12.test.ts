// The codex-o probing re-check 7D codexo-12 (at de9b381b, `home/review-7d-guard-codexo-12`): its GAP
// characterisations are now must-deny regressions. B: git discovery applies the per-process rule to
// every candidate before any skip. C: a walked inventory folder backed by an agent-writable root is
// refused at session start (`agent-cli-home.test.ts`); the guard itself stays fail-closed here.
// Dummy temp homes only. No real CLI invocation, mounts, or credential reads.
import { closeSync, existsSync, linkSync, mkdirSync, mkdtempSync, openSync, readFileSync, realpathSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { spawnSync } from "node:child_process";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv, type PathEnv } from "../src/agent/cli-paths.ts";
import { inventory } from "../src/agent/cli-inventory.ts";
let root:string, home:string, cfg:string, ws:string;
function put(p:string, data="DUMMY-12") { mkdirSync(dirname(p),{recursive:true}); writeFileSync(p,data); return p; }
beforeEach(()=>{root=realpathSync.native(mkdtempSync(join(tmpdir(),"fin-review12-"))); home=join(root,"home"); cfg=join(home,".claude"); ws=join(root,"workspace"); mkdirSync(cfg,{recursive:true}); mkdirSync(ws);});
afterEach(()=>rmSync(root,{recursive:true,force:true}));
async function rule(mode:boolean) { return ruleFor(cliHomeRule((await resolveCliHome("claudeCode",process.platform,{HOME:home,USERPROFILE:home}))!,ws,process.platform),mode); }
for(const mode of [false,true]) {
 for(const route of ["fixed","listed-file","listed-dir","linked-child","git-config","git-dir"]) for(const target of ["/proc/self/fd/222","/dev/fd/222","/dev/stdin"]) test.skipIf(process.platform!=="linux")(`source walk ${route} ${target} (${mode})`,async()=>{
  const source=join(cfg,route==="fixed"?".credentials.json":route==="listed-file"?"unknown-secret":route==="listed-dir"?"unknown-folder":route==="linked-child"?"daemon/child":route==="git-config"?"plugins/cache/m/p/1/.git/config":"plugins/cache/m/p/1/.git");
  mkdirSync(dirname(source),{recursive:true}); symlinkSync(target,source);
  const r=await rule(mode), inv=inventory(r,hostEnv());
  // Every route, git discovery included (review 7D codexo-12 B): the source walk comes before any skip.
  expect(inv.incomplete.length).toBeGreaterThan(0);
 });
 for(const location of ["plugins/marketplaces/m/.git","plugins/cache/m/p/1/.git"]) for(const daemonView of ["absent","file"]) for(const hardlink of [false,true]) test.skipIf(process.platform!=="linux")(`B a per-process ${location} (daemon sees ${daemonView}, hardlink ${hardlink}) fails the check closed (${mode})`,async()=>{
  const secret=put(join(cfg,"skills/backing/config"),'[remote "origin"]\nurl = https://dummy:REVIEW12@example.invalid/repo\n');
  const alias=hardlink?join(cfg,"skills/ordinary"):secret; if(hardlink) linkSync(secret,alias);
  const source=join(cfg,location); mkdirSync(dirname(source),{recursive:true});
  const harmless=put(join(ws,"daemon-file"));
  const guardFd=daemonView==="file"?openSync(harmless,"r"):undefined;
  const fd=guardFd ?? 222; expect(existsSync(`/proc/self/fd/${fd}`)).toBe(daemonView==="file");
  symlinkSync(`/proc/self/fd/${fd}`,source);
  const r=await rule(mode); expect(inventory(r,hostEnv()).incomplete.length).toBeGreaterThan(0);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe("incomplete");
  expect(cliHomeVerdict(r,ws,"Grep",{path:dirname(alias),pattern:"REVIEW12"})).not.toBe(false);
  const dirFd=openSync(dirname(secret),"r");
  try {
   const stdio:any[]=Array(fd+1).fill("ignore"); stdio[1]="pipe"; stdio[2]="pipe"; stdio[fd]=dirFd;
   const child=spawnSync(process.execPath,["-e","const fs=require('node:fs'); process.stdout.write(JSON.stringify(process.argv.slice(1).map(p=>fs.readFileSync(p,'utf8'))))",join(source,"config"),alias],{stdio,env:{HOME:home,PATH:process.env.PATH}});
   expect(child.status,child.stderr?.toString()).toBe(0);
   expect(JSON.parse(child.stdout!.toString())).toEqual([readFileSync(secret,"utf8"),readFileSync(secret,"utf8")]);
  } finally { closeSync(dirFd); if(guardFd!==undefined) closeSync(guardFd); }
 });
 test.skipIf(process.platform!=="linux")(`C the guard alone stays fail-closed on a planted link in a writable walked folder (the session refuses that layout at start) (${mode})`,async()=>{
  const external=join(ws,"store"); mkdirSync(external); const ordinary=put(join(cfg,"skills/ordinary"));
  symlinkSync(external,join(cfg,"unknown-folder")); const r=await rule(mode);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:ordinary})).toBe(false);
  const planted=join(external,"plant");
  // `store` is the walked folder by identity: a write into it is one into that folder, refused in both
  // modes (identity first, owner 2026-11-16); confined it used to be allowed.
  expect(cliHomeVerdict(r,ws,"Write",{file_path:planted})).toBe(mode ? "aliased" : "home");
  symlinkSync("/proc/self/fd/222",planted);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:ordinary})).toBe("incomplete");
  const other=join(root,"another-workspace"); mkdirSync(other);
  expect(cliHomeVerdict(r,other,"Read",{file_path:ordinary})).toBe("incomplete");
  unlinkSync(planted); expect(cliHomeVerdict(r,ws,"Read",{file_path:ordinary})).toBe(false);
 });
 for(const fault of ["EACCES","EIO","ELOOP"]) test(`source walk lstat ${fault} fails closed (${mode})`,async()=>{
  const r=await rule(mode), env=hostEnv(), source=join(cfg,".credentials.json"), ordinary=put(join(cfg,"skills/ordinary"));
  // Into both calls a platform's source walk makes (Windows PC run at db5d6921: on win32 the inventory
  // made no `lstat` before the walk ran there too; `fileId` is the stat every platform makes).
  const fail=(p:string)=>{if(p===source) throw Object.assign(Error("injected"),{code:fault});};
  const injected:PathEnv={...env,lstat:p=>{fail(p); return env.lstat(p);},fileId:p=>{fail(p); return env.fileId(p);}};
  expect(inventory(r,injected).incomplete.length).toBeGreaterThan(0);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:ordinary},injected)).toBe("incomplete");
 });
 test.skipIf(process.platform!=="linux")(`documented post-check source swap race (${mode})`,async()=>{
  const safe=put(join(ws,"safe")), token=put(join(cfg,"skills/ordinary"),"DUMMY-TOKEN-12"), source=join(cfg,".credentials.json");
  symlinkSync(safe,source); const r=await rule(mode);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:token})).toBe(false);
  unlinkSync(source); symlinkSync(token,source);
  expect(readFileSync(source,"utf8")).toBe("DUMMY-TOKEN-12");
  expect(cliHomeVerdict(r,ws,"Read",{file_path:token})).toBe("aliased");
 });
 // Pure metadata model: neither /sys nor /run/user is itself process-relative. FUSE and
 // bind mounts can keep their textual realpath; namespace-dependent behavior is residual.
 for(const mount of ["/sys/review12","/run/user/12345/review12","/fixture/fuse","/fixture/proc-bind"]) test(`virtual mount metadata model ${mount} (${mode})`,async()=>{
  const r=await rule(mode), source=join(cfg,".credentials.json"), env=hostEnv();
  const injected:PathEnv={...env,
   lstat:p=>p===source?{isSymbolicLink:()=>true}:p.startsWith(mount)||mount.startsWith(p+"/")?{isSymbolicLink:()=>false}:env.lstat(p),
   readlink:p=>p===source?mount:env.readlink(p), realpath:p=>p===source?mount:env.realpath(p),
   fileId:p=>p===source?{key:"dummy:1",dev:"dummy",nlink:1,isFile:true,stamp:"dummy"}:env.fileId(p)};
  const inv=inventory(r,injected); expect(inv.incomplete).toEqual([]); expect(inv.targets.has(mount)).toBe(true);
 });
}
