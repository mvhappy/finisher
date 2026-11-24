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
// - every other remembered allow this server's record proves (a `remember` at `project` scope
//   before #678 wrote it into this file), exact as `remember` writes it, is **relocated** to
//   `finisher.remembered.json` (`remembered-file.ts`, owner decision 2026-11-24, #678) with its id,
//   so its record still proves it there; it then applies with any trust row of the project, as
//   that file's rules do (`trust.ts`). That file is appended first (`withRemembered`), and put
//   back as it was when the rules file's write fails;
// - the rules file is written once (`rules-file.ts`: atomic replace, mode kept), keeping every
//   other key and rule as the file held it, in order; nothing to move writes nothing (a second run
//   is a no-op);
// - a trust of the file as it was moves to the new hash (`remember.ts`' rule: what was removed
//   only narrows it); another trust, or none, is left alone, so an untrusted file's own rules move
//   too and nothing becomes trusted by it;
// - all of it in one `control.db` transaction around the write: a failed write takes the local
//   rules, records and trust back;
// - audited `agent.rule.add` (layer `local`, `from` the approval) and `agent.rule.remove` (layer
//   `project`) per rule and `agent.project.trust` when refreshed; a relocated rule `agent.rule.remove`
//   and `agent.rule.add` (both layer `project`, the add with `from` the approval); never the
//   command text.
//
// `foreign` rules are only reported: another machine's own can be moved there, the rest are a
// person's to remove by hand. `dryRun` reads only and answers what a run would do.
import { rmSync } from "node:fs";
import { join } from "node:path";
import { type ListedRule, type Principal, type Rule } from "@finisher/contracts";
import { Schema } from "effect";
import type { Audit } from "../control/audit.ts";
import { ulid } from "../control/ulid.ts";
import { finError } from "../errors.ts";
import type { Clock } from "./clock.ts";
import { hostPathOf } from "./host-paths.ts";
import { exactlyRememberable, REMEMBERED_FILE } from "./remembered-file.ts";
import type { RuleStore } from "./rule-store.ts";
import { listed } from "./rules-rpc.ts";
import { encodeRules, fileFull, isObject, NEW_MODE, notRules, parsedRules, readRulesFile, replaceFile, type RulesFileUse, withRemembered } from "./rules-file.ts";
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
  readonly relocated: ListedRule[];
  readonly rulesHash: string;
}

const RPC = "agent.rules.localize";
const USE: RulesFileUse = { field: "projectId", instead: ", then localize again" };
const SIBLING: RulesFileUse = { ...USE, file: REMEMBERED_FILE };
const decodeRule = Schema.decodeUnknownOption(FileRule);

/** A project file rule's host-path flag (module docs): `undefined` for a rule naming no host path. */
export function hostPathFlag(store: RuleStore, rule: Rule, projectId: string): "own" | "foreign" | undefined {
  if (rule.layer !== "project" || rule.source !== RULES_FILE || hostPathOf(rule.command) === undefined) return undefined;
  return store.provenBy(rule, projectId) === undefined ? "foreign" : "own";
}

/** `agent.rules.localize` (module docs). */
export function localize(d: LocalizeDeps, projectId: string, by: Principal, dryRun: boolean): Localized {
  const dir = d.dirOf(projectId);
  if (dir === undefined) throw finError("PROJECT_NOT_FOUND", "no such project on this server", { projectId }, "open the project first");
  const path = join(dir, RULES_FILE);
  const found = readRulesFile(path, USE);
  if (found === undefined) return { moved: [], foreign: [], relocated: [], rulesHash: NO_FILE };
  const j = parsedRules(found.bytes);
  if (j === undefined) throw notRules(USE);
  const hash = hashOf(found.bytes);
  const trust = d.ruleStore.trustOf(projectId);
  const applies = trust?.rulesHash === hash;

  type Own = { index: number; rule: Rule; approvalId: string };
  const own: Own[] = [];
  const relocate: Own[] = [];
  const foreign: Rule[] = [];
  j.rules.forEach((entry, index) => {
    const decoded = decodeRule(entry);
    if (decoded._tag === "None") return;
    const rule: Rule = { ...decoded.value, layer: "project", source: RULES_FILE, createdAt: 0 };
    const approvalId = d.ruleStore.provenBy(rule, projectId);
    if (hostPathOf(rule.command) === undefined) {
      if (approvalId !== undefined && exactlyRememberable(rule.command)) relocate.push({ index, rule, approvalId });
    } else if (approvalId === undefined) foreign.push(rule);
    else own.push({ index, rule, approvalId });
  });
  const answer = (rulesHash: string): Localized => ({
    moved: own.map((o) => ({ ...listed(o.rule, applies), hostPath: "own" as const })),
    foreign: foreign.map((r) => ({ ...listed(r, applies), hostPath: "foreign" as const })),
    relocated: relocate.map((o) => listed(o.rule, applies, applies)),
    rulesHash,
  });
  if (dryRun || own.length + relocate.length === 0) return answer(hash);

  // The remembered file first, checked and built before anything is written.
  const siblingPath = join(dir, REMEMBERED_FILE);
  const sibling = relocate.length === 0 ? undefined : readRulesFile(siblingPath, SIBLING);
  // An id the file already holds (a run cut short between the two writes) is not written twice.
  const held = new Set((sibling === undefined ? [] : (parsedRules(sibling.bytes)?.rules ?? [])).map((r) => (isObject(r) ? r.id : undefined)));
  const entries = relocate.filter((o) => !held.has(o.rule.id)).map((o) => ({ id: o.rule.id, effect: "allow", command: o.rule.command }));
  const siblingNext = relocate.length === 0 ? undefined : withRemembered(sibling?.bytes, entries, SIBLING);
  if (siblingNext !== undefined && siblingNext.length > RULES_FILE_MAX) throw fileFull(SIBLING, true);
  const gone = new Set([...own, ...relocate].map((o) => o.index));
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
    if (siblingNext !== undefined) replaceFile(siblingPath, siblingNext, sibling?.mode ?? NEW_MODE);
    // Last: a failed write throws, and the transaction takes all of the above back (and the remembered file).
    try {
      replaceFile(path, next, found.mode);
    } catch (e) {
      if (siblingNext !== undefined) {
        if (sibling === undefined) rmSync(siblingPath, { force: true });
        else replaceFile(siblingPath, sibling.bytes, sibling.mode);
      }
      throw e;
    }
    return out;
  });
  const audit = (kind: "agent.rule.add" | "agent.rule.remove" | "agent.project.trust", details: Record<string, string>) =>
    d.audit.append({ kind, principal: { kind: by.kind, id: by.id }, outcome: "ok", details: { rpc: RPC, ...details } });
  for (const a of added) {
    audit("agent.rule.remove", { ruleId: a.from.id, layer: "project", value: "allow", projectId });
    audit("agent.rule.add", { ruleId: a.local.id, layer: "local", value: "allow", projectId, from: a.approvalId });
  }
  for (const r of relocate) {
    audit("agent.rule.remove", { ruleId: r.rule.id, layer: "project", value: "allow", projectId });
    audit("agent.rule.add", { ruleId: r.rule.id, layer: "project", value: "allow", projectId, from: r.approvalId });
  }
  if (refreshed) audit("agent.project.trust", { projectId, rulesHash: wrote });
  return answer(wrote);
}
