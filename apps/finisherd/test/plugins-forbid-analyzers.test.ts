// A forbidden plugin's analyzer runs from no path (8I Task 11c review B2): a plugin's own
// `job.submit` of its analyzer asks the offer of the calling job's project (`managed`'s
// `forbid.plugins`, `forbid.kinds: analyzers`), never the manifest alone. The library stage's
// half is in `analysis-stage.test.ts` (it needs the real pump).
import type { FinError, JobOwner, JobView } from "@finisher/contracts";
import type { JobRights } from "@finisher/core-types";
import { Effect, Exit } from "effect";
import { afterEach, describe, expect, test } from "vitest";
import { analyzerRefusal, awaitAnalyzerOffer, setAnalyzerOffer } from "../src/analysis/choose.ts";
import { kindRefused } from "../src/customise/offered.ts";
import { ANALYZE_KIND } from "../src/jobs/kinds/analyze.ts";
import { type JobSubmitDeps, makeJobSubmits } from "../src/plugins/host/job-submit.ts";

const P = "01P00000000000000000000001";
const VIA = "@acme/speech@1.0.0";
const owner = { kind: "user", id: "u1" } as unknown as JobOwner;
const job = { id: "j1", kind: "plugin.command", priority: "normal", project: P, via: { plugin: VIA } } as unknown as JobView;
const rights = { class: "c", scopes: [], projects: [P], libraries: [], grants: [], principal: { kind: "user", id: "u1" } } as unknown as JobRights;
const submitted: unknown[] = [];
const deps = (over: Partial<JobSubmitDeps> = {}): JobSubmitDeps => ({
  submit: (_o, spec) => Effect.sync(() => (submitted.push(spec), { id: `n${submitted.length}` } as unknown as JobView)),
  analyzersOf: () => [{ id: "speech", artifact: "transcript" } as never],
  generation: () => 1,
  ...over,
});
const act = (d: JobSubmitDeps) => Effect.runPromiseExit(makeJobSubmits().act(d, job, owner, rights, { kind: ANALYZE_KIND, params: { analyzer: "speech" } }, () => Effect.succeed(true)));
const failure = (exit: Exit.Exit<unknown, FinError>): FinError => {
  if (Exit.isSuccess(exit)) throw new Error("expected a refusal");
  return (exit.cause.reasons.find((r) => r._tag === "Fail") as unknown as { error: FinError }).error;
};

let undo: (() => void) | undefined;
afterEach(() => {
  undo?.();
  undo = undefined;
  submitted.length = 0;
});

describe("job.submit of a plugin's own analyzer", () => {
  test("forbidden_analyzers_kind_refuses_a_plugin_submit: the installed offer, for the job's project", async () => {
    const asked: Array<string | undefined> = [];
    undo = setAnalyzerOffer((projectId) => Effect.sync(() => (asked.push(projectId), (id: string) => kindRefused(projectId, id, "analyzers"))));
    const why = failure(await act(deps()));
    expect([why.code, why.details]).toEqual(["PLUGIN_NOT_ENABLED_FOR_PROJECT", { plugin: "@acme/speech", projectId: P, by: "managed", kind: "analyzers" }]);
    expect(asked).toEqual([P]);
    expect(submitted).toEqual([]);
  });

  test("a forbidden plugin (forbid.plugins) is refused; an offered one is submitted", async () => {
    const forbidden = new Set(["@acme/speech"]);
    const refused = (projectId: string | undefined) => Effect.succeed((id: string) => (forbidden.has(id) ? kindRefused(projectId, id, "analyzers") : undefined));
    expect(failure(await act(deps({ refused }))).code).toBe("PLUGIN_NOT_ENABLED_FOR_PROJECT");
    forbidden.clear();
    expect(Exit.isSuccess(await act(deps({ refused })))).toBe(true);
    expect(submitted).toHaveLength(1);
  });

  test("forbidden_at_start: an announced offer is waited for, never skipped (8I Task 11c review B2)", async () => {
    // `server.ts` announces the offer before the stages start and installs it after: meanwhile a
    // submit (and the stage's sync, a queued analysis's prepare: the same `analyzerRefusal`) waits.
    awaitAnalyzerOffer();
    let settled = false;
    const pending = act(deps()).then((exit) => ((settled = true), exit));
    const stage = Effect.runPromise(analyzerRefusal(undefined));
    // wall-clock: the point is that nothing settles while the offer is not installed.
    await new Promise((r) => setTimeout(r, 20));
    expect(settled).toBe(false);
    expect(submitted).toEqual([]);
    undo = setAnalyzerOffer((projectId) => Effect.succeed((id: string) => kindRefused(projectId, id, "analyzers")));
    expect(failure(await pending).details).toMatchObject({ plugin: "@acme/speech", by: "managed", kind: "analyzers" });
    expect((await stage)("@acme/speech")?.code).toBe("PLUGIN_NOT_ENABLED_FOR_PROJECT");
    expect(submitted).toEqual([]);
  });

  test("an aborted start fails the waiters, and a later announce is its own (8I review S5)", async () => {
    const abort = awaitAnalyzerOffer();
    const waiting = Effect.runPromiseExit(analyzerRefusal(undefined));
    abort();
    const exit = await waiting;
    expect(Exit.isFailure(exit) && failure(exit).code).toBe("SERVER_SHUTTING_DOWN");
    // The aborted latch is gone: a later server's announce waits for its own offer.
    const later = awaitAnalyzerOffer();
    const next = Effect.runPromise(analyzerRefusal(P));
    undo = setAnalyzerOffer(() => Effect.succeed(() => undefined));
    expect((await next)("@acme/speech")).toBeUndefined();
    later();
  });

  test("a closed server's offer is uninstalled: the next server announces and waits for its own (8I review)", async () => {
    // The first server installs its offer and closes (`Customise.close`, from `server.ts`).
    const first = awaitAnalyzerOffer();
    const closeFirst = setAnalyzerOffer((projectId) => Effect.succeed((id: string) => kindRefused(projectId, id, "analyzers")));
    first();
    closeFirst();
    // The next one's announce is a latch again: a check waits for its offer, not the first's.
    const second = awaitAnalyzerOffer();
    let answered = false;
    const next = Effect.runPromise(Effect.tap(analyzerRefusal(P), () => Effect.sync(() => void (answered = true))));
    await Promise.resolve();
    expect(answered).toBe(false);
    undo = setAnalyzerOffer(() => Effect.succeed(() => undefined));
    expect((await next)("@acme/speech")).toBeUndefined();
    second();
  });

  test("an offer that cannot be read refuses the submit with its own error", async () => {
    const refused = () => Effect.fail({ code: "CUSTOMISE_UNREADABLE" } as unknown as FinError);
    expect(failure(await act(deps({ refused }))).code).toBe("CUSTOMISE_UNREADABLE");
    expect(submitted).toEqual([]);
  });
});
