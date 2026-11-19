// Re-check 16 at b5d84c28. Dummy fixtures only; no signed-in CLI execution.
import { linkSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync, symlinkSync, unlinkSync, readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv, type PathEnv } from "../src/agent/cli-paths.ts";
import { workspaceRoots, serverWideRoots, bothSpellings } from "../src/agent/cli-overlap.ts";
import { rebase } from "../src/agent/cli-identity.ts";
import { oneCheck, withoutShared, traversal } from "../src/agent/cli-kernel.ts";
import { aliasMount } from "./support/alias-mount.ts";
import { linkOrSkip } from "./support/link-or-skip.ts";
let root: string, home: string, cfg: string, ws: string;
const dir = (p: string) => (mkdirSync(p, {recursive:true}), p);
const put = (p: string, s = "DUMMY-16") => (dir(dirname(p)), writeFileSync(p,s),p);
beforeEach(() => {root=realpathSync.native(mkdtempSync(join(tmpdir(),"review16-"))); home=dir(join(root,"home")); cfg=dir(join(home,".claude")); ws=dir(join(root,"project/workspace/S1"));});
afterEach(() => rmSync(root,{recursive:true,force:true}));
async function rule(mode=true) {return ruleFor(cliHomeRule((await resolveCliHome("claudeCode",process.platform,{HOME:home,USERPROFILE:home}))!,ws),mode);}

// Findings assert actual behavior, so passing does not imply absence of findings.
for (const tool of ["Grep","Glob"] as const) test(`A1 nested mount of a single-link credential folder: ${tool} is refused`,async(ctx)=>{
 // Windows: ripgrep enters no junction or volume mount point, so the guard's crossing check returns at once (PC run at 89c23cc0: real `rg` over both printed nothing).
 if (process.platform==="win32") return ctx.skip("ripgrep enters no junction or volume mount point on Windows (PC run at 89c23cc0)");
 const cred=put(join(cfg,".credentials.json"),"DUMMY-TOKEN-16");
 const mount=dir(join(ws,"mounted-home")); const env=aliasMount(hostEnv(),mount,cfg); const r={...await rule(), writableNow:()=>bothSpellings([ws,dirname(ws)],env)};
 expect(hostEnv().fileId(cred)!.nlink).toBe(1);
 expect(cliHomeVerdict(r,ws,"Read",{file_path:join(mount,".credentials.json")},env)).not.toBe(false);
 // A search crossing the mount is refused, whatever the credential's link count (review 7D codexo-16 A1).
 expect(cliHomeVerdict(r,ws,tool,{path:ws,output_mode:"content",pattern:tool==="Glob"?"**/*":"DUMMY"},env)).not.toBe(false);
 // Directory entry is a folder (not a link); a recursive search crosses it.
 expect([...env.readdir(ws)!].find(e=>e.name==="mounted-home")!.isSymbolicLink).toBe(false);
 expect(env.fileId(join(mount,".credentials.json"))!.key).toBe(hostEnv().fileId(cred)!.key);
});

