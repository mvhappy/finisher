// The library-stage hold (8J Task 4 review, round 5, #877; plugins-first-class §6.3 M5): a stage
// job whose plugin holds `net` or `secrets` now (and is not one the app installs) runs only while
// its recorded enabler is a person who still reaches the library, checked by one function
// (`library/stage-hold.ts` `stageHold`) at submission, at dispatch and at every retry. These are
// its pure parts and the dispatch check; `stage-hold-pump.test.ts` runs the pump.
import type { JobView } from "@finisher/contracts";
import { describe, expect, test } from "vitest";
import type { PluginRecord } from "../../src/agent/rules-plugin-holds.ts";
import { enablersAfter, recordedEnablerOf } from "../../src/library/stage-enablers.ts";
import { egressNow, stageHold } from "../../src/library/stage-hold.ts";
import { itemFates } from "../../src/library/stage-outcome.ts";
import { jobRow } from "../../src/plugins/host/program.ts";
import type { InstalledFull } from "../../src/plugins/tables.ts";

const NET = "@acme/net";
const STAGE = "analyze:acme.net:t";
const record = (perms: readonly string[]): PluginRecord => ({ version: "1.0.0", perms, unasked: false, grants: "g", egress: [] });
const row = { id: NET, version: "1.0.0", source: "registry", kind: "code", enabled: true, state: "active", autoUpdate: false, installedBy: "console:console", installedAt: 0, treeHash: "t", dir: "store/@acme/net/1.0.0-t" } as InstalledFull;
/** A queued `plugin.analyze` job of a library stage, as the pump submits it (`host.stage`: its provenance). */
const stageJob = (enabler?: string): JobView =>
  ({ id: "01JOB", kind: "plugin.analyze", owner: { kind: "system", id: "library" }, params: { analyzer: "t" }, via: { plugin: `${NET}@1.0.0` }, host: { stage: { library: "L", stage: STAGE, ...(enabler === undefined ? {} : { enabler }) } } }) as unknown as JobView;

describe("the invariant (one function)", () => {
  test("an egress stage runs only while a person who reaches the library enabled it", () => {
    let live = true;
    const reach = (e: string, lib: string) => lib === "L" && (e !== "device:d1" || live);
    const held = (enabler: string | undefined, egress = true) => stageHold({ egress, library: "L", enabler }, reach);
    expect(held("device:d1")).toBeUndefined();
    expect(held("console:console")).toBeUndefined();
    // An agent's, an MCP client's, a plugin's or the system's enabling never runs an egress stage.
    for (const e of ["agent:01S", "mcp:01M", "plugin:@x/y", "system"]) expect(held(e), e).toBe("needsPerson");
    // Unknown (a legacy row, b3): held.
    expect(held(undefined)).toBe("needsPerson");
    // The person no longer reaches the library: held.
    live = false;
    expect(held("device:d1")).toBe("needsPerson");
    // No egress: the invariant says nothing (the enabler's reach is the pump's own check).
    expect(held("agent:01S", false)).toBeUndefined();
    expect(held(undefined, false)).toBeUndefined();
    // No reach bound yet: fails closed.
    expect(stageHold({ egress: true, library: "L", enabler: "device:d1" }, undefined)).toBe("needsPerson");
  });

  test("egress is the plugin's grants now: net or secrets, an unreadable record too, never an app-installed plugin", () => {
    expect(egressNow(record(["net"]), false)).toBe(true);
    expect(egressNow(record(["secrets"]), false)).toBe(true);
    expect(egressNow(record(["fs"]), false)).toBe(false);
    expect(egressNow(undefined, false)).toBe(true);
    expect(egressNow(record(["net"]), true)).toBe(false);
  });
});

