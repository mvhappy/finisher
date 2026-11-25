// ENGINE_BUSY answers at once (NODE-3, D4: the caller retries); the server's own engine reads
// retry it briefly through one shared, bounded policy (`src/busy-retry.ts`).
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { describe, expect, test } from "vitest";
import { BUSY_RETRY_DELAYS_MS, retryBusy } from "../src/busy-retry.ts";
import { finError, finErrorRaw } from "../src/errors.ts";

/** An engine read that answers `code` for its first `n` calls, then `ok`. */
function flaky(n: number, code = "ENGINE_BUSY") {
  let calls = 0;
  const read = Effect.suspend(() => (++calls <= n ? Effect.fail(finErrorRaw(code, code)) : Effect.succeed("ok")));
  return { read, calls: () => calls };
}

describe("retryBusy (NODE-3 review)", () => {
  test("ENGINE_BUSY once, then the answer", async () => {
    const f = flaky(1);
    expect(await Effect.runPromise(retryBusy(f.read))).toBe("ok");
    expect(f.calls()).toBe(2);
  });

  test("bounded: a few tries within about a second, then the ENGINE_BUSY itself", async () => {
    expect(BUSY_RETRY_DELAYS_MS.length).toBeGreaterThanOrEqual(2);
    // The longest wait (every jitter at its top, 1.5×) stays under 1 s.
    expect(BUSY_RETRY_DELAYS_MS.reduce((a, b) => a + b, 0) * 1.5).toBeLessThan(1_000);
    const f = flaky(99);
    const started = Date.now();
    const e = (await Effect.runPromise(Effect.flip(retryBusy(f.read, () => 0)))) as FinError;
    expect(e.code).toBe("ENGINE_BUSY");
    expect(f.calls()).toBe(BUSY_RETRY_DELAYS_MS.length + 1);
    expect(Date.now() - started).toBeLessThan(1_000);
  });

  test("any other error is the call's own: not retried", async () => {
    const f = flaky(1, "ENGINE_CLOSED");
    expect(((await Effect.runPromise(Effect.flip(retryBusy(f.read)))) as FinError).code).toBe("ENGINE_CLOSED");
    expect(f.calls()).toBe(1);
  });
});