for (const mode of [false,true]) {
 test(`identity rebase tail, dotdot, nested link and exception aliases (${mode})`,async()=>{
  const safe=put(join(cfg,"skills/x/SKILL.md")); put(join(cfg,".credentials.json"));
  const other=put(join(cfg,"projects/other/t.jsonl")); const mount=join(root,"mount");
  const env=aliasMount(hostEnv(),mount,cfg),r=await rule(mode);
  for(const p of [join(mount,"skills/x/SKILL.md"),join(mount,"skills/x/../x/SKILL.md")]) expect(cliHomeVerdict(r,ws,"Read",{file_path:p},env)).toBe(false);
  linkOrSkip(other,join(cfg,"skills/x/link"));
  expect(cliHomeVerdict(r,ws,"Read",{file_path:join(mount,"skills/x/link")},env)).not.toBe(false);
  expect(cliHomeVerdict(r,ws,"Read",{file_path:mount+"/skills/../.credentials.json"},env)).not.toBe(false);
  const skillsAlias=aliasMount(hostEnv(),join(root,"skills-mount"),dirname(dirname(safe)));
  expect(cliHomeVerdict(r,ws,"Read",{file_path:join(root,"skills-mount/x/SKILL.md")},skillsAlias)).toBe(false);
 });
 test(`stable spellings, workspace parent searches, fresh metadata recovery (${mode})`,async()=>{
  const plain=put(join(ws,"a")), skill=put(join(cfg,"skills/x/SKILL.md")); const r=await rule(mode);
  for(const tool of ["Read","Write","Edit","NotebookEdit"]) expect(cliHomeVerdict(r,ws,tool,{file_path:plain,notebook_path:plain})).toBe(false);
  for(const p of [ws,dirname(ws),dirname(dirname(ws))]) for(const tool of ["Grep","Glob"]) expect(cliHomeVerdict(r,ws,tool,{path:p,pattern:"*"})).toBe(false);
  expect(cliHomeVerdict(r,ws,"Grep",{path:home,pattern:"x"})).not.toBe(false);
  const native=hostEnv(); let bad=true;
  const env={...native,lstat:(p:string)=>{if(bad&&p===skill)throw Object.assign(new Error("dummy"),{code:"EIO"});return native.lstat(p);}};
  expect(cliHomeVerdict(r,ws,"Read",{file_path:skill},env)).not.toBe(false);bad=false;
  expect(cliHomeVerdict(r,ws,"Read",{file_path:skill},env)).toBe(false);
 });
 test(`folder inode/dev zero fail closed (${mode})`,async()=>{
  const plain=put(join(ws,"a")),native=hostEnv(),r=await rule(mode);
  for(const field of ["dev","ino"]){const env={...native,lstat:(p:string)=>{const s=native.lstat(p);return p===ws?{...s,isSymbolicLink:()=>false,dev:s.dev,ino:s.ino,[field]:0n}:s;}};
   expect(cliHomeVerdict(r,ws,"Read",{file_path:plain},env as PathEnv)).not.toBe(false);}
 });
 test(`same target link rewrite stays usable (${mode})`,async()=>{
  const plain=put(join(ws,"a")),link=join(ws,"link");linkOrSkip(plain,link);
  const native=hostEnv();let calls=0;
  const env={...native,realpath:(p:string)=>{const s=native.realpath(p);if(p===link&&++calls===2){unlinkSync(link);symlinkSync(plain,link);}return s;}};
  expect(cliHomeVerdict(await rule(mode),ws,"Read",{file_path:link},env)).toBe(false);
 });
}

test("readlink-first: stale listing flag falls back to regular folder; failing link refuses",()=>{
 const folder=dir(join(ws,"folder"));put(join(folder,"a"));const env=hostEnv();
 expect(traversal(folder,env,true)).toEqual(traversal(folder,env));
 const link=join(ws,"link");linkOrSkip(folder,link,true);
 expect(traversal(link,{...env,readlink:()=>{throw new Error("dummy EIO");}},true)).toBeNull();
});

test("metadata avoids a cross-session 10001-entry listing lockout, remains dynamic",async()=>{
 const project=dirname(dirname(ws)),parent=dirname(ws),native=hostEnv();const ordinary=put(join(cfg,"skills/x/SKILL.md"));
 let listings=0;const env={...native,readdir:(p:string)=>{if(p!==parent)return native.readdir(p);listings++;return(function*(){for(let i=0;i<10001;i++)yield{name:`S${i}`,isDir:true,isSymbolicLink:false};})();}};
 expect(()=>workspaceRoots([project],env)).toThrow(/more than 10000/);
 const before=listings;let live:string[]=[];
 const h=(await resolveCliHome("claudeCode",process.platform,{HOME:home}))!;
 const r={...await rule(),writableNow:()=>bothSpellings(serverWideRoots(join(root,"data"),h,[project],env,live),env)};
 expect(cliHomeVerdict(r,ws,"Read",{file_path:ordinary},env)).toBe(false);
 expect(listings).toBe(before);
 const relocated=dir(join(root,"relocated"));linkOrSkip(relocated,join(parent,"NEW"),true);linkOrSkip(relocated,join(cfg,"unknown"),true);
 live=[join(parent,"NEW")];expect(cliHomeVerdict(r,ws,"Read",{file_path:ordinary},env)).toBe("inventoryWritable");
 live=[];expect(cliHomeVerdict(r,ws,"Read",{file_path:ordinary},env)).toBe(false);
});

