// finisherd's command line (Decision 29): a console command, or `serve` with its flags, with a
// developer plugin's permissions approved before the server starts. `main.ts` passes a loader of
// `serve` (`server.ts`), called only to serve: a console command never loads the server graph.
import { type CliArgs, parseArgs } from "./config.ts";
import { approveDevPlugin, devRefused } from "./console/dev-plugin.ts";
import { isServeCommand, runConsole } from "./console/main.ts";
import type { serve as Serve } from "./server.ts";
import { start } from "./run-serve.ts";

/** Resolves once the command has its exit code, or the server has been started. */
export function main(argv: ReadonlyArray<string>, loadServe: () => Promise<typeof Serve>): Promise<void> {
  // Decision 29: no argument, `serve` or only flags serve; any other first word is a console command.
  if (!isServeCommand(argv)) {
    return runConsole(argv).then((code) => {
      process.exitCode = code;
    });
  }
  let args: CliArgs;
  try {
    args = parseArgs(argv[0] === "serve" ? argv.slice(1) : argv);
  } catch (e) {
    process.stderr.write(`finisherd: ${(e as Error).message}\n`);
    process.exitCode = 2;
    return Promise.resolve();
  }
  // Developer mode: the person approves the plugin's permissions here before anything starts.
  // The given server-data spelling is enough (#870): approval only checks that the plugin folder
  // lies outside server data (`loadDevPlugin` resolves both) and builds no worker path; serve()
  // takes the canonical spelling for those.
  return approveDevPlugin(args.pluginDir, args.serverData).then(
    (dev) =>
      loadServe().then(
        (serve) => start(serve({ serverData: args.serverData, ...(args.previewHarness === undefined ? {} : { previewHarness: args.previewHarness }), ...(dev === undefined ? {} : { dev }) })),
        // The server graph did not load (a broken import): a start failure, said, never a silent exit.
        (e: unknown) => {
          process.stderr.write(`finisherd: ${e instanceof Error ? e.message : String(e)}\n`);
          process.exitCode = 1;
        },
      ),
    (e: unknown) => void (process.exitCode = devRefused(e)),
  );
}
