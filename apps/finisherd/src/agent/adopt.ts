// Adoption at trust (#687 P2; owner decisions 2026-11-25 Q3 and Q4; spec §7.2, §7.3). An allow of a
// project's `finisher.remembered.json` lifts only with this server's record (`RuleStore.proves`),
// which a `remember` writes on the server that remembered it. A person trusting the project on
// another server adopts the others' allows there: every adoptable one, in one go, inside the trust
// (`trust.ts` `trustProject`), bound to the remembered file as the person was shown it
// (`expectedRememberedHash`) and to the lines shown as adopted (`expectedAdopt`): never more. People only: it rides `agent.project.trust` (`agent.admin`, people,
// with the typed code), so no agent ever adopts.
//
// - **Adoptable**: an entry the reader took (exact, `allow`, no `where`; `trust.ts`), of
//   `finisher.remembered.json`, with no record of its id on this server (its own remember proves
//   it already; a rules-file record of the id is another rule), not declined here, and either in
//   the `portable` list (a `${project}` name, every server's own folder) or in `rules` one the
//   project-scope write would take (`remember-scopes.ts` `limitOf`): no host path, no host-path
//   token in a `tool:` text, no shell text. A rules-file allow never is.
// - **Records** are this server's (`RuleStore.adopt`: origin `adopt`, who trusted it, approval
//   `adopt:<trustedAt>`); one then lifts and is pruned as an own remembered allow. A line added
//   after the trust lifts nothing until the next trust adopts it; reading never adopts.
// - **Declining**: `agent rules rm <id>` of an adopted allow without `--project` drops this
//   server's record and declines the line (id and command) here, leaving the file for everyone
//   else; a later trust skips it (`RuleStore.decline`). `--project` still takes the line out.
import type { ListedRule, Rule } from "@finisher/contracts";
import { hostPathRule, hostPathsIn } from "./host-paths.ts";
import { isPortable } from "./portable-names.ts";
import { exactlyRememberable, REMEMBERED_FILE } from "./remembered-file.ts";
import { declinedKey, type RuleStore } from "./rule-store.ts";
import { SHELL_TOOLS } from "./shell-tools.ts";

const SHELL_TEXT = new RegExp(`^tool:(?:${SHELL_TOOLS.join("|")})\\(`);

/**
 * Whether a shell text allow (`tool:Bash(…)`, `tool:shell(…)`) is adoptable: not (the judge's
 * recommendation, matching the project-scope write, which refuses a shell card; owner decision 2026-11-25, #687).
 * The one place the default lives.
 */
const shellTextAdoptable = (_command: string): boolean => false;

/** Whether the project-scope write would take `command` (module docs): no host path, no shell text. */
export function projectScopeWritable(command: string): boolean {
  if (SHELL_TEXT.test(command) && !shellTextAdoptable(command)) return false;
  if (hostPathRule(command) !== undefined) return false;
  return !(command.startsWith("tool:") && hostPathsIn(command).length > 0);
}

/** Whether `r`, as a rule read, is adoptable by its own terms (module docs; the record and decline checks are the store's). */
export function adoptable(r: Rule): boolean {
  if (r.layer !== "project" || r.source !== REMEMBERED_FILE || r.effect !== "allow" || r.where !== undefined) return false;
  // A portable shell text is no file the harness lifts, and listing it as "run without asking" would mislead (review).
  if (SHELL_TEXT.test(r.command) && !shellTextAdoptable(r.command)) return false;
  return isPortable(r.command) ? !r.command.includes("*") : exactlyRememberable(r.command) && projectScopeWritable(r.command);
}

/** A project's remembered rules as this server judges them for adoption. */
export interface Adoption {
  /** Adoptable here now: `adoptable`, no record of the id, not declined. */
  readonly adoptable: ReadonlySet<Rule>;
  /** Declined here (`agent rules rm` without `--project`). */
  readonly declined: ReadonlySet<Rule>;
}

/** Which of `rules` (the remembered file's, as read) are adoptable or declined on this server. */
export function adoptionOf(store: RuleStore, projectId: string, rules: readonly Rule[]): Adoption {
  const declined = store.declined(projectId);
  const out = { adoptable: new Set<Rule>(), declined: new Set<Rule>() };
  for (const r of rules) {
    if (!adoptable(r) || store.recordOf(projectId, r.id) !== undefined) continue;
    (declined.has(declinedKey(r.id, r.command)) ? out.declined : out.adoptable).add(r);
  }
  return out;
}

/**
 * Records `chosen` of `rules` for this server (inside the trust's transaction), and answers those
 * recorded, in the file's order. `chosen` is `adoptionOf` judged BEFORE the trust prunes stale
 * records (review B1): what the listing showed is what is adopted; an id a pruned record hid is
 * adopted at the next trust, once a listing has shown it.
 */
export function adoptAll(store: RuleStore, projectId: string, rules: readonly Rule[], chosen: ReadonlySet<Rule>, by: string, at: number): Rule[] {
  return rules.filter((r) => chosen.has(r) && store.adopt(projectId, r, by, at));
}

/** A listed rule of the remembered file with what adoption says of it (`agent.rules.list`). */
export function withAdoption(l: ListedRule, r: Rule, a: Adoption | undefined, adopted: ReadonlySet<string>): ListedRule {
  if (l.remembered === true) return r.source === REMEMBERED_FILE && adopted.has(r.id) ? { ...l, origin: "adopt" } : l;
  if (a?.adoptable.has(r) === true) return { ...l, adoptable: true };
  if (a?.declined.has(r) === true) return { ...l, declined: true };
  return l;
}
