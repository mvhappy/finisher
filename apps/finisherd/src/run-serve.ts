// The process side of `finisherd serve`: runs the server under the stderr logger and turns its
// end into an exit code (a start failure's code and fix, developer mode's refusal).
import { runMain } from "@effect/platform-node/NodeRuntime";
import { Cause, Effect, Exit, Logger } from "effect";
import { startFailure } from "./config.ts";
import { devRefusedAtStart } from "./console/dev-plugin.ts";

/** Logs to stderr only (stdout is reserved). */
export const StderrLogger = Logger.layer([Logger.withConsoleError(Logger.formatSimple)]);

export function start(server: Effect.Effect<void, unknown>): void {
  const program = server.pipe(
    Effect.catchCause((cause) =>
      Effect.sync(() => {
        if (Cause.hasInterruptsOnly(cause)) return;
        const refused = devRefusedAtStart(Cause.squash(cause)); // developer mode's activation refusal, as the console reports it (#437)
        if (refused !== undefined) return void (process.exitCode = refused);
        const error = startFailure(Cause.squash(cause));
        const details = Object.keys(error.details).length > 0 ? ` ${JSON.stringify(error.details)}` : "";
        process.stderr.write(`finisherd: ${error.code}: ${error.message}${details}\n`);
        if (error.fix !== undefined) process.stderr.write(`finisherd: fix: ${error.fix}\n`);
        process.exitCode = 1;
      }),
    ),
    Effect.provide(StderrLogger),
  );
  runMain(program, {
    disableErrorReporting: true,
    // SIGINT/SIGTERM interrupt the main fiber: a graceful shutdown exits 0.
    teardown: (exit, onExit) =>
      onExit(Exit.isSuccess(exit) || Cause.hasInterruptsOnly(exit.cause) ? Number(process.exitCode ?? 0) : 1),
  });
}
