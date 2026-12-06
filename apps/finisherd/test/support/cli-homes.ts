// vitest globalSetup: makes the run's temporary CLI homes (`vitest.config.ts` names them, one pair
// per run, `FIN_TEST_CLI_HOMES`) and removes them when the run ends, with whatever the fakes wrote
// there. Made here, not by the config: a run with none of the node project's tests makes none.
import { mkdirSync, rmSync } from "node:fs";
import { basename } from "node:path";

export default function setup(): () => void {
  const dir = process.env.FIN_TEST_CLI_HOMES;
  const ours = dir !== undefined && basename(dir).startsWith("fin-test-cli-homes-");
  // As `mkdtemp` made it: the user's alone.
  if (ours) mkdirSync(dir, { recursive: true, mode: 0o700 });
  return () => {
    if (ours) rmSync(dir, { recursive: true, force: true });
  };
}
