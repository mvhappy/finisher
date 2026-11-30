// A detection's file as the search hands it out (#874, review of e1c555581): as found, resolved,
// and its identity then; a launch runs `real` while it is still that file.
import { realpathSync } from "node:fs";
import { cliIdentity, type Located } from "../../src/agent/cli/locate.ts";

export function located(path: string): Located {
  const real = realpathSync(path);
  const identity = cliIdentity(real);
  return { path, real, ...(identity === undefined ? {} : { identity }) };
}
