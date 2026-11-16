// Review-only characterizations at db5d6921. Fake homes/dummy files only; no real CLI.
import { chmodSync, mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync, unlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { afterEach, beforeEach, expect, test } from "vitest";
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
 symlinkSync(backing,join(cfg,"unknown-folder"));
 const alias=join(root,"write-alias");if(shape==="linked-root")symlinkSync(writable,alias);
 const awaitRule=await rule();
 expect(()=>refuseWritableInventory(awaitRule,[shape==="linked-root"?alias:writable],"claudeCode")).toThrow();
});
for(const mode of [false,true]) for(const layout of ["plugins/marketplaces","plugins/cache"]) test.skipIf(process.platform!=="linux")(`GAP C late git link poisons shared inventory ${layout} ${mode}`,async()=>{
 const backing=dir(join(ws,"store"));dir(join(cfg,dirname(layout)));symlinkSync(backing,join(cfg,layout));
 const ordinary=put(join(cfg,"skills/ordinary")), r=await rule();
 expect(()=>refuseWritableInventory(r,[ws],"claudeCode")).not.toThrow();
 expect(inventory(ruleFor(r,mode),hostEnv()).walked.some(f=>f.real===backing)).toBe(false);
 expect(cliHomeVerdict(ruleFor(r,mode),ws,"Read",{file_path:ordinary})).toBe(false);
 const clone=dir(join(backing,layout.endsWith("cache")?"m/p/1":"m"));symlinkSync("/proc/self/fd/222",join(clone,".git"));
 expect(cliHomeVerdict(ruleFor(r,mode),ws,"Read",{file_path:ordinary})).toBe("incomplete");
 const other=dir(join(root,"other-workspace"));
 expect(cliHomeVerdict(ruleFor(r,mode),other,"Read",{file_path:ordinary})).toBe("incomplete");
 unlinkSync(join(clone,".git"));expect(cliHomeVerdict(ruleFor(r,mode),ws,"Read",{file_path:ordinary})).toBe(false);
});
for(const layout of ["plugins/marketplaces","plugins/cache"]) test(`GAP C later session startup refusal ${layout}`,async()=>{
 const shared=dir(join(root,"shared"));dir(join(cfg,dirname(layout)));symlinkSync(shared,join(cfg,layout));const r=await rule();
 expect(()=>refuseWritableInventory(r,[ws,shared],"claudeCode")).not.toThrow();
 const git=dir(join(shared,layout.endsWith("cache")?"m/p/1/.git":"m/.git"));put(join(git,"config"));
 expect(()=>refuseWritableInventory(r,[dir(join(root,"other")),shared],"claudeCode")).toThrow(/session is not started/);
 rmSync(git,{recursive:true});expect(()=>refuseWritableInventory(r,[ws,shared],"claudeCode")).not.toThrow();
});
test.skipIf(process.platform!=="linux")("GAP C absent walked target becomes folder after startup",async()=>{
 const late=join(ws,"later");symlinkSync(late,join(cfg,"unknown-folder"));const r=await rule();
 expect(()=>refuseWritableInventory(r,[ws],"claudeCode")).not.toThrow();
 dir(late);symlinkSync("/proc/self/fd/222",join(late,"plant"));
 const ordinary=put(join(cfg,"skills/ordinary"));
 expect(cliHomeVerdict(ruleFor(r,false),ws,"Read",{file_path:ordinary})).toBe("incomplete");
 expect(()=>refuseWritableInventory(r,[ws],"claudeCode")).toThrow();
});
test("held read-only-now folder is refused before later chmod",async()=>{
 const backing=dir(join(ws,"store"));symlinkSync(backing,join(cfg,"unknown-folder"));chmodSync(backing,0o500);
 const awaitRule=await rule();
 try{expect(()=>refuseWritableInventory(awaitRule,[ws],"claudeCode")).toThrow();}finally{chmodSync(backing,0o700);}
});
for(const platform of ["darwin","win32"] as const)test(`held case folded comparison ${platform}`,async()=>{
 const backing=dir(join(ws,"Store"));symlinkSync(backing,join(cfg,"unknown-folder"));const r=await rule();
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
 symlinkSync(writable,join(cfg,"unknown-folder"));const later=await open();
 expect(Exit.isFailure(later)).toBe(true);expect(JSON.stringify(later)).toContain("inventoryWritable");
});
test("GAP C real sandbox-open accepts writable git discovery then refuses a later session",async()=>{
 const {open,project,Exit}=await sessionFixture(), shared=dir(join(project,"workspace","shared"));
 dir(join(cfg,"plugins"));symlinkSync(shared,join(cfg,"plugins","marketplaces"));
 expect(Exit.isSuccess(await open())).toBe(true);
 const git=dir(join(shared,"m/.git"));put(join(git,"config"));
 const later=await open("01S0000000000000000000000E");expect(Exit.isFailure(later)).toBe(true);
 expect(JSON.stringify(later)).toContain("inventoryWritable");
 rmSync(git,{recursive:true});expect(Exit.isSuccess(await open("01S0000000000000000000000E"))).toBe(true);
});

for(const mode of [false,true])for(const candidate of ["plugins","plugins/marketplaces","plugins/marketplaces/m","plugins/cache","plugins/cache/m","plugins/cache/m/p","plugins/cache/m/p/1"])test.skipIf(process.platform!=="linux")(`held per-process discovery candidate ${candidate} ${mode}`,async()=>{
 const source=join(cfg,candidate);dir(dirname(source));symlinkSync("/proc/self/fd/222",source);
 const ordinary=put(join(cfg,"skills/ordinary")),r=ruleFor(await rule(),mode);
 expect(inventory(r,hostEnv()).incomplete.length).toBeGreaterThan(0);
 expect(cliHomeVerdict(r,ws,"Read",{file_path:ordinary})).toBe("incomplete");
});

for(const mode of [false,true])test.skipIf(process.platform!=="linux")(`GAP C fixed credential file target can be replaced in writable parent ${mode}`,async()=>{
 const token=put(join(ws,"dummy-token"));symlinkSync(token,join(cfg,".credentials.json"));
 const ordinary=put(join(cfg,"skills/ordinary")),r=await rule();
 expect(()=>refuseWritableInventory(r,[ws],"claudeCode")).not.toThrow();
 expect(cliHomeVerdict(ruleFor(r,mode),ws,"Read",{file_path:ordinary})).toBe(false);
 unlinkSync(token);symlinkSync("/proc/self/fd/222",token);
 expect(cliHomeVerdict(ruleFor(r,mode),ws,"Read",{file_path:ordinary})).toBe("incomplete");
});
