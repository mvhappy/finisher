// Host-path rules already in the shared file (owner decision 2026-11-24, #672; spec §7.3): a
// `remember` at `project` scope wrote a card's host-absolute path into `finisher.rules.json`
// before such cards stopped offering `project`. Nothing rewrites the file on its own (a rewrite
// would un-trust it on every other machine); instead `agent.rules.list` flags each rule of the
// file naming a host path (`host-paths.ts` `hostPathRule`: a hand-written pattern with a
// host-absolute prefix too) `own` (an exact path, `hostPathOf`, that this server's `remember`
// wrote: its `agent_remembered` record proves it) or `foreign` (another machine's, a deny, which
// has no record, a pattern, or one edited since), and a person runs `agent.rules.localize`
// (`finisherd agent rules localize`):
//
// - only when the file applies here (trusted as it is now): its own rules lift now, and moved
//   they lift exactly what they lifted. An untrusted or changed file's own rules lift nothing;
//   moved, they would start to (a local rule needs no trust), so they are reported (`untrusted`)
//   and left: trust the project first, then localize;
// - every such `own` rule becomes a `local` rule bound to the project (`projectLocal`), recorded
//   from the same approval (`RuleStore.add(…, from)`); its project record is forgotten and the rule
//   taken out of the file;
// - every other allow of the file this server's record proves (a `remember` at `project` scope
//   before #678 wrote it there), exact as `remember` writes it, is **relocated** to
//   `finisher.remembered.json` (`remembered-file.ts`, owner decision 2026-11-24, #678) with its id,
//   so its record still proves it there (it then applies with any trust row of the project, as that
//   file's rules do, `trust.ts`); likewise only when the file applies (else `untrusted`). That file
//   is written first (`withRemembered`), and put back as it was when the rules file's write fails
//   (best effort: the write's own error is the one reported). An id it already holds as the same
//   allow is not written twice; one it holds with another rule is a conflict, neither moved nor
//   written, reported (`conflicted`); its record is retagged to that file (agent 0017), so only
//   that file proves it from then on;
// - `expectedRememberedHash` binds the remembered file as shown too (the dry run's
//   `rememberedHash`): changed since, `INVALID_REQUEST {field: expectedRememberedHash, reason: changed}`;
// - the file is written once (`rules-file.ts`: atomic replace, mode kept), with the same JSON
//   values for every other key and rule, in order, re-serialised as `remember` writes them (its
//   bytes are the same only when it was written that way); nothing to move writes nothing (a
//   second run is a no-op);
// - the trust, which covered the file as it was, moves to the new hash (`remember.ts`' rule: what
//   was removed only narrows it);
// - `expectedHash` binds the run to what the person was shown (the dry run's `rulesHash`): a file
//   changed since is `INVALID_REQUEST {field: expectedHash, reason: changed}`, as trusting is;
// - all of it in one `control.db` transaction, the file written last: a failed write takes the
//   local rules, records and trust back. A crash or failed commit after the rename is the chosen
//   trade-off: the file stays rewritten while `control.db` rolls back, so the moved rules exist
//   nowhere and the trust names the old hash (the file reads changed here); recovery is to trust
//   the project again and answer those asks again;
// - audited `agent.rule.add` (layer `local`, `from` the approval) and `agent.rule.remove` (layer
//   `project`) per rule and `agent.project.trust`; a relocated rule `agent.rule.remove` and
//   `agent.rule.add` (both layer `project`, the add with `from` the approval); never the command
//   text.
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
import { auditFrom, auditRule } from "./audit-rule.ts";
import { type CommandNaming, NAMING } from "./command-of.ts";
import { hostPathOf, hostPathRule } from "./host-paths.ts";
import { exactlyRememberable, PORTABLE_KEY, REMEMBERED_FILE } from "./remembered-file.ts";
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
  /** How a rule's command is reported among old names: the server's knows plugin commands' (#550, #748); default the exported registry's. */
  readonly naming?: CommandNaming;
}

export interface Localized {
  readonly moved: ListedRule[];
  readonly untrusted: ListedRule[];
  readonly foreign: ListedRule[];
  /** This server's other remembered allows moved to `finisher.remembered.json` (#678). */
  readonly relocated: ListedRule[];
  /** Remembered allows not relocated: the remembered file holds their id with another rule (#678 review). */
  readonly conflicted?: ListedRule[];
  readonly rulesHash: string;
  /** `finisher.remembered.json`'s hash (`none`: no file), afterwards: what `expectedRememberedHash` binds. */
  readonly rememberedHash?: string;
}