describe("blocker 3: a legacy stage (libraries 0002 recorded {})", () => {
  test("legacy_stage_has_no_recorded_enabler_and_is_held", () => {
    const legacy = { stages: [STAGE], stageEnablers: {}, createdBy: "console:console" };
    // Not the library's creator: nobody recorded who enabled it.
    expect(recordedEnablerOf(legacy, { name: STAGE, job: {} })).toBeUndefined();
    expect(stageHold({ egress: true, library: "L", enabler: recordedEnablerOf(legacy, { name: STAGE, job: {} }) }, () => true)).toBe("needsPerson");
    // The default list of a legacy row too; an app-installed plugin's default stage is the system's.
    const defaults = { stages: [], stageEnablers: {}, createdBy: "console:console" };
    expect(recordedEnablerOf(defaults, { name: STAGE, job: {} })).toBeUndefined();
    expect(recordedEnablerOf(defaults, { name: STAGE, job: {}, appInstalled: true })).toBe("system");
  });

  test("a person's list makes the person the enabler of every stage in it (the hold's fix); an agent's keeps the kept ones", () => {
    const byAgent = enablersAfter({ stages: [] }, [STAGE], "agent:01S");
    expect(byAgent).toEqual({ [STAGE]: "agent:01S" });
    expect(enablersAfter({ stages: [STAGE], stageEnablers: byAgent }, [STAGE, "s.b"], "device:d1")).toEqual({ [STAGE]: "device:d1", "s.b": "device:d1" });
    expect(enablersAfter({ stages: [STAGE], stageEnablers: { [STAGE]: "device:d1" } }, [STAGE, "s.b"], "agent:01S")).toEqual({ [STAGE]: "device:d1", "s.b": "agent:01S" });
    // A legacy stage kept by a person's list is now recorded.
    expect(enablersAfter({ stages: [STAGE], stageEnablers: {} }, [STAGE], "console:console")).toEqual({ [STAGE]: "console:console" });
  });
});

describe("blocker 1: a queued stage job after its enabler is revoked", () => {
  test("queued_stage_job_after_revocation_is_held_at_dispatch_and_every_retry", () => {
    let live = true;
    const reach = (e: string, lib: string) => e === "device:d1" && lib === "L" && live;
    const dispatch = (job: JobView, perms: readonly string[] = ["net"]) => jobRow(() => row, job, undefined, () => record(perms), () => reach);
    const job = stageJob("device:d1");
    expect(dispatch(job)).toHaveProperty("row");
    live = false;
    // The family's `usable` (warm) and `program` (cold, each attempt) both ask `jobRow`.
    for (let attempt = 0; attempt < 2; attempt++) {
      expect(dispatch(job)).toMatchObject({ error: { code: "STAGE_HELD", details: { stage: STAGE, reason: "needsPerson" } } });
    }
    // Blocker 2 at dispatch: an agent-enabled stage's job, its plugin's grants gaining net since.
    const agents = stageJob("agent:01S");
    expect(dispatch(agents, ["fs"])).toHaveProperty("row");
    expect(dispatch(agents, ["fs", "net"])).toMatchObject({ error: { code: "STAGE_HELD" } });
    // Blocker 3 at dispatch: a job with no recorded enabler, and a pump's job queued before jobs carried provenance.
    expect(dispatch(stageJob(), ["secrets"])).toMatchObject({ error: { code: "STAGE_HELD" } });
    const { host: _h, ...old } = stageJob("device:d1") as JobView & { host?: unknown };
    expect(dispatch({ ...old, library: "L" } as JobView)).toMatchObject({ error: { code: "STAGE_HELD" } });
    expect(dispatch({ ...old, library: "L" } as JobView, ["fs"])).toHaveProperty("row");
  });

  test("a held job costs its rows no attempt: they go back to pending", () => {
    const fates = itemFates({ state: "failed", error: { code: "STAGE_HELD", message: "held", details: { stage: STAGE, reason: "needsPerson" } } }, ["fp1"], false);
    expect(fates.get("fp1")).toEqual({ fate: "pending", code: "STAGE_HELD" });
  });
});
