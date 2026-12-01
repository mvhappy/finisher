// A test server finds no CLI of the machine's (#874, review of e1c555581): in a test-hooks build
// run with `FIN_TEST_HERMETIC_CLIS=1` (the vitest run sets it, `vitest.config.ts`), the login
// `PATH`, `finisherd`'s own `PATH` and the fallback folders are all empty, so Claude Code and Codex
// are found only where `agents.<cli>.path` names them (a test's fake), never a real `claude` or
// `codex` a test machine has installed. A test of discovery itself injects its own search.
import { testHooks } from "@finisher/fin-node";
import type { CliSearch } from "./locate.ts";

/** The variable that turns the hermetic search on (test-hooks builds only). */
export const HERMETIC_CLIS_ENV = "FIN_TEST_HERMETIC_CLIS";

/** Whether this server's CLI lookups are hermetic (module docs). */
export function hermeticClis(env: NodeJS.ProcessEnv = process.env, hooks: boolean = testHooks !== undefined): boolean {
  return hooks && env[HERMETIC_CLIS_ENV] === "1";
}

/** No login `PATH`, an empty own `PATH` and no fallback folder: only a setting's path is found. */
export const HERMETIC_SEARCH: CliSearch = { fallbacks: [], ownPath: "" };
