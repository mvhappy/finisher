// Host-path rules already in the shared file (owner decision 2026-11-24, #672; spec §7.3): a
// `remember` at `project` scope wrote a card's host-absolute path into `finisher.rules.json`
// before such cards stopped offering `project`. Nothing rewrites the file on its own (a rewrite
// would un-trust it on every other machine); instead `agent.rules.list` flags each such rule
// (`host-paths.ts`) of the file `own` (this server's `remember` wrote it: its `agent_remembered`
// record proves it) or `foreign` (another machine's, a deny, which has no record, or one edited
// since), and a person runs `agent.rules.localize` (`finisherd agent rules localize`):
//
// - every `own` rule becomes a `local` rule bound to the project (`projectLocal`), recorded from
//   the same approval (`RuleStore.add(…, from)`), so it lifts exactly what it lifted; its project
//   record is forgotten and the rule taken out of the file;
// - the file is written once (`rules-file.ts`: atomic replace, mode kept), keeping every other
//   key and rule as the file held it, in order; nothing to move writes nothing (a second run is a
//   no-op);
// - a trust of the file as it was moves to the new hash (`remember.ts`' rule: what was removed
//   only narrows it); another trust, or none, is left alone, so an untrusted file's own rules move
//   too and nothing becomes trusted by it;
// - all of it in one `control.db` transaction around the write: a failed write takes the local
//   rules, records and trust back;
// - audited `agent.rule.add` (layer `local`, `from` the approval) and `agent.rule.remove` (layer
//   `project`) per rule and `agent.project.trust` when refreshed; never the command text.
//
// `foreign` rules are only reported: another machine's own can be moved there, the rest are a
// person's to remove by hand. `dryRun` reads only and answers what a run would do.
import { join } from "node:path";
import { type ListedRule, type Principal, type Rule } from "@finisher/contracts";
import { Schema } from "effect";
import type { Audit } from "../control/audit.ts";
import { ulid } from "../control/ulid.ts";
import { finError } from "../errors.ts";
import type { Clock } from "./clock.ts";
import { hostPathOf } from "./host-paths.ts";
import type { RuleStore } from "./rule-store.ts";
import { listed } from "./rules-rpc.ts";
import { encodeRules, fileFull, notRules, parsedRules, readRulesFile, replaceFile, type RulesFileUse } from "./rules-file.ts";
import { FileRule, hashOf, NO_FILE, RULES_FILE, RULES_FILE_MAX } from "./trust.ts";

export interface LocalizeDeps {
  readonly ruleStore: RuleStore;
  /** The folder of a project (open, else indexed). */
  readonly dirOf: (projectId: string) => string | undefined;
  readonly audit: Audit;
  readonly clock: Clock;
}

export interface Localized {
  readonly moved: ListedRule[];
  readonly foreign: ListedRule[];
  readonly rulesHash: string;
}

const RPC = "agent.rules.localize";
const USE: RulesFileUse = { field: "projectId", instead: ", then localize again" };
const decodeRule = Schema.decodeUnknownOption(FileRule);

/** A project file rule's host-path flag (module docs): `undefined` for a rule naming no host path. */
export function hostPathFlag(store: RuleStore, rule: Rule, projectId: string): "own" | "foreign" | undefined {
  if (rule.layer !== "project" || hostPathOf(rule.command) === undefined) return undefined;
  return store.provenBy(rule, projectId) === undefined ? "foreign" : "own";
}

/** `agent.rules.localize` (module docs). */
export function localize(d: LocalizeDeps, projectId: string, by: Principal, dryRun: boolean): Localized {
  const dir = d.dirOf(projectId);
  if (dir === undefined) throw finError("PROJECT_NOT_FOUND", "no such project on this server", { projectId }, "open the project first");
  const path = join(dir, RULES_FILE);
  const found = readRulesFile(path, USE);
  if (found === undefined) return { moved: [], foreign: [], rulesHash: NO_FILE };
  const j = parsedRules(found.bytes);
  if (j === undefined) throw notRules(USE);
  const hash = hashOf(found.bytes);
  const trust = d.ruleStore.trustOf(projectId);
  const applies = trust?.rulesHash === hash;

  const own: Array<{ index: number; rule: Rule; approvalId: string }> = [];
  const foreign: Rule[] = [];
  j.rules.forEach((entry, index) => {
    const decoded = decodeRule(entry);
    if (decoded._tag === "None") return;
    const rule: Rule = { ...decoded.value, layer: "project", source: RULES_FILE, createdAt: 0 };
    if (hostPathOf(rule.command) === undefined) return;
    const approvalId = d.ruleStore.provenBy(rule, projectId);
    if (approvalId === undefined) foreign.push(rule);
    else own.push({ index, rule, approvalId });
  });
  const answer = (rulesHash: string): Localized => ({
    moved: own.map((o) => ({ ...listed(o.rule, applies), hostPath: "own" as const })),
    foreign: foreign.map((r) => ({ ...listed(r, applies), hostPath: "foreign" as const })),
    rulesHash,
  });
  if (dryRun || own.length === 0) return answer(hash);

  const gone = new Set(own.map((o) => o.index));
  const next = encodeRules({ ...j, rules: j.rules.filter((_, i) => !gone.has(i)) });
  if (next.length > RULES_FILE_MAX) throw fileFull(USE, true);
  const wrote = hashOf(next);
  const now = d.clock.now();
  const who = `${by.kind}:${by.id}`;
  const refreshed = trust !== undefined && applies;
  const added = d.ruleStore.atomically(() => {
    const out = own.map((o) => {
      const local = d.ruleStore.add({ id: ulid(now), effect: "allow", command: o.rule.command, projectId, source: `approval:${o.approvalId}`, createdBy: who, createdAt: now }, o.approvalId);
      d.ruleStore.forget(projectId, o.rule.id);
      return { local, from: o.rule, approvalId: o.approvalId };
    });
    if (refreshed) d.ruleStore.trust(projectId, wrote, who, now);
    // Last: a failed write throws, and the transaction takes all of the above back.
    replaceFile(path, next, found.mode);
    return out;
  });
  const audit = (kind: "agent.rule.add" | "agent.rule.remove" | "agent.project.trust", details: Record<string, string>) =>
    d.audit.append({ kind, principal: { kind: by.kind, id: by.id }, outcome: "ok", details: { rpc: RPC, ...details } });
  for (const a of added) {
    audit("agent.rule.remove", { ruleId: a.from.id, layer: "project", value: "allow", projectId });
    audit("agent.rule.add", { ruleId: a.local.id, layer: "local", value: "allow", projectId, from: a.approvalId });
  }
  if (refreshed) audit("agent.project.trust", { projectId, rulesHash: wrote });
  return answer(wrote);
}
