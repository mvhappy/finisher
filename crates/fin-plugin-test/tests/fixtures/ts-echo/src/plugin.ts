// `@example/ts-echo`: the TypeScript SDK's echo analyzer (plan 8C Task 26), the twin of
// `examples/plugins/rust-tools`' `echo`: the input's audio through `media.pcm` (the first 30
// minutes at most), the whole file read, and a one-word transcript, `echo` over the audio it
// heard, written to `out/artifact.json` with its declared size; progress after the read and
// before the write; a cancel between them is honoured.
import { defineAnalyzer, PluginError } from "@finisher/plugin-sdk";

/** `fin_plugin_api::protocol::calls_analysis::MAX_PCM_RANGE_MS`: one call's longest range. */
const MAX_PCM_RANGE_MS = 30 * 60 * 1000;

defineAnalyzer({
  echo: async (call, host) => {
    const input = call.run.input;
    const toMs = Math.min(Math.max(input.durationMs, 1), MAX_PCM_RANGE_MS);
    const reply = await host.mediaPcm({ fingerprint: input.fingerprint, range: { fromMs: 0, toMs }, rate: 16000, channels: 1 });
    host.readWhole("in", reply.file, reply.frames * 4);
    host.progress(1, 2, "items", "read");
    if (host.signal.aborted) throw new PluginError("JOB_CANCELLED", "the job was cancelled");
    const endMs = Math.min(Math.max(Math.floor(reply.frames / 16), 1), Math.max(input.durationMs, 1));
    const transcript = {
      language: "en",
      models: { asr: "echo", aligner: "none", corrector: "none" },
      words: [{ text: "echo", startMs: 0, endMs, conf: 1, timing: "asr", filler: false }],
      segments: [{ startMs: 0, endMs, words: [0, 1] }],
      silences: [],
    };
    host.progress(2, 2, "items", "write");
    return { artifacts: [call.artifact(host, "artifact.json", JSON.stringify(transcript))] };
  },
});
