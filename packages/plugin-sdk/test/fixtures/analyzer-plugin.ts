// A test plugin of analyzers (plan 8C Task 26), bundled by the tests with tools/bundle.mjs: the
// analyzers of `crates/fin-plugin-sdk/tests/fixtures/analyzer-contract.json`, as the Rust SDK's
// `tests/analyzer.rs` implements them, and `gated`, which reports progress from a timer while
// its `media.pcm` call is pending (the host answers it only once it has seen the reports);
// `ticker` and `lingers` report after a cancel and after their job's end; the command `late`.
import type { MediaPcm } from "@finisher/core-types";
import { type AnalyzerCall, definePlugin, type Host, PluginError } from "../../src/index.ts";

const FP = "fp-echo";
const pcm = (over: Partial<MediaPcm>): MediaPcm => ({ rate: 16000, channels: 1, ...over });
const none = { artifacts: [] };

async function echo(call: AnalyzerCall, host: Host) {
  const reply = await host.mediaPcm(pcm({ fingerprint: call.run.input.fingerprint, range: { fromMs: 0, toMs: call.run.input.durationMs } }));
  const bytes = host.readWhole("in", reply.file, reply.frames * 4);
  host.progress(1, 2, "items", "read");
  // Another callback's report (the Rust test's other thread).
  await new Promise<void>((resolve) =>
    setTimeout(() => {
      host.progress(2, 2, "items", "other");
      resolve();
    }, 1),
  );
  const text = JSON.stringify({ bytes: bytes.length, frames: reply.frames });
  return { artifacts: [call.artifact(host, "artifact.json", text)] };
}

/** `lingers`' timer ticks after its job ended (a warm process): `late` says how often. */
let ticks = 0;

definePlugin({
  commands: { late: () => ({ data: ticks }) },
  analyzers: {
    echo,
    fails: () => {
      throw new PluginError("ANALYSIS_FAILED", "the model broke", { stage: "asr" }, "try again");
    },
    pcm: async (_call, host) => {
      await host.mediaPcm(pcm({ fingerprint: "other" }));
      return none;
    },
    "bad-pcm": async (_call, host) => {
      await host.mediaPcm(pcm({ fingerprint: FP, asset: "a1" }));
      return none;
    },
    "over-cap": async (_call, host) => {
      const reply = await host.mediaPcm(pcm({ fingerprint: FP, range: { fromMs: 0, toMs: 500 } }));
      host.readWhole("in", reply.file, reply.frames * 4 - 1);
      return none;
    },
    "bad-name": (call, host) => {
      call.artifact(host, "../artifact.json", "{}");
      return none;
    },
    gated: async (call, host) => {
      let n = 0;
      const tick = setInterval(() => host.progress(++n, undefined, "seconds", "asr"), 20);
      host.signal.addEventListener("abort", () => clearInterval(tick));
      try {
        await host.mediaPcm(pcm({ fingerprint: call.run.input.fingerprint }));
      } finally {
        clearInterval(tick);
      }
      return none;
    },
    // Reports from a timer until it is cancelled, and from the abort listener: nothing after the
    // cancel reaches the host.
    ticker: async (call, host) => {
      const tick = setInterval(() => host.progress(1, undefined, "items", "tick"), 5);
      host.signal.addEventListener("abort", () => {
        host.progress(1, undefined, "items", "aborted");
        setTimeout(() => clearInterval(tick), 100);
      });
      await host.mediaPcm(pcm({ fingerprint: call.run.input.fingerprint }));
      return none;
    },
    answers: () => JSON.parse('{"artifact": []}'),
    // One report, then a timer that reports on after the job's result (all dropped).
    lingers: (_call, host) => {
      host.progress(1, 1, "items", "done");
      setInterval(() => {
        ticks++;
        host.progress(2, 1, "items", "late");
      }, 5).unref();
      return none;
    },
  },
});