const RPC = "agent.rules.localize";
const USE: RulesFileUse = { field: "projectId", instead: ", then localize again" };
const SIBLING: RulesFileUse = { ...USE, file: REMEMBERED_FILE };
const decodeRule = Schema.decodeUnknownOption(FileRule);

/** A project file rule's host-path flag (module docs): `undefined` for a rule naming no host path. */
export function hostPathFlag(store: RuleStore, rule: Rule, projectId: string): "own" | "foreign" | undefined {
  if (rule.layer !== "project" || rule.source !== RULES_FILE || hostPathRule(rule.command) === undefined) return undefined;
  return ownBy(store, rule, projectId) === undefined ? "foreign" : "own";
}

/** The approval an exact host-path rule of the file was remembered from, when the record proves it. */
const ownBy = (store: RuleStore, rule: Rule, projectId: string) => (hostPathOf(rule.command) === undefined ? undefined : store.provenBy(rule, projectId));

/** What a run does: `dryRun` changes nothing; `expectedHash` is the hash the person was shown. */
export interface LocalizeOptions {
  readonly dryRun: boolean;
  readonly expectedHash?: string;
  /** The remembered file's hash the person was shown (the dry run's `rememberedHash`, #678 review). */
  readonly expectedRememberedHash?: string;
}

