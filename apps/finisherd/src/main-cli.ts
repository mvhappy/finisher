// finisherd's command line (Decision 29): a console command, or `serve` with its flags, with a
// developer plugin's permissions approved before the server starts. `main.ts` passes `serve` (`server.ts`).
import { type CliArgs, parseArgs } from "./config.ts";
import { approveDevPlugin, devRefused } from "./console/dev-plugin.ts";
import { isServeCommand, runConsole } from "./console/main.ts";
import type { serve as Serve } from "./server.ts";
import { start } from "./run-serve.ts";

export function main(argv: ReadonlyArray<string>, serve: typeof Serve): void {
  // Decision 29: no argument, `serve` or only flags serve; any other first word is a console command.
  if (!isServeCommand(argv)) {
    void runConsole(argv).then((code) => {
      process.exitCode = code;
    });
    return;
  }
  let args: CliArgs;
  try {
    args = parseArgs(argv[0] === "serve" ? argv.slice(1) : argv);
  } catch (e) {
    process.stderr.write(`finisherd: ${(e as Error).message}\n`);
    process.exitCode = 2;
    return;
  }
  // Developer mode: the person approves the plugin's permissions here before anything starts.
  // The given server-data spelling is enough (#870): approval only checks that the plugin folder
  // lies outside server data (`loadDevPlugin` resolves both) and builds no worker path; serve()
  // takes the canonical spelling for those.
  void approveDevPlugin(args.pluginDir, args.serverData).then(
    (dev) => start(serve({ serverData: args.serverData, ...(args.previewHarness === undefined ? {} : { previewHarness: args.previewHarness }), ...(dev === undefined ? {} : { dev }) })),
    (e: unknown) => void (process.exitCode = devRefused(e)),
  );
}
