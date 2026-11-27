// `chain/targets.ts`: the branch a call acts on, its rule's `branchDefault` when its optional
// `branch` is absent (`project.takeover`, U2 stage 3 Task 12: a takeover of `main` is limited
// like one that names it).
import { RPC_SCOPES, type RpcRule } from "@finisher/contracts";
import { Effect } from "effect";
import { expect, test } from "vitest";
import { actsOnBranch, resolveWrites } from "../src/chain/targets.ts";

const takeover = (RPC_SCOPES as Record<string, RpcRule>)["project.takeover"]!;
const deps = { resolveBranch: (_p: string, ref: string) => Effect.succeed(ref === "side" ? "br1" : ref) } as never;

test("a takeover acts on the branch it names, else on main", async () => {
  expect(actsOnBranch(takeover, { projectId: "p", confirm: false, branch: "side" })).toBe(true);
  expect(actsOnBranch(takeover, { projectId: "p", confirm: false })).toBe(true);
  expect(await Effect.runPromise(resolveWrites(takeover, { projectId: "p", confirm: false, branch: "side" }, deps))).toEqual(["br1"]);
  expect(await Effect.runPromise(resolveWrites(takeover, { projectId: "p", confirm: false }, deps))).toEqual(["main"]);
});

test("a call without branchDefault and without its target acts on none", async () => {
  const ack = (RPC_SCOPES as Record<string, RpcRule>)["presence.update"]!;
  expect(actsOnBranch(ack, { projectId: "p", state: {} })).toBe(false);
  expect(await Effect.runPromise(resolveWrites(ack, { projectId: "p", state: {} }, deps))).toEqual([]);
});
