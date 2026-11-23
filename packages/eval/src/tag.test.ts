// A project's device tag in a task (spec 4 §4.9.7 question 11): the substitution, the leftover
// check, the replay's retag, and the tag learnt from a dry run against a real `finisherd`.
import { existsSync, mkdtempSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterAll, describe, expect, it } from "vitest";
import { FIN, FORMAT } from "./drive.fixtures.ts";
import type { EvalTask } from "./generated/eval-types.ts";
import { type EvalServer, localCall, startServer, stopServer } from "./server.ts";
import { makeProject, runFin, snapshotIds } from "./setup.ts";
import { learnTagOn, TagTaskError, leftoverTag, resolveTask, retag, tagOf, tagProblem, usesTag, withTag } from "./tag.ts";

const TAGGED: EvalTask = {
  ...FORMAT,
  id: "tiny-tagged",
  brief: "Rename track t3_<tag> to Voice.",
  setup: [["track", "add", "--kind", "audio"], ["track", "set", "t3_<tag>", "name", "Music"]],
  checks: [{ id: "none", required: true, pred: { type: "itemCount", kind: "clip", track: "t3_<tag>", op: "eq", n: 0 } }],
  oracle: [["track", "set", "t3_<tag>", "name", "Voice"], ["clip", "insert", "--at", "after:c1_<tag>"]],
};

describe("the substitution", () => {
  it("replaces <tag> in every string of setup, oracle, checks and brief; genesis ids stay bare", () => {
    expect(usesTag(TAGGED)).toBe(true);
    expect(usesTag(FORMAT)).toBe(false);
    const r = resolveTask(TAGGED, "k7q2");
    expect(r.setup).toEqual([["track", "add", "--kind", "audio"], ["track", "set", "t3_k7q2", "name", "Music"]]);
    expect(r.oracle[1]).toEqual(["clip", "insert", "--at", "after:c1_k7q2"]);
    expect(r.checks[0]!.pred).toMatchObject({ track: "t3_k7q2" });
    expect(r.brief).toBe("Rename track t3_k7q2 to Voice.");
    expect(JSON.stringify(r)).not.toContain("<tag>");
    // The task itself is untouched.
    expect(TAGGED.setup[1]![2]).toBe("t3_<tag>");
    expect(withTag(FORMAT, "k7q2")).toEqual(FORMAT);
  });

  it("a <tag> the substitution cannot reach is a task error, not infra", () => {
    const bad = { ...TAGGED, checks: [{ id: "x", required: true, pred: { type: "noOverflow", "t3_<tag>": 1 } }] } as unknown as EvalTask;
    expect(leftoverTag(withTag(bad, "k7q2"))).toBe("$.checks[0].pred.t3_<tag>");
    expect(() => resolveTask(bad, "k7q2")).toThrow(TagTaskError);
    expect(() => resolveTask(bad, "k7q2")).toThrow(expect.objectContaining({ code: "EVAL_TASK_ERROR" }));
    expect(leftoverTag(resolveTask(TAGGED, "k7q2"))).toBeUndefined();
  });
});

describe("the replay's retag", () => {
  it("renames whole ids and keys minted under the replay's tag, nothing else", () => {
    const replay = {
      id: "p_r9x",
      assets: { a1_r9x: { id: "a1_r9x", name: "walk_r9x", path: "media/c1_r9x.mp4" } },
      timelines: [{ id: "tl1", tracks: [{ id: "t1", items: [{ id: "c1_r9x", link: "c2_r9x", asset: "a1_r9x", text: "see c1_r9x", label: "take_r9x" }] }, { id: "t3_r9x", name: "x1_r9x " }] }],
      keyframes: { kf1_r9x: [1, "kf1_r9x"], other: "t3_r9xx" },
    };
    expect(retag(replay, "r9x", "k7q2")).toEqual({
      id: "p_r9x", // no digit before the `_`: not a minted id
      assets: { a1_k7q2: { id: "a1_k7q2", name: "walk_r9x", path: "media/c1_r9x.mp4" } },
      timelines: [{ id: "tl1", tracks: [{ id: "t1", items: [{ id: "c1_k7q2", link: "c2_k7q2", asset: "a1_k7q2", text: "see c1_r9x", label: "take_r9x" }] }, { id: "t3_k7q2", name: "x1_r9x " }] }],
      keyframes: { kf1_k7q2: [1, "kf1_k7q2"], other: "t3_r9xx" },
    });
  });

  it("a project's ids must show the tag it minted under", () => {
    expect(tagProblem(["t1", "tl1", "a1_k7q2"], "k7q2", "setup")).toBeUndefined();
    expect(tagProblem(["t1", "tl1"], "k7q2", "setup")).toBeUndefined(); // nothing minted
    expect(tagProblem(["t1", "a1_r9x"], "k7q2", "setup")).toMatch(/setup: no minted id carries the learnt tag k7q2 \(a1_r9x\)/);
  });

  it("a server that does not announce tx.commit.dryRun is never sent the probe (an older one would commit it)", async () => {
    const calls: string[] = [];
    const older = { capabilities: ["tx.commit", "snapshot.get"], call: async <T>(tag: string): Promise<T> => (calls.push(tag), { rev: 0, generation: {} } as T) };
    await expect(learnTagOn(older, "p")).rejects.toThrow(/does not announce tx\.commit\.dryRun/);
    expect(calls).toEqual([]);
  });

  it("the tag is the text after the last _", () => {
    expect(tagOf("t3_k7q2")).toBe("k7q2");
    expect(tagOf("tl12_ab_c9")).toBe("c9");
    for (const bad of ["t3", "t3_", "_x", 3, undefined]) expect(tagOf(bad)).toBeUndefined();
  });
});

describe("the tag learnt from a dry run", () => {
  const roots: string[] = [];
  let server: EvalServer | undefined;
  afterAll(async () => {
    if (server !== undefined) await stopServer(server);
    for (const r of roots) rmSync(r, { recursive: true, force: true });
  });

  it("makeProject learns the tag the project's commits mint under, keeping nothing", async () => {
    const root = realpathSync(mkdtempSync(join(realpathSync(tmpdir()).length > 40 && existsSync("/tmp") ? "/tmp" : realpathSync(tmpdir()), "fe-tag-")));
    roots.push(root);
    server = await startServer({ dataDir: join(root, "server"), settings: { finPath: FIN } });
    const dir = join(root, "p");
    const { projectId, tag } = await makeProject(server, dir, "tagged", [], true);
    expect(tag).toMatch(/^[a-z0-9]+$/);
    // The dry run kept nothing: the first real commit still mints t3, under that tag.
    expect((await localCall<{ rev: number }>(server, "snapshot.get", { projectId, branch: "main" })).rev).toBe(0);
    const added = runFin(FIN, server, dir, ["track", "add", "--kind", "audio"]);
    expect(added.status, added.stderr).toBe(0);
    const { project } = await localCall<{ project: unknown }>(server, "snapshot.get", { projectId, branch: "main" });
    expect([...snapshotIds(project)]).toContain(`t3_${tag}`);
    // A project without <tag> in its task learns none.
    expect((await makeProject(server, join(root, "q"), "plain", [], false)).tag).toBeUndefined();
  }, 120_000);
});
