// A darwin host's mount table as production has one (#265): `cli-home.ts` gives the guard
// fin-node's `getfsstat` table, and a search is judged by the mounts inside its root. These tests
// load the guard without fin-node, where darwin falls back to reading every folder of the search
// (`searchCrossing`); a table with no mount inside the temp tree keeps a test on the production
// path, as Linux's `/proc/self/mountinfo` does. Other hosts' envs are returned as they are.
import type { PathEnv } from "../../src/agent/cli-kernel.ts";

export function withMountTable(env: PathEnv): PathEnv {
  return env.platform === "darwin" && env.mounts === undefined ? { ...env, mounts: () => ["/"] } : env;
}
