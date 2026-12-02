// The file command entry (plan 8L Task 3; Decisions 3, 6 and 7): a plugin whose manifest
// contributes `fileCommands` serves `plugin.file` v1 jobs, each a cold process whose job has
// `in/` (read) and `out/` (write) as the handles `in` and `out`. `defineFileCommands` starts a
// plugin of file commands only; one with commands, hooks or analyzers too passes `fileCommands`
// to `definePlugin`. The parts are `file-command-io.ts`' (`FileCall`, the error contract) and
// `Host`'s (`project.snapshot`, `net.fetch`).
//
//   defineFileCommands({
//     "import-vtt": (call, host) => {
//       const cues = parseVtt(call.readInput(host));
//       return { direction: "import", tx: { ops: cuesToOps(cues) } };
//     },
//     "export-edl": (call, host) => ({
//       direction: "export",
//       files: [call.writeOutput(host, "cut.edl", "text/x-edl", renderEdl(...))],
//     }),
//   });
import { definePlugin, type FileCommandHandler, type PluginDefinition } from "./runtime.ts";

/** Starts a plugin of file commands by the manifest's `contributes.fileCommands[].name` (`definePlugin({fileCommands})`). */
export function defineFileCommands(fileCommands: { readonly [name: string]: FileCommandHandler }): PluginDefinition {
  return definePlugin({ fileCommands });
}
