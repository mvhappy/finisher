// The project's remembered rules (owner decision 2026-11-24, #678; spec §7.2, §7.3): a `remember`
// at `project` scope writes `finisher.remembered.json` beside `finisher.rules.json`, never the
// rules file itself, so the rules file's hash, and every server's trust of it, stays put. The file
// is `{"version": 1, "rules": [{id, effect: allow|deny, command}...]}`, each rule exactly what a
// `remember` can write (`exactlyRememberable`, no `where`, no `ask`). How it is read is `trust.ts`'
// (`rememberedRules`); how it is written, `rules-file.ts` (`withRemembered`). This module holds
// only what both need, and imports no other agent module, so neither import cycles.
import { RuleCommand } from "@finisher/contracts";
import { Schema } from "effect";

export const REMEMBERED_FILE = "finisher.remembered.json";
/** The one version this server reads and writes; a file of another is skipped whole (never deny-all). */
export const REMEMBERED_VERSION = 1;
/**
 * The file's list of portable entries (#687 P1), `[{id, effect: allow|deny, command}...]` with a
 * `PortableCommand` (`portable-names.ts`). The file stays version 1: a #678 server reads only
 * `rules` and its writes keep every other key, so it ignores the list and never drops it.
 */
export const PORTABLE_KEY = "portable";

/**
 * Whether `bytes` hold a line starting with a git conflict marker (`<<<<<<< `, #687 Q9), which no
 * line of the file as written can: such a file is skipped whole (`conflicted`) and never written
 * over, never resolved by the server.
 */
export const hasConflictMarkers = (bytes: Buffer) => /^<{7}(?: |\r?$)/m.test(bytes.toString("utf8"));
/** What to do about a `conflicted` file. */
export const CONFLICTED_FIX = "resolve the merge keeping both sides' lines";

/**
 * Whether `command` can be remembered as an exact rule (`remember.ts` module docs): it holds no `*`
 * (a rule would read it as a glob and match more), is not a bare tool name (`tool:Read` would cover
 * every call of the tool, Batch M review) and fits `RuleCommand` (at most 200 characters of
 * `[A-Za-z0-9_.:@/*() -]`). Cards whose command fails it offer no remember (`provider-requests.ts`),
 * and an entry of `finisher.remembered.json` failing it is skipped.
 */
export function exactlyRememberable(command: string): boolean {
  return command.length <= RULE_COMMAND_MAX && !command.includes("*") && !/^tool:[^(]*$/.test(command) && Schema.is(RuleCommand)(command);
}
/** `RuleCommand`'s length cap, checked first so a long input is never pattern-matched. */
const RULE_COMMAND_MAX = 200;
