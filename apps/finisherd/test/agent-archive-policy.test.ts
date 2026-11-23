// The cleanup of a failed spawn's branch (#349) reads the protected list and writes under one
// hold of the project's policy gate, so a policy write lands before or after the whole archive.
import type { CallMeta } from "../src/diagnostics.ts";
import { Deferred, Effect } from "effect";
import { describe, expect, test } from "vitest";
import { type BranchRegistry, registryBranchOps } from "../src/agent/credentials.ts";
import { PolicyGate } from "../src/reviews/gate.ts";

const P = "p1";

function setup() {
  const gate = new PolicyGate();
  const policy = { protected: [] as string[] };
  const writes: Array<{ deny: ReadonlyArray<string> | undefined }> = [];
  const hold = { archive: undefined as Promise<void> | undefined };
  const registry: BranchRegistry = {
    branches: () => Effect.succeed({ branches: [] }),
    resolveBranch: (_p, r) => Effect.succeed(r),
    history: (_p, _op, _payload, meta: CallMeta) =>
      Effect.promise(async () => {
        await hold.archive;
        writes.push({ deny: meta.guard?.denyBranches });
        return {};
      }),
  };
  const ops = registryBranchOps(registry, { actor: { kind: "agent", id: "x" } } as CallMeta, {
    underPolicy: (projectId, f) => gate.shared(projectId, Effect.suspend(() => f(policy.protected))),
  });
  const archive = () => Effect.runPromise(ops.archiveBranch!(P, { txId: "t", author: "a", branch: "b1", session: "s1" }));
  return { gate, policy, writes, hold, archive };
}

const tick = () => new Promise((r) => setTimeout(r, 20));

describe("the failed-spawn cleanup under the policy gate", () => {
  test("a policy write in flight: the archive waits for it and is checked under the new policy", async () => {
    const s = setup();
    const release = await Effect.runPromise(Deferred.make<void>());
    const policyWrite = Effect.runPromise(
      s.gate.exclusive(P, Effect.andThen(Deferred.await(release), Effect.sync(() => void s.policy.protected.push("b1")))),
    );
    await tick();
    const archived = s.archive();
    await tick();
    expect(s.writes).toEqual([]);
    await Effect.runPromise(Deferred.succeed(release, undefined));
    await policyWrite;
    await archived;
    expect(s.writes).toEqual([{ deny: ["b1"] }]);
  });

  test("an archive in flight: a policy write waits for it, so the protect lands after the whole archive", async () => {
    const s = setup();
    let go!: () => void;
    s.hold.archive = new Promise<void>((r) => (go = r));
    const archived = s.archive();
    await tick();
    let protectedAt = "";
    const policyWrite = Effect.runPromise(
      s.gate.exclusive(
        P,
        Effect.sync(() => {
          s.policy.protected.push("b1");
          protectedAt = s.writes.length === 1 ? "after" : "before";
        }),
      ),
    );
    await tick();
    expect(s.policy.protected).toEqual([]);
    go();
    await archived;
    await policyWrite;
    expect(protectedAt).toBe("after");
    expect(s.writes).toEqual([{ deny: undefined }]);
  });
});
