// `SessionBindings` (U2 stage 3 Task 11) under interleavings, with a binder resolved by hand:
// a release while a bind is pending releases what it returns, and an older attempt (failed or
// not) never disturbs a newer one's binding (Task 11 review round 1).
import type { FinError, Session } from "@finisher/contracts";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import { SessionBindings } from "../src/agent/session-bindings.ts";

const session = { id: "s1", projectId: "P", rootBranch: "br1" } as unknown as Session;
const tick = () => new Promise((r) => setTimeout(r, 0));

/** A binder whose binds wait for `ok()` or `fail()`; `live()` counts the bindings not released. */
function manual() {
  const pending: Array<{ ok: () => void; fail: () => void }> = [];
  let live = 0;
  const binder = {
    bind: () =>
      Effect.callback<{ release(): void }, FinError>((resume) => {
        pending.push({
          ok: () => {
            let released = false;
            live += 1;
            resume(Effect.succeed({ release: () => void (released || ((released = true), (live -= 1))) }));
          },
          fail: () => resume(Effect.fail({ code: "BRANCH_NOT_FOUND" } as FinError)),
        });
      }),
  };
  return { binder, pending, live: () => live };
}

describe("SessionBindings", () => {
  test("a release while a bind is pending releases its result", async () => {
    const m = manual();
    const sb = new SessionBindings(m.binder, () => {});
    const p = sb.bind(session);
    await tick();
    sb.release("s1");
    m.pending[0]!.ok();
    await p;
    expect(m.live()).toBe(0);
    expect(sb.bound("s1")).toBe(false);
  });

  test("an older attempt that fails after a release and a new bind leaves the new binding (interrupt, resume)", async () => {
    const m = manual();
    const sb = new SessionBindings(m.binder, () => {});
    const first = sb.bind(session);
    await tick();
    sb.release("s1");
    const second = sb.bind(session);
    await tick();
    m.pending[0]!.fail();
    await first;
    m.pending[1]!.ok();
    await second;
    expect(m.live()).toBe(1);
    expect(sb.bound("s1")).toBe(true);
    sb.release("s1");
    expect(m.live()).toBe(0);
  });

  test("an older attempt that succeeds after a release and a new bind is released; the new one is kept", async () => {
    const m = manual();
    const sb = new SessionBindings(m.binder, () => {});
    const first = sb.bind(session);
    await tick();
    sb.release("s1");
    const second = sb.bind(session);
    await tick();
    m.pending[0]!.ok();
    await first;
    expect(m.live()).toBe(0);
    m.pending[1]!.ok();
    await second;
    expect(m.live()).toBe(1);
    expect(sb.bound("s1")).toBe(true);
    sb.release("s1");
    expect(m.live()).toBe(0);
  });

  test("a bind while one is pending makes no second attempt", async () => {
    const m = manual();
    const sb = new SessionBindings(m.binder, () => {});
    const first = sb.bind(session);
    await sb.bind(session);
    await tick();
    expect(m.pending).toHaveLength(1);
    m.pending[0]!.ok();
    await first;
    expect(m.live()).toBe(1);
  });
});
