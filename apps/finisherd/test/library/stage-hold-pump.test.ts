// The library-stage hold in the pump (8J Task 4 review, round 5, #877; `library/stage-hold.ts`):
// the library service over a real engine, as `stages.test.ts`. A stage stands for a plugin's
// (`StageSpec.plugin`); whether that plugin can send data out now is the pump's `egressOf`, and who
// reaches the library its `enablerReaches`, both set here as `handler-ctx.ts` sets them.
import { utimesSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { JobView } from "@finisher/contracts";
import { afterEach, describe, expect, test } from "vitest";
import { addLibrary, scanLibrary, setLibrary } from "../../src/library/admin.ts";
import type { StageSpec } from "../../src/library/api.ts";
import { exec } from "../../src/library/service.ts";
import { distinctPng, tree } from "./support/kinds.ts";
import { type LiveRig, closeLiveRigs, liveRig, liveRoots } from "./support/live.ts";
import { registerTestStageKind, testStage } from "./support/stages.ts";

afterEach(closeLiveRigs, 60_000);

const ACTOR = { kind: "local", id: "test" } as const;
const PERSON = { kind: "device", id: "d1" } as const;
const AGENT = { kind: "agent", id: "01S" } as const;
const NET = "@acme/net";
const WAIT = 60_000;

/** Waits on a condition (`expect.poll`), never on the clock. */
const eventually = async (f: () => Promise<boolean>): Promise<void> => {
  await expect.poll(f, { timeout: WAIT, interval: 50 }).toBe(true);
};

function write(root: string, names: ReadonlyArray<string>, at: number): void {
  tree(root, { "": names });
  for (const [i, n] of names.entries()) {
    writeFileSync(join(root, n), distinctPng(n));
    utimesSync(join(root, n), at + i, at + i);
  }
}

interface World {
  readonly rig: LiveRig;
  readonly root: string;
  readonly lib: string;
  /** Whether `NET` holds `net` now. */
  egress: boolean;
  /** Whether the person `device:d1` reaches the library now. */
  person: boolean;
}

/** A library whose stage `t.other` ran on `a.png`; `t.net` (a stage of `NET`) is registered, in no list yet. */
async function world(net: (base: StageSpec) => StageSpec = (b) => b): Promise<World> {
  const root = join(liveRoots(), "lib");
  write(root, ["a.png"], 1_700_000_000);
  const rig = await liveRig({ register: (k) => registerTestStageKind(k) });
  const w = { rig, root, lib: "", egress: false, person: true } as World;
  // A stage named only (not registered now) is resolved by its name, as `handler-ctx.ts` does through the analyzers.
  rig.svc.stages.egressOf = (spec) => (spec.plugin === NET || (spec.plugin === undefined && spec.name === "t.net")) && w.egress;
  rig.svc.stages.enablerReaches = (enabler: string) => enabler !== "device:d1" || w.person;
  rig.svc.registerStage(testStage("t.other"));
  const { library, job } = await addLibrary(rig.svc, { root }, ACTOR);
  const scanned = await rig.t.wait(job!.id, WAIT);
  expect(scanned.state, JSON.stringify(scanned.error)).toBe("succeeded");
  (w as { lib: string }).lib = library.id;
  await setLibrary(rig.svc, library.id, { stages: ["t.other"] }, ACTOR);
  await eventually(async () => (await exec(rig.catalogs.reader.stageRows(library.id, { stage: "t.other" }))).rows.some((r) => r.state === "done"));
  rig.svc.registerStage(net({ ...testStage("t.net"), plugin: NET }));
  return w;
}

const jobs = (w: World): JobView[] => w.rig.t.jobs.list({ kind: "test.stage", limit: 500 }).jobs;
const rows = (w: World) => exec(w.rig.catalogs.reader.stageRows(w.lib, { stage: "t.net" })).then((r) => r.rows);
const done = (w: World, n: number) => eventually(async () => (await rows(w)).filter((r) => r.state === "done").length >= n);
const warnings = (w: World) => w.rig.svc.view(w.rig.svc.registry.get(w.lib)!).warnings;
const held = (w: World) => warnings(w).filter((x) => x.code === "STAGE_HELD");
/** Runs a pump turn to its end (`StagePump.idle`): what it would launch, it has submitted by then. */
const settle = async (w: World) => {
  w.rig.svc.stages.kick(w.lib);
  await w.rig.svc.stages.idle();
};

describe("blocker 1: the enabler revoked between the pump's check and its submit", () => {
  test("revocation_between_check_and_submit_launches_nothing", { timeout: 120_000 }, async () => {
    let asked = 0;
    const w = await world((base) => ({
      ...base,
      // The submit's params are made after the turn's first check: the person is revoked meanwhile.
      params: async (files, ctx) => {
        asked++;
        w.person = false;
        return base.params(files, ctx);
      },
    }));
    w.egress = true;
    const before = jobs(w).length;
    await setLibrary(w.rig.svc, w.lib, { stages: ["t.other", "t.net"] }, PERSON);
    await eventually(async () => asked > 0);
    await settle(w);
    expect(jobs(w)).toHaveLength(before);
    expect((await rows(w)).filter((r) => r.state === "queued" || r.state === "done")).toEqual([]);
    expect(held(w)).toEqual([expect.objectContaining({ details: { stage: "t.net", reason: "needsPerson" } })]);
  });
});

describe("blocker 2: an agent-enabled stage whose plugin gains net later", () => {
  test("agent_enabled_stage_is_held_once_its_plugin_gains_net", { timeout: 120_000 }, async () => {
    const w = await world();
    await setLibrary(w.rig.svc, w.lib, { stages: ["t.other", "t.net"] }, AGENT);
    await done(w, 1);
    expect(held(w)).toEqual([]);
    // An update grants the plugin `net`: the stage the agent enabled is held, the next file waits.
    w.egress = true;
    const before = jobs(w).length;
    write(w.root, ["b.png"], 1_700_000_100);
    const scan = await scanLibrary(w.rig.svc, w.lib, { full: true });
    expect((await w.rig.t.wait(scan.id, WAIT)).state).toBe("succeeded");
    // `t.other` is not held and runs on `b.png` once fingerprinted; wait for it so its `test.stage`
    // submit does not race with `settle(w)`, then assert only that one job was submitted (none for `t.net`).
    await eventually(async () => (await exec(w.rig.catalogs.reader.stageRows(w.lib, { stage: "t.other" }))).rows.filter((r) => r.state === "done").length === 2);
    await settle(w);
    expect(jobs(w)).toHaveLength(before + 1);
    expect((await rows(w)).filter((r) => r.state === "done" || r.state === "queued")).toHaveLength(1);
    const [warning] = held(w);
    expect(warning).toMatchObject({ code: "STAGE_HELD", details: { stage: "t.net", reason: "needsPerson" } });
    expect(warning!.message).toContain("finisherd library set");
    // A person turns it on: it runs, and the hold is gone.
    await setLibrary(w.rig.svc, w.lib, { stages: ["t.other", "t.net"] }, PERSON);
    await done(w, 2);
    expect(held(w)).toEqual([]);
  });
});

describe("blocker 3: a legacy stage (libraries 0002 recorded {})", () => {
  test("legacy_egress_stage_is_held_not_run_as_the_creator", { timeout: 120_000 }, async () => {
    const w = await world();
    w.egress = true;
    w.person = false;
    await setLibrary(w.rig.svc, w.lib, { stages: ["t.other", "t.net"] }, PERSON);
    // As a row from before the upgrade: no enabler recorded. Its creator (`local:test`) reaches it.
    w.rig.control.db.prepare("UPDATE libraries SET stageEnablers = '{}' WHERE id = ?").run(w.lib);
    w.person = true;
    const before = jobs(w).length;
    await settle(w);
    expect(jobs(w)).toHaveLength(before);
    expect((await rows(w)).filter((r) => r.state === "done" || r.state === "queued")).toEqual([]);
    expect(held(w).map((x) => x.details)).toEqual([{ stage: "t.net", reason: "needsPerson" }]);
  });
});

describe("round 6: what the pump binds after preparation, and what the view shows", () => {
  test("reset_to_defaults_during_preparation_submits_nothing", { timeout: 120_000 }, async () => {
    let asked = 0;
    const w = await world((base) => ({
      ...base,
      // A plugin stage (it names its job), not a default one: an empty list does not run it.
      default: false,
      job: () => undefined as never,
      params: async (files, ctx) => {
        asked++;
        // A person switches the library to its default stages while the job's params are made.
        await setLibrary(w.rig.svc, w.lib, { stages: [] }, PERSON);
        return base.params(files, ctx);
      },
    }));
    w.egress = true;
    const before = jobs(w).length;
    await setLibrary(w.rig.svc, w.lib, { stages: ["t.other", "t.net"] }, PERSON);
    await eventually(async () => asked > 0);
    await settle(w);
    expect(w.rig.svc.registry.get(w.lib)?.stages).toEqual([]);
    expect(jobs(w)).toHaveLength(before);
    expect((await rows(w)).filter((r) => r.state === "queued" || r.state === "done")).toEqual([]);
  });

  test("reregistered_during_preparation_submits_nothing_and_spends_no_attempt", { timeout: 120_000 }, async () => {
    let asked = 0;
    const w = await world((base) => ({
      ...base,
      params: async (files, ctx) => {
        asked++;
        if (asked === 1) {
          // A plugin update while the job's params are made: same stage and recipe version, another
          // package (here: one that applies to nothing, so the new registration launches nothing either).
          await w.rig.svc.stages.unregister("t.net");
          w.rig.svc.registerStage({ ...base, plugin: NET, appliesTo: () => false });
        }
        return base.params(files, ctx);
      },
    }));
    const before = jobs(w).length;
    await setLibrary(w.rig.svc, w.lib, { stages: ["t.other", "t.net"] }, PERSON);
    await eventually(async () => asked > 0);
    await settle(w);
    expect(jobs(w)).toHaveLength(before);
    expect((await rows(w)).filter((r) => r.state === "failed" || r.state === "queued" || r.attempts > 0)).toEqual([]);
  });

  test("held_default_analyzer_waiting_for_a_model_is_warned", { timeout: 120_000 }, async () => {
    const w = await world();
    await w.rig.svc.stages.unregister("t.net");
    w.egress = true;
    // An analyzer's default stage, declared but not registered (its model is not ready).
    w.rig.svc.stages.declared = () => [{ name: "t.model", plugin: NET, appInstalled: false, default: true }];
    w.rig.svc.stages.egressOf = (spec) => spec.plugin === NET && w.egress;
    await setLibrary(w.rig.svc, w.lib, { stages: [] }, AGENT);
    expect(held(w).map((x) => x.details)).toEqual([{ stage: "t.model", reason: "needsPerson" }]);
    // A person's default list: not held.
    await setLibrary(w.rig.svc, w.lib, { stages: [] }, PERSON);
    expect(held(w)).toEqual([]);
  });

  test("held_warning_names_the_library_by_id_and_covers_a_configured_stage_not_registered", { timeout: 120_000 }, async () => {
    const w = await world();
    w.egress = true;
    await setLibrary(w.rig.svc, w.lib, { stages: ["t.other", "t.net"] }, AGENT);
    const [warning] = held(w);
    expect(warning!.message).toContain(`finisherd library set ${w.lib} `);
    // Its stage goes (a model it needs is not ready, its plugin is updating): it is still configured, and still held.
    await w.rig.svc.stages.unregister("t.net");
    expect(held(w).map((x) => x.details)).toEqual([{ stage: "t.net", reason: "needsPerson" }]);
  });
});

describe("regression: a person's egress stage", () => {
  test("new_library_records_its_creator_as_the_default_lists_enabler", { timeout: 120_000 }, async () => {
    const w = await world();
    const root = join(liveRoots(), "fresh");
    write(root, ["c.png"], 1_700_000_200);
    const { library } = await addLibrary(w.rig.svc, { root }, PERSON);
    expect(w.rig.svc.registry.get(library.id)?.stageEnablers).toEqual({ "": "device:d1" });
  });

  test("person_enabled_egress_stage_still_runs", { timeout: 120_000 }, async () => {
    const w = await world();
    w.egress = true;
    await setLibrary(w.rig.svc, w.lib, { stages: ["t.other", "t.net"] }, PERSON);
    await done(w, 1);
    expect(held(w)).toEqual([]);
  });
});
