// The timeout budget table (owner decision D4): finisherd's agent-facing waits and the built-in
// fin tool's timeout are the table's (`packages/contracts/budgets.json`, which fin compiles in),
// and each wait, with fin's slack, ends before the tool timeout. The long waits other clients meet
// (`serverLongWaitMs`) are the table's too, so a client that reads it cannot drift from finisherd.
import { APPROVAL_WAIT_MAX_MS, JOB_WAIT_MAX_MS, SESSION_WAIT_MAX_MS } from "@finisher/contracts";
import { BUDGETS } from "@finisher/contracts/budgets";
import { describe, expect, test } from "vitest";
import { TOOL_TIMEOUT_MS } from "../src/agent/builtin/fin-tool.ts";
import { LISTEN_WAIT_MS } from "../src/media/listen.ts";
import { LOOK_WAIT_MS } from "../src/media/look.ts";
import { PCM_WAIT_MS } from "../src/media/pcm.ts";
import { PROBE_WAIT_MS } from "../src/media/probe-deep.ts";
import { PROXY_WAIT_MS } from "../src/media/proxy.ts";
import { SVG_CHECK_WAIT_MS } from "../src/media/svg-check.ts";
import { TEMPLATE_CHECK_WAIT_MS } from "../src/media/template-check.ts";
import { WAVE_WAIT_MS } from "../src/media/wave.ts";

describe("timeout budget table (D4)", () => {
  test("finisherd reads its waits from the table", () => {
    const w = BUDGETS.serverWaitMs;
    expect([TOOL_TIMEOUT_MS, LOOK_WAIT_MS, PROBE_WAIT_MS, SVG_CHECK_WAIT_MS, TEMPLATE_CHECK_WAIT_MS, APPROVAL_WAIT_MAX_MS, SESSION_WAIT_MAX_MS]).toEqual([
      BUDGETS.agentToolTimeoutMs,
      w.look,
      w.probeDeep,
      w.svgCheck,
      w.svgCheck,
      w.approval,
      w.agentWait,
    ]);
  });

  test("finisherd reads its long waits from the table (wave shares pcm's, thumbs and frames proxy's)", () => {
    const l = BUDGETS.serverLongWaitMs;
    expect([LISTEN_WAIT_MS, PROXY_WAIT_MS, PCM_WAIT_MS, WAVE_WAIT_MS]).toEqual([l.listen, l.proxy, l.pcm, l.pcm]);
  });

  test("the longest jobs.wait is the longest fin wait --timeout", () => {
    expect(JOB_WAIT_MAX_MS).toBe(BUDGETS.finWaitMaxMs);
  });

  test("every agent-facing wait plus fin's slack ends before the tool timeout", () => {
    expect(BUDGETS.finWaitDefaultMs).toBeLessThanOrEqual(90_000);
    for (const [name, ms] of Object.entries(BUDGETS.serverWaitMs)) {
      expect(ms, name).toBeLessThanOrEqual(BUDGETS.finWaitDefaultMs);
      expect(ms + BUDGETS.finWaitSlackMs, name).toBeLessThan(BUDGETS.agentToolTimeoutMs);
    }
    expect(BUDGETS.finWaitDefaultMs + BUDGETS.finWaitSlackMs).toBeLessThan(BUDGETS.agentToolTimeoutMs);
  });
});
