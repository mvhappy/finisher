// The codex-o probing re-check 7D codexo-13 (at db5d6921, `home/review-7d-guard-codexo-13`): its GAP
// characterisations are now must-refuse regressions; fake homes and dummy files only. The overlap
// rule holds for every potential inventory source — git-discovery listings, missing folder targets
// and fixed credential files included, by every place their walk passes — at session start and at
// every check (`inventoryWritable`, naming the folder, before any `incomplete`).
import { chmodSync, mkdirSync, mkdtempSync, realpathSync, rmSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
import { linkOrSkip } from "./support/link-or-skip.ts";
import { resolveCliHome } from "../src/agent/cli-home-core.ts";
import { cliHomeRule, ruleFor } from "../src/agent/cli-home-rule.ts";
import { cliHomeVerdict, hostEnv } from "../src/agent/cli-paths.ts";
import { inventory } from "../src/agent/cli-inventory.ts";
import { refuseWritableInventory } from "../src/agent/cli-overlap.ts";
let root:string, home:string, cfg:string, ws:string;
const dir=(p:string)=>{mkdirSync(p,{recursive:true});return p;};
const put=(p:string)=>{dir(dirname(p));writeFileSync(p,"DUMMY-13");return p;};
beforeEach(()=>{root=realpathSync.native(mkdtempSync(join(tmpdir(),"fin-review13-")));home=dir(join(root,"home"));cfg=dir(join(home,".claude"));ws=dir(join(root,"workspace"));});
afterEach(()=>rmSync(root,{recursive:true,force:true}));
async function rule(){return cliHomeRule((await resolveCliHome("claudeCode",process.platform,{HOME:home,USERPROFILE:home}))!,ws,process.platform);}
for(const name of ["workspace","shared","tmp","provider","memory"]) for(const shape of ["inside","ancestor","linked-root"]) test(`held overlap ${name} ${shape}`,async()=>{
 const writable=dir(join(ws,name)), backing=shape==="ancestor"?ws:dir(join(writable,"store"));
 linkOrSkip(backing, join(cfg,"unknown-folder"), true);
 const alias=join(root,"write-alias");if(shape==="linked-root")linkOrSkip(writable, alias, true);
 const awaitRule=await rule();
 expect(()=>refuseWritableInventory(awaitRule,[shape==="linked-root"?alias:writable],"claudeCode")).toThrow();
});
for(const mode of [false,true]) for(const layout of ["plugins/marketplaces","plugins/cache"]) test.skipIf(process.platform!=="linux")(`S1 a git-discovery listing in a writable root is refused at start and at every check, not poisoned (${layout} ${mode})`,async()=>{
 const backing=dir(join(ws,"store"));dir(join(cfg,dirname(layout)));linkOrSkip(backing, join(cfg,layout), true);
 const ordinary=put(join(cfg,"skills/ordinary")), r=await rule();
 expect(()=>refuseWritableInventory(r,[ws],"claudeCode")).toThrow(/session is not started/);
 // At every check, with the session's own writable roots: refused by name, before any `incomplete`.
 const own={...r,writable:[ws]};
 expect(cliHomeVerdict(ruleFor(own,mode),ws,"Read",{file_path:ordinary})).toBe("inventoryWritable");
 const clone=dir(join(backing,layout.endsWith("cache")?"m/p/1":"m"));linkOrSkip("/proc/self/fd/222", join(clone,".git"));
 expect(cliHomeVerdict(ruleFor(own,mode),ws,"Read",{file_path:ordinary})).toBe("inventoryWritable");
 unlinkSync(join(clone,".git"));
});
for(const layout of ["plugins/marketplaces","plugins/cache"]) test(`S1 a git-discovery listing in a shared writable root refuses every session alike, whatever the agent does in it (${layout})`,async()=>{
 const shared=dir(join(root,"shared"));dir(join(cfg,dirname(layout)));linkOrSkip(shared, join(cfg,layout), true);const r=await rule();
 // Refused from the start, before any `.git` exists: no agent can toggle it by adding or removing one.
 expect(()=>refuseWritableInventory(r,[ws,shared],"claudeCode")).toThrow(/session is not started/);
 const git=dir(join(shared,layout.endsWith("cache")?"m/p/1/.git":"m/.git"));put(join(git,"config"));
 expect(()=>refuseWritableInventory(r,[dir(join(root,"other")),shared],"claudeCode")).toThrow(/session is not started/);
 rmSync(git,{recursive:true});expect(()=>refuseWritableInventory(r,[ws,shared],"claudeCode")).toThrow(/session is not started/);
});
test.skipIf(process.platform!=="linux")("S2 a missing walked target in a writable root is refused at start (its prospective place) and at every check",async()=>{
 const late=join(ws,"later");linkOrSkip(late, join(cfg,"unknown-folder"), true);const r=await rule();
 expect(()=>refuseWritableInventory(r,[ws],"claudeCode")).toThrow(/unknown-folder/);
 dir(late);linkOrSkip("/proc/self/fd/222", join(late,"plant"));
 const ordinary=put(join(cfg,"skills/ordinary"));
 expect(cliHomeVerdict(ruleFor({...r,writable:[ws]},false),ws,"Read",{file_path:ordinary})).toBe("inventoryWritable");
});
test("held read-only-now folder is refused before later chmod",async()=>{
 const backing=dir(join(ws,"store"));linkOrSkip(backing, join(cfg,"unknown-folder"), true);chmodSync(backing,0o500);
 const awaitRule=await rule();
 try{expect(()=>refuseWritableInventory(awaitRule,[ws],"claudeCode")).toThrow();}finally{chmodSync(backing,0o700);}
});
for(const platform of ["darwin","win32"] as const)test(`held case folded comparison ${platform}`,async()=>{
 const backing=dir(join(ws,"Store"));linkOrSkip(backing, join(cfg,"unknown-folder"), true);const r=await rule();
 expect(()=>refuseWritableInventory(r,[backing.toUpperCase()],"claudeCode",{...hostEnv(),platform})).toThrow();
});

// Actual sandbox-open wiring with the prebuilt native binding; no spawn and no CLI run.
async function sessionFixture() {
 const { Effect, Exit, Scope }=await import("effect");
 const { sandboxStatus }=await import("@finisher/fin-node");
 const { openSessionSandbox }=await import("../src/agent/sandbox.ts");
 const project=dir(join(root,"project")), data=dir(join(root,"data"));
 const deps={serverData:data,projectDirOf:()=>project,finPath:process.execPath,localEndpoint:join(root,"fin.sock"),
  status:()=>({...sandboxStatus(),agent:{kind:"disabled" as const,reason:"profileNotReady" as const}}),
  platform:process.platform,parent:{HOME:home,USERPROFILE:home}};
 async function open(id="01S0000000000000000000000D"){
  const scope=await Effect.runPromise(Scope.make());
  try{return await Effect.runPromiseExit(Scope.provide(scope)(openSessionSandbox({id,projectId:"P1",harness:"claudeCode",mode:"draft"} as any,"claudeCode",deps)));}
  finally{await Effect.runPromise(Scope.close(scope,Exit.void));}
 }
 return {open,project,data,Exit};
}
for(const name of ["workspace","shared","tmp","provider","memory"])test(`held session-open writable root wiring ${name}`,async()=>{
 const {open,project,data,Exit}=await sessionFixture(), first=await open();expect(Exit.isSuccess(first)).toBe(true);
 if(Exit.isFailure(first))return;
 const box=first.value, base=join(data,"agents","01S0000000000000000000000D");
 const writable=dir(name==="workspace"?box.workspace:name==="shared"?join(project,"workspace","shared"):name==="memory"?box.cliHome!.write[0]!:join(base,name));
 linkOrSkip(writable, join(cfg,"unknown-folder"), true);const later=await open();
 expect(Exit.isFailure(later)).toBe(true);expect(JSON.stringify(later)).toContain("inventoryWritable");
});
test("S1 a real sandbox open refuses a writable git-discovery layout from the first session on",async()=>{
 const {open,project,Exit}=await sessionFixture(), shared=dir(join(project,"workspace","shared"));
 dir(join(cfg,"plugins"));linkOrSkip(shared, join(cfg,"plugins","marketplaces"), true);
 const first=await open();expect(Exit.isFailure(first)).toBe(true);expect(JSON.stringify(first)).toContain("inventoryWritable");
 const git=dir(join(shared,"m/.git"));put(join(git,"config"));
 expect(Exit.isFailure(await open("01S0000000000000000000000E"))).toBe(true);
 rmSync(git,{recursive:true});expect(Exit.isFailure(await open("01S0000000000000000000000E"))).toBe(true);
});

for(const mode of [false,true])for(const candidate of ["plugins","plugins/marketplaces","plugins/marketplaces/m","plugins/cache","plugins/cache/m","plugins/cache/m/p","plugins/cache/m/p/1"])test.skipIf(process.platform!=="linux")(`held per-process discovery candidate ${candidate} ${mode}`,async()=>{
 const source=join(cfg,candidate);dir(dirname(source));linkOrSkip("/proc/self/fd/222", source);
 const ordinary=put(join(cfg,"skills/ordinary")),r=ruleFor(await rule(),mode);
 expect(inventory(r,hostEnv()).incomplete.length).toBeGreaterThan(0);
 expect(cliHomeVerdict(r,ws,"Read",{file_path:ordinary})).toBe("incomplete");
});

for(const mode of [false,true])test.skipIf(process.platform!=="linux")(`S2 a fixed credential file whose target lies in a writable root is refused at start and at every check (${mode})`,async()=>{
 const token=put(join(ws,"dummy-token"));linkOrSkip(token, join(cfg,".credentials.json"));
 const ordinary=put(join(cfg,"skills/ordinary")),r=await rule();
 expect(()=>refuseWritableInventory(r,[ws],"claudeCode")).toThrow(/credentials\.json/);
 unlinkSync(token);linkOrSkip("/proc/self/fd/222", token);
 expect(cliHomeVerdict(ruleFor({...r,writable:[ws]},mode),ws,"Read",{file_path:ordinary})).toBe("inventoryWritable");
});

// Cross-session: a CLI home path that resolves into ANY Finisher session's workspace is a server-wide
// unsafe configuration (any `<project>/workspace/…` holding `finisher.project.json` above it), so one
// session's agent cannot make another session refuse or deny by what it does in its own workspace.
test("cross-session: a home folder in another session's workspace refuses this session too, and agent.providers names it", async () => {
  const project = dir(join(root, "proj")); put(join(project, "finisher.project.json"));
  const other = dir(join(project, "workspace", "S-OTHER", "store"));
  linkOrSkip(other, join(cfg, "unknown-folder"), true);
  const r = await rule();
  // This session's own writable roots do not hold it; the structural rule still refuses it.
  expect(() => refuseWritableInventory(r, [ws], "claudeCode")).toThrow(/unknown-folder/);
  const { serverWideOverlap } = await import("../src/agent/cli-overlap.ts");
  expect(serverWideOverlap(r, [])?.folder).toBe(join(cfg, "unknown-folder"));
  // An ordinary home is no problem.
  rmSync(join(cfg, "unknown-folder"));
  expect(serverWideOverlap(await rule(), [])).toBeUndefined();
});
