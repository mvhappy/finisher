// A plugin job's own `job.submit` through the real worker-to-engine path (8J Task 4b review): the
// worker's call context reads the calling job from the store, whose public view drops `host`, so a
// child of a decided job once carried no decision and the admission refused it
// (`INTERNAL {reason: egressUnchecked}`), for an agent's job and an MCP client's alike. The engine
// now hands the job's stored host-only state to the call (`CallCtx.host`), never the process's.
// A hook job of an agent's or MCP client's event has no decision: its submit is decided without a
// person (`job-submit.ts` `hookDecision`): a plugin that cannot send data out, or one a person
// ticked "agents may call this plugin unasked", runs it; any other is refused, naming the tick.
import { writeFileSync } from "node:fs";
import { join } from "node:path";
import { type JobOwner, type JobView, SCOPES } from "@finisher/contracts";
import type { JobRights, Permission } from "@finisher/core-types";
import { Effect } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { egressHost, grantsDigest } from "../src/agent/egress-authorization.ts";
import { agentJobPolicy } from "../src/agent/job-policy.ts";
import { ANALYZE_KIND } from "../src/jobs/kinds/analyze.ts";
import { pluginRecordsOf } from "../src/plugins/agent-access.ts";
import { principalClass, sessionRoots } from "../src/plugins/host/keys.ts";
import { rightsFor } from "../src/plugins/host/rights.ts";
import { HOOK_KIND } from "../src/jobs/kinds/plugin.hook.ts";
import { AGENT, analysisRig, closeAnalysisRigs, P1 } from "./support/plugin-analysis-rig.ts";
import { GRANTS, ID, probeDir, VERSION, writes } from "./support/plugin-cold-rig.ts";

afterEach(async () => {
  await closeAnalysisRigs();
});

const MCP: JobOwner = { kind: "mcp", id: "01mcp00000000000000000000a" };
const SUBMIT: Permission[] = [...GRANTS, { perm: "jobs:submit" }];
const NET: Permission = { perm: "net", origins: ["https://api.example.org"] } as Permission;
const VIA = { plugin: `${ID}@${VERSION}` };

/** The analysis rig with the server's admission, the probe granted `grants`, its input `fp1` reachable. */
async function world(grants: ReadonlyArray<Permission> = SUBMIT) {
  const r = await analysisRig();
  r.cold.tables.setGrants(ID, VERSION, grants.map((g) => JSON.stringify(g)), "test", 1);
  r.cold.engine.admit(agentJobPolicy({ get: () => undefined }));
  // The server's wiring gives the submits the plugins' egress records (`wiring.ts`).
  const records = pluginRecordsOf(r.cold.tables);
  r.cold.host.serve({ ...r.deps, jobs: { ...r.deps.jobs!, records: (id) => records.of(id) } });
  r.world.assets[P1] = { main: { a6: { kind: "media", fingerprint: "fp1" } } };
  r.world.vetted.set(`${P1}\u0000a6`, "fp1");
  r.world.catalogue.add("fp1");
  return r;
}
type World = Awaited<ReturnType<typeof world>>;

/** `owner`'s rights over `grants`: an agent's carry its session's root branch, as the server builds them. */
function rightsOf(r: World, owner: JobOwner, grants: ReadonlyArray<Permission>): JobRights {
  const cls = principalClass(owner, sessionRoots(r.cold.control));
  return rightsFor({ invoker: { ...owner, scopes: [...SCOPES] as never, projects: "*" }, grants: [...grants], class: cls, ...(owner.kind === "agent" ? { sessionRoot: "main" } : {}), generation: r.cold.host.generations.of(cls) });
}

const analyses = (r: World, owner: JobOwner): JobView[] => r.cold.engine.list({ limit: 50 }).jobs.filter((j) => j.kind === ANALYZE_KIND && j.owner.kind === owner.kind && j.owner.id === owner.id);