test("B1 external gitdir pointer retains its documented alias residual",async()=>{
 const meta=dir(join(root,"external-git")),config=put(join(meta,"config"),"[remote]\n url = DUMMY-GIT-16\n");
 put(join(cfg,"plugins/marketplaces/m/.git"),`gitdir: ${meta}\n`);
 const alias=join(cfg,"skills/git-copy");dir(dirname(alias));linkSync(config,alias);
 expect(cliHomeVerdict(await rule(),ws,"Read",{file_path:alias})).toBe(false);
 expect(readFileSync(alias,"utf8")).toContain("DUMMY-GIT-16");
});

for (const mode of [false, true]) test(`same-target workspace symlink rewrite stays usable (${mode})`, async () => {
 const r = await rule(mode), alias = join(root, "ws-alias"); linkOrSkip(ws, alias, true);
 const base = hostEnv(); let rewritten = false;
 const env = { ...base, realpath: (p: string) => {
  const result = base.realpath(p);
  if (p === alias && !rewritten) { rewritten = true; unlinkSync(alias); symlinkSync(ws, alias, process.platform === "win32" ? "junction" : undefined); }
  return result;
 } };
 expect(cliHomeVerdict(r, alias, "Read", { file_path: "plain" }, env)).toBe(false);
 expect(rewritten).toBe(true);
});
test("folder IDs and device keys are rebuilt per call, with no stale inode collision", async () => {
 const r = await rule(true), base = hostEnv(), mount = join(root, "mnt"); dir(mount); put(join(mount, "plain"));
 const cfgId = base.lstat(cfg); let collide = true;
 const env = { ...base, lstat: (p: string) => p === mount && collide ? cfgId : base.lstat(p) };
 expect(cliHomeVerdict(r, ws, "Read", { file_path: join(mount, "plain") }, env)).not.toBe(false);
 collide = false;
 expect(cliHomeVerdict(r, ws, "Read", { file_path: join(mount, "plain") }, env)).toBe(false);
 const id = base.fileId(cfg)!;
 expect(rebase(mount, new Map([[`different-device:${cfgId.ino}`, cfg]]), base)).toBe(mount);
 expect(id.key).toContain(":");
});

test("B1 agent-writable external gitdir metadata can be hardlinked within its own workspace",async()=>{
 const meta=dir(join(ws,"external-git")),config=put(join(meta,"config"),"[remote]\n url = DUMMY-GIT-16\n");
 put(join(cfg,"plugins/marketplaces/m/.git"),`gitdir: ${meta}\n`);
 const alias=join(ws,"git-copy");linkSync(config,alias);
 const env=hostEnv(),r={...await rule(),writableNow:()=>bothSpellings([ws],env)};
 expect(cliHomeVerdict(r,ws,"Read",{file_path:alias})).toBe(false);
 expect(readFileSync(alias,"utf8")).toContain("DUMMY-GIT-16");
});

test("fresh pass uses separate metadata; errors and answers do not persist across decisions",async()=>{
 const p=put(join(cfg,"skills/a")),base=hostEnv();let n=0;
 const env={...base,lstat:(q:string)=>{if(q===p)n++;return base.lstat(q);}};
 const r=await rule();
 expect(cliHomeVerdict(r,ws,"Read",{file_path:p},env)).toBe(false);
 expect(n).toBe(2);const first=n;
 expect(cliHomeVerdict(r,ws,"Read",{file_path:p},env)).toBe(false);
 expect(n-first).toBe(2);
 const wrapped=oneCheck(env);expect(withoutShared(wrapped)).toBe(env);
 expect(oneCheck(wrapped)).toBe(wrapped);
});
