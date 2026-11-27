// The analyzer entry (plan 8C Task 26; Decisions 13 and 14): a plugin whose manifest contributes
// `analyzers` serves `plugin.analyze` v1 jobs, each a cold process whose job has `in/` (read)
// and `out/` (write) as the handles `in` and `out`. `defineAnalyzer` starts a plugin of
// analyzers only; one with commands or hooks too passes `analyzers` to `definePlugin`. The
// parts are `analyzer-io.ts`'s (`AnalyzerCall`, the error contract) and `Host`'s (`mediaPcm`,
// `readWhole`, `progress`, `writeOutput`).
//
//   defineAnalyzer({
//     echo: async (call, host) => {
//       const pcm = await host.mediaPcm({ fingerprint: call.run.input.fingerprint, range: { fromMs: 0, toMs: call.run.input.durationMs }, rate: 16000, channels: 1 });
//       const samples = host.readWhole("in", pcm.file, pcm.frames * 4);
//       host.progress(1, 2, "items", "read");
//       return { artifacts: [call.artifact(host, "artifact.json", JSON.stringify(transcriptOf(samples)))] };
//     },
//   });
import { type AnalyzerHandler, definePlugin, type PluginDefinition } from "./runtime.ts";

/** Starts a plugin of analyzers by the manifest's `contributes.analyzers[].id` (`definePlugin({analyzers})`). */
export function defineAnalyzer(analyzers: { readonly [id: string]: AnalyzerHandler }): PluginDefinition {
  return definePlugin({ analyzers });
}