/** `agent.rules.localize` (module docs). */
export function localize(d: LocalizeDeps, projectId: string, by: Principal, o: LocalizeOptions): Localized {
  const dir = d.dirOf(projectId);
  if (dir === undefined) throw finError("PROJECT_NOT_FOUND", "no such project on this server", { projectId }, "open the project first");
  const path = join(dir, RULES_FILE);
  const found = readRulesFile(path, USE);
  const hash = found === undefined ? NO_FILE : hashOf(found.bytes);
  if (o.expectedHash !== undefined && o.expectedHash !== hash) {
    throw finError("INVALID_REQUEST", `${RULES_FILE} changed since it was shown`, { projectId, field: "expectedHash", reason: "changed", rulesHash: hash }, "run localize again and confirm what it shows now");
  }
  // The remembered file, bound as shown too: what it holds decides `relocated` and `conflicted`.
  const siblingPath = join(dir, REMEMBERED_FILE);
  const sibling = readRulesFile(siblingPath, SIBLING);
  const rememberedHash = sibling === undefined ? NO_FILE : hashOf(sibling.bytes);
  if (o.expectedRememberedHash !== undefined && o.expectedRememberedHash !== rememberedHash) {
    throw finError("INVALID_REQUEST", `${REMEMBERED_FILE} changed since it was shown`, { projectId, field: "expectedRememberedHash", reason: "changed", rememberedHash }, "run localize again and confirm what it shows now");
  }
  if (found === undefined) return { moved: [], untrusted: [], foreign: [], relocated: [], rulesHash: NO_FILE, rememberedHash };
  const j = parsedRules(found.bytes);
  if (j === undefined) throw notRules(USE);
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
    if (hostPathRule(rule.command) === undefined) {
      // #678: this server's remembered allow naming no host path goes to the remembered file.
      const approvalId = exactlyRememberable(rule.command) ? d.ruleStore.provenBy(rule, projectId) : undefined;
      if (approvalId !== undefined) relocate.push({ index, rule, approvalId });
      return;
    }
    const approvalId = ownBy(d.ruleStore, rule, projectId);
    if (approvalId === undefined) foreign.push(rule);
    else own.push({ index, rule, approvalId });
  });
  // Listed as `agent.rules.list` lists them: a plugin command's old spelling is `renamed` too (#748).
  const naming = d.naming ?? NAMING;
  const flagged = (r: Rule, hostPath: "own" | "foreign") => ({ ...listed(r, applies, false, naming), hostPath });
  // An id the remembered file holds with another rule is a conflict (not moved, reported), one it
  // holds as is is not written twice (a run cut short).
  // Its portable entries' ids too (#687 P1): ids are unique across both lists.
  const held = sibling === undefined ? undefined : parsedRules(sibling.bytes);
  const portable = held?.[PORTABLE_KEY];
  const heldBy = new Map<unknown, unknown>([...(held?.rules ?? []), ...(Array.isArray(portable) ? portable : [])].flatMap((r) => (isObject(r) ? [[r.id, r] as const] : [])));
  const same = (x: Own) => {
    const h = heldBy.get(x.rule.id);
    return isObject(h) && h.effect === "allow" && h.command === x.rule.command && h.where === undefined;
  };
  const conflicted = relocate.filter((x) => heldBy.has(x.rule.id) && !same(x));
  relocate.splice(0, relocate.length, ...relocate.filter((x) => !conflicted.includes(x)));
  const answer = (rulesHash: string, remembered = rememberedHash): Localized => ({
    moved: applies ? own.map((x) => flagged(x.rule, "own")) : [],
    untrusted: applies ? [] : [...own.map((x) => flagged(x.rule, "own")), ...relocate.map((x) => listed(x.rule, false, false, naming))],
    foreign: foreign.map((r) => flagged(r, "foreign")),
    // Moved, they apply with the project's trust row (the file applies, so there is one).
    relocated: applies ? relocate.map((x) => listed(x.rule, d.ruleStore.trustOf(projectId) !== undefined, true, naming)) : [],
    ...(conflicted.length === 0 ? {} : { conflicted: conflicted.map((x) => listed(x.rule, applies, applies, naming)) }),
    rulesHash,
    rememberedHash: remembered,
  });
  if (o.dryRun || !applies || own.length + relocate.length === 0) return answer(hash);

  // The remembered file first, built before anything is written.
  const entries = relocate.filter((x) => !heldBy.has(x.rule.id)).map((x) => ({ id: x.rule.id, effect: "allow", command: x.rule.command }));
  const siblingNext = relocate.length === 0 ? undefined : withRemembered(sibling?.bytes, entries, SIBLING);
  if (siblingNext !== undefined && siblingNext.length > RULES_FILE_MAX) throw fileFull(SIBLING, true);
  const gone = new Set([...own, ...relocate].map((x) => x.index));
  const next = encodeRules({ ...j, rules: j.rules.filter((_, i) => !gone.has(i)) });
  if (next.length > RULES_FILE_MAX) throw fileFull(USE, true);
  const wrote = hashOf(next);
  const now = d.clock.now();
  const who = `${by.kind}:${by.id}`;
  const added = d.ruleStore.atomically(() => {
    const out = own.map((x) => {
      const local = d.ruleStore.add({ id: ulid(now), effect: "allow", command: x.rule.command, projectId, source: `approval:${x.approvalId}`, createdBy: who, createdAt: now }, x.approvalId);
      d.ruleStore.forget(projectId, x.rule.id);
      return { local, from: x.rule, approvalId: x.approvalId };
    });
    // A relocated rule's record now names the remembered file (agent 0017): only that file proves it.
    for (const x of relocate) d.ruleStore.relocated(projectId, x.rule.id);
    d.ruleStore.trust(projectId, wrote, who, now);
    if (siblingNext !== undefined) replaceFile(siblingPath, siblingNext, sibling?.mode ?? NEW_MODE);
    // Last: a failed write throws, and the transaction takes all of the above back (module docs), and the remembered file.
    try {
      replaceFile(path, next, found.mode);
    } catch (e) {
      // Best effort: a failed restore never hides the write's own error.
      try {
        if (siblingNext !== undefined) {
          if (sibling === undefined) rmSync(siblingPath, { force: true });
          else replaceFile(siblingPath, sibling.bytes, sibling.mode);
        }
      } catch {
        // The original error is the one reported.
      }
      throw e;
    }
    return out;
  });
  const audit = (kind: "agent.rule.add" | "agent.rule.remove" | "agent.project.trust", details: Record<string, string>) =>
    d.audit.append({ kind, principal: { kind: by.kind, id: by.id }, outcome: "ok", details: { rpc: RPC, ...details } });
  for (const a of added) {
    audit("agent.rule.remove", { ...auditRule(a.from.id), layer: "project", value: "allow", projectId });
    audit("agent.rule.add", { ...auditRule(a.local.id), layer: "local", value: "allow", projectId, from: auditFrom(a.approvalId) });
  }
  for (const x of relocate) {
    audit("agent.rule.remove", { ...auditRule(x.rule.id), layer: "project", value: "allow", projectId });
    audit("agent.rule.add", { ...auditRule(x.rule.id), layer: "project", value: "allow", projectId, from: auditFrom(x.approvalId) });
  }
  audit("agent.project.trust", { projectId, rulesHash: wrote });
  return answer(wrote, siblingNext === undefined ? rememberedHash : hashOf(siblingNext));
}
