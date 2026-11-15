// vitest globalSetup: removes the run's temporary CLI homes (`vitest.config.ts` makes them, one
// pair per run, `FIN_TEST_CLI_HOMES`) when the run ends, with whatever the fakes wrote there.
import { rmSync } from "node:fs";
import { basename } from "node:path";

export default function setup(): () => void {
  return () => {
    const dir = process.env.FIN_TEST_CLI_HOMES;
    if (dir !== undefined && basename(dir).startsWith("fin-test-cli-homes-")) rmSync(dir, { recursive: true, force: true });
  };
}