describe("a decided job's own analysis inherits its decision", () => {
  for (const owner of [MCP, AGENT]) {
    test(`decided_parent_child_submit_runs (${owner.kind}): the child carries the parent's decision, is admitted and runs`, async () => {
      const r = await world();
      const decided = { plugin: ID, version: VERSION, grants: grantsDigest(SUBMIT), entry: "analyze:transcribe", basis: { kind: "none" as const } };
      const child = r.cold.run(writes(), { n: 5 });
      const parentRun = r.cold.run({ ...writes(), calls: [{ method: "job.submit", params: { kind: ANALYZE_KIND, params: child } }] }, { n: 4 });
      const parent = await Effect.runPromise(r.cold.engine.submit(owner, { kind: ANALYZE_KIND, params: parentRun, via: VIA, rights: rightsOf(r, owner, SUBMIT), project: P1, ...egressHost(decided) }));
      const done = await r.cold.wait(parent.id);
      expect(done.state, JSON.stringify(done.error)).toBe("succeeded");
      const children = analyses(r, owner).filter((j) => j.id !== parent.id);
      expect(children).toHaveLength(1);
      const made = await r.cold.wait(children[0]!.id);
      expect(made.state, JSON.stringify(made.error)).toBe("succeeded");
    });
  }

  test("an MCP client's analysis job without a decision is refused at admission (the backstop stands)", async () => {
    const r = await world();
    const refused = await Effect.runPromiseExit(r.cold.engine.submit(MCP, { kind: ANALYZE_KIND, params: r.cold.run(writes(), { n: 6 }), via: VIA, rights: r.cold.rightsOf(MCP, SUBMIT), project: P1 }));
    expect(JSON.stringify(refused)).toContain("egressUnchecked");
  });
});

describe("a hook job of an agent's or MCP client's event decides its submit without a person", () => {
  /** A hook job of `owner` whose handler `h` calls `job.submit` once; the handler's reply (each call's `{value}` or `{error}`). */
  async function hookSubmit(r: World, owner: JobOwner, grants: ReadonlyArray<Permission> = SUBMIT): Promise<Array<{ value?: unknown; error?: string; message?: string }>> {
    const dir = probeDir(r.cold.serverData);
    writeFileSync(join(dir, "kinds.json"), JSON.stringify([{ kind: "plugin.analyze", version: 1 }, { kind: "plugin.hook", version: 1 }]));
    writeFileSync(join(dir, "hooks.json"), JSON.stringify({ handlers: { h: { fullErrors: true, calls: [{ method: "job.submit", params: { kind: ANALYZE_KIND, params: r.cold.run(writes(), { n: 7 }) } }] } } }));
    const job = await Effect.runPromise(
      r.cold.engine.submit(owner, { kind: HOOK_KIND, params: { handler: "h", request: { event: "PostCommand", v: 1, payload: {} } }, via: VIA, rights: r.cold.rightsOf(owner, grants), project: P1, priority: "interactive", maxAttempts: 1 }),
    );
    const done = await r.cold.wait(job.id);
    expect(done.state, JSON.stringify(done.error)).toBe("succeeded");
    return JSON.parse((done.result as { text: string }).text) as Array<{ value?: unknown; error?: string; message?: string }>;
  }

  test("hook_child_of_plugin_without_egress_runs (mcp): decided with no egress, admitted, run", async () => {
    const r = await world();
    expect(await hookSubmit(r, MCP)).toEqual([{ value: "ok" }]);
    const children = analyses(r, MCP);
    expect(children).toHaveLength(1);
    expect((await r.cold.wait(children[0]!.id)).state).toBe("succeeded");
  });

  test("hook_child_of_net_plugin_refused_unless_ticked (mcp): refused naming the tick; ticked, it runs", async () => {
    const r = await world([...SUBMIT, NET]);
    // What the plugin's process receives (the call reply carries code, message and details): the message names the tick.
    const [refused] = await hookSubmit(r, MCP, [...SUBMIT, NET]);
    expect(refused).toMatchObject({ error: "PLUGIN_PERMISSION_DENIED" });
    expect(refused?.message).toContain(`finisherd plugin agents ${ID} allow`);
    expect(analyses(r, MCP)).toHaveLength(0);
    r.cold.tables.setAgentsUnasked(ID, true, 2);
    expect(await hookSubmit(r, MCP, [...SUBMIT, NET])).toEqual([{ value: "ok" }]);
  });

  test("a person's hook job keeps submitting as before", async () => {
    const r = await world([...SUBMIT, NET]);
    const person: JobOwner = { kind: "local", id: "local" };
    expect(await hookSubmit(r, person, [...SUBMIT, NET])).toEqual([{ value: "ok" }]);
  });
});
