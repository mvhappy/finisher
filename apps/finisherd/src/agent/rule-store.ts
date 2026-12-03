// The `local` rule layer and project trust in `control.db` (sub-project 7B Decisions 4, 6 and 7;
// agent migration 0004): the only module that reads or writes `agent_rules` and `project_trust`.
//
// - **Local rules** are each person's own: they never leave the server and always apply (no
//   trust). A rule with neither `projectId` nor `sessionId` applies to every agent call, one with
//   `projectId` to that project's, one with `sessionId` to that session's. Only people write
//   them (`agent.rules.add|remove`, human-only, and 7B's remembered answers).
//   A session's own rules go with it (`AgentStore`'s delete and retention sweep remove its
//   `agent_rules` rows with the session's other rows).
// - **Remembered** (`agent_remembered`, agent migration 0006): the record of each rule a
//   person's `remember` wrote (`remember.ts`), written only by `add(…, from)` and `remembered`,
//   never by an RPC that takes a rule from its caller. It is what proves a remembered `allow`
//   for the lift (`rules.ts`); a rule's `source` text proves nothing, except that a project
//   record names its file (agent migration 0017, #678 review): one of `finisher.remembered.json`
//   is proven only by a rule read from that file, one of `finisher.rules.json` only by that file's.
//   A record's `origin` (agent 0018, #687 P2) is `remember` or `adopt`: a person trusting the
//   project adopted another person's remembered allow (`adopt.ts`), recorded as one of this server's.
//   A record of a `${folder:<id>}` or `${library:<id>}` allow keeps `rootBinding` (agent 0020, #687
//   P5, `portable-roots.ts`): the digest of the root's mapping it was given under; one bound to
//   another mapping lifts nothing, and a trust adopting the line again replaces it (`adopt`).
//   A record of an allow remembered from a call into a plugin that can send data out keeps
//   `egressBinding` (agent 0023, 8J Task 4 review): the plugin, the egress it was approved for and
//   the tick's epoch then (plugins 0013); it lifts that plugin's egress ask only while the plugin
//   reaches no more and its tick is unchanged (`rules.ts`). A binding without an epoch lifts nothing.
// - **Declined adoptions** (`agent_adoption_declined`, agent 0018): an adopted allow a person took
//   back on this server only (`decline`); no trust adopts that id with that command again while
//   the file holds the line (`keepDeclined` drops the row once it does not).
// - **Trust** records the hash of a project's `finisher.rules.json` a person trusted
//   (`trust.ts`), so a changed file stops applying until it is trusted again; with it, that of
//   its saved prompts (`promptsHash`), its `finisher.hooks.json` (`hooksHash`, 7F) and its
//   `finisher.customise.json` (`customiseHash`, 8I Task 8), each recorded only when the person
//   trusted it too.
import type { DatabaseSync, StatementSync } from "node:sqlite";
import { type Rule, RuleWhere } from "@finisher/contracts";
import { Schema } from "effect";
import { REMEMBERED_FILE } from "./remembered-file.ts";
import type { EgressBinding } from "./rules.ts";
import { egressBindingOf } from "./egress-authorization.ts";

/** A local rule as it is added: the store fills `layer` and keeps the rest. */
export interface NewLocalRule {
  readonly id: string;
  readonly effect: Rule["effect"];
  readonly command: string;
  readonly where?: Rule["where"];
  readonly projectId?: string;
  readonly sessionId?: string;
  readonly source: string;
  readonly createdBy?: string;
  readonly createdAt: number;
}

/** A local rule with where it applies. */
export type LocalRule = Rule & {
  readonly projectId?: string;
  readonly sessionId?: string;
  /** Why a stored row stands as a deny of everything (`whereInvalid`: a condition it names is not one now). */
  readonly refused?: "whereInvalid";
};

/** The record of a rule a `remember` wrote (agent migration 0006). */
export interface RememberedRule {
  readonly ruleId: string;
  readonly layer: "local" | "project";
  readonly projectId: string;
  /** A `session`-scoped local rule's session. */
  readonly sessionId?: string;
  /** Only an `allow` is recorded (only an allow lifts). */
  readonly effect: "allow";
  /** A `project` record's file (agent 0017): `rules` (default) or `remembered` (#678). */
  readonly file?: ProjectFile;
  /** How it came to be (agent 0018): a `remember` (default), or adopted at trust (#687 P2) by `adoptedBy`. */
  readonly origin?: RecordOrigin;
  readonly adoptedBy?: string;
  /** A root allow's binding (agent 0020, #687 P5): the root's mapping it was given under. */
  readonly rootBinding?: string;
  /** The plugin egress it was approved for (agent 0023, 8J Task 4 review; `rules.ts` `EgressBinding`). */
  readonly egressBinding?: EgressBinding;
  readonly command: string;
  readonly approvalId: string;
  readonly createdAt: number;
}

/** Which project file a `project` record's rule is in (agent migration 0017). */
export type ProjectFile = "rules" | "remembered";
/** How a record came to be (agent migration 0018): a person's `remember`, or adopted at trust (#687 P2). */
export type RecordOrigin = "remember" | "adopt";
/** The file a project rule was read from, by the source its reader gave it (`trust.ts`). */
const fileOf = (r: Rule): ProjectFile => (r.source === REMEMBERED_FILE ? "remembered" : "rules");
/** A declined line's key: its id and command. */
export const declinedKey = (ruleId: string, command: string) => `${ruleId}\0${command}`;

export interface ProjectTrust {
  readonly projectId: string;
  readonly rulesHash: string;
  readonly hooksHash?: string;
  /** The trusted `prompts/*.json` as a whole (7B Task 10); absent: the project's prompt files are not trusted. */
  readonly promptsHash?: string;
  /** The trusted `finisher.customise.json` and the profile it names (8I Task 8, agent 0024); absent: it applies not at all. */
  readonly customiseHash?: string;
  readonly trustedAt: number;
  readonly by: string;
}

interface RuleRow {
  id: string;
  projectId: string | null;
  sessionId: string | null;
  effect: string;
  command: string;
  where: string | null;
  source: string;
  createdBy: string | null;
  createdAt: number;
}

const COLUMNS = `id, projectId, sessionId, effect, command, "where", source, createdBy, createdAt`;
const decodeWhere = Schema.decodeUnknownSync(RuleWhere);

const SQL = {
  insert: `INSERT INTO agent_rules (${COLUMNS}) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)`,
  remove: "DELETE FROM agent_rules WHERE id = ?",
  record: "INSERT INTO agent_remembered (ruleId, layer, projectId, sessionId, effect, command, approvalId, createdAt, file, origin, adoptedBy, rootBinding, egressBinding) VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
  egressOf: "SELECT egressBinding FROM agent_remembered WHERE layer = ? AND projectId = ? AND ruleId = ? AND egressBinding IS NOT NULL LIMIT 1",
  adopt: `INSERT INTO agent_remembered (ruleId, layer, projectId, sessionId, effect, command, approvalId, createdAt, file, origin, adoptedBy, rootBinding)
    VALUES (?, 'project', ?, NULL, 'allow', ?, ?, ?, 'remembered', 'adopt', ?, ?) ON CONFLICT DO NOTHING`,
  recordOf: "SELECT file, origin, command, rootBinding FROM agent_remembered WHERE layer = 'project' AND projectId = ? AND ruleId = ?",
  origins: "SELECT ruleId, origin FROM agent_remembered WHERE layer = 'project' AND projectId = ? AND file = 'remembered'",
  decline: "INSERT INTO agent_adoption_declined (projectId, ruleId, command, by, at) VALUES (?, ?, ?, ?, ?) ON CONFLICT DO NOTHING",
  declined: "SELECT ruleId, command FROM agent_adoption_declined WHERE projectId = ?",
  undecline: "DELETE FROM agent_adoption_declined WHERE projectId = ? AND ruleId = ? AND command = ?",
  forget: "DELETE FROM agent_remembered WHERE layer = ? AND projectId = ? AND ruleId = ?",
  forgetLocal: "DELETE FROM agent_remembered WHERE layer = 'local' AND ruleId = ?",
  proves: "SELECT 1 AS ok FROM agent_remembered WHERE layer = 'local' AND projectId = ? AND ruleId = ? AND effect = 'allow' AND command = ? AND sessionId IS ?",
  provesProject: "SELECT 1 AS ok FROM agent_remembered WHERE layer = 'project' AND projectId = ? AND ruleId = ? AND effect = 'allow' AND command = ? AND sessionId IS NULL AND file = ?",
  provenBy: "SELECT approvalId FROM agent_remembered WHERE layer = 'project' AND projectId = ? AND ruleId = ? AND effect = 'allow' AND command = ? AND sessionId IS NULL AND file = 'rules'",
  projectRecords: "SELECT ruleId, effect, command FROM agent_remembered WHERE layer = 'project' AND projectId = ? AND file = ?",
  projectOfRecord: "SELECT projectId FROM agent_remembered WHERE layer = 'project' AND ruleId = ? ORDER BY file = 'remembered' DESC, projectId LIMIT 1",
  relocate: "UPDATE agent_remembered SET file = 'remembered' WHERE layer = 'project' AND projectId = ? AND ruleId = ? AND file = 'rules'",
  get: `SELECT ${COLUMNS} FROM agent_rules WHERE id = ?`,
  all: `SELECT ${COLUMNS} FROM agent_rules ORDER BY createdAt, id`,
  applicable: `SELECT ${COLUMNS} FROM agent_rules WHERE (projectId IS NULL OR projectId = ?) AND (sessionId IS NULL OR sessionId = ?) ORDER BY createdAt, id`,
  trustOf: "SELECT projectId, rulesHash, hooksHash, promptsHash, customiseHash, trustedAt, by FROM project_trust WHERE projectId = ?",
  trustPrompts: "UPDATE project_trust SET promptsHash = ? WHERE projectId = ?",
  trustHooks: "UPDATE project_trust SET hooksHash = ? WHERE projectId = ?",
  trustCustomise: "UPDATE project_trust SET customiseHash = ? WHERE projectId = ?",
  moveCustomise: "UPDATE project_trust SET customiseHash = ? WHERE projectId = ? AND customiseHash = ?",
  trust: `INSERT INTO project_trust (projectId, rulesHash, trustedAt, by) VALUES (?, ?, ?, ?)
    ON CONFLICT (projectId) DO UPDATE SET rulesHash = excluded.rulesHash, trustedAt = excluded.trustedAt, by = excluded.by`,
} as const;

/**
 * A row's `where`, decoded strictly (`RuleWhere`): `null` when it does not decode (a condition
 * since removed, such as `unlicensedDownload`, 7G Task 13), and the row is refused.
 */
function whereOf(json: string): Rule["where"] | null {
  try {
    return decodeWhere(JSON.parse(json));
  } catch {
    return null;
  }
}

function toRule(r: RuleRow): LocalRule {
  const where = r.where === null ? undefined : whereOf(r.where);
  // A row whose `where` is refused never applies as written, nor widened without it: it stands as
  // a deny of everything in its scope (as an unreadable layer does) until a person removes it.
  const refused = where === null;
  return {
    id: r.id,
    effect: refused ? "deny" : (r.effect as Rule["effect"]),
    command: refused ? "**" : r.command,
    ...(where === undefined || where === null ? {} : { where }),
    layer: "local",
    source: r.source,
    ...(r.createdBy === null ? {} : { createdBy: r.createdBy }),
    createdAt: r.createdAt,
    ...(r.projectId === null ? {} : { projectId: r.projectId }),
    ...(r.sessionId === null ? {} : { sessionId: r.sessionId }),
    ...(refused ? { refused: "whereInvalid" as const } : {}),
  };
}

export class RuleStore {
  readonly #s: Record<keyof typeof SQL, StatementSync>;
  readonly #db: DatabaseSync;
  /**
   * The project records whose file write is in flight (`Infinity`) or finished, and when
   * (monotonic ms; #530 re-check): `keepRemembered` never drops one by a read taken before its
   * write finished (a decision's file snapshot, or a read while the write job runs).
   */
  readonly #writes = new Map<string, number>();

  /** Over `control.db` (the agent chain's migration 0004 made the tables). */
  constructor(db: DatabaseSync) {
    this.#db = db;
    this.#s = Object.fromEntries(Object.entries(SQL).map(([k, sql]) => [k, db.prepare(sql)])) as Record<keyof typeof SQL, StatementSync>;
  }

  /**
   * Adds a local rule; with `from` (the approval a `remember` answered) also its record, in one
   * transaction, so the rule never stands without the record that proves it (or the reverse).
   * Only an `allow` has a record (only an allow lifts).
   */
  add(r: NewLocalRule, from?: string, egressBinding?: EgressBinding): LocalRule {
    if (from === undefined) return this.#insert(r);
    if (r.effect !== "allow") throw new Error("only a remembered allow is recorded");
    if (r.projectId === undefined) throw new Error("a remembered rule names its project");
    const projectId = r.projectId;
    return this.#atomic(() => {
      const rule = this.#insert(r);
      this.remembered({ ruleId: r.id, layer: "local", projectId, ...(r.sessionId === undefined ? {} : { sessionId: r.sessionId }), effect: "allow", command: r.command, approvalId: from, createdAt: r.createdAt, ...(egressBinding === undefined ? {} : { egressBinding }) });
      return rule;
    });
  }

  /** Records a rule a `remember` wrote (a project file's, or through `add`). */
  remembered(m: RememberedRule): void {
    this.#s.record.run(m.ruleId, m.layer, m.projectId, m.sessionId ?? null, m.effect, m.command, m.approvalId, m.createdAt, m.file ?? "rules", m.origin ?? "remember", m.adoptedBy ?? null, m.rootBinding ?? null, m.egressBinding === undefined ? null : JSON.stringify(m.egressBinding));
  }

  /** The egress binding of a remembered record (`undefined`: none, or a record that cannot be read). */
  egressOf(layer: "local" | "project", projectId: string, ruleId: string): EgressBinding | undefined {
    const row = this.#s.egressOf.get(layer, projectId, ruleId) as { egressBinding: string } | undefined;
    if (row === undefined) return undefined;
    try {
      return egressBindingOf(JSON.parse(row.egressBinding));
    } catch {
      return undefined;
    }
  }

  /**
   * Records `rule` (an allow of `finisher.remembered.json`) as adopted at a trust by `by` at `at`
   * (#687 P2): approval `adopt:<at>`. Whether it was recorded (`false`: a record of its id is there).
   * `binding` (a root allow's, #687 P5): a record of the same line bound to another mapping is
   * replaced (call it inside the trust's transaction).
   */
  adopt(projectId: string, rule: Rule, by: string, at: number, binding?: string): boolean {
    const r = binding === undefined ? undefined : this.recordOf(projectId, rule.id);
    if (r !== undefined && r.file === "remembered" && r.command === rule.command && r.rootBinding !== binding) this.forget(projectId, rule.id);
    return Number(this.#s.adopt.run(rule.id, projectId, rule.command, `adopt:${at}`, at, by, binding ?? null).changes) > 0;
  }

  /** A project record of `ruleId`: its file, origin, command and root binding (`undefined`: none). */
  recordOf(projectId: string, ruleId: string): { file: ProjectFile; origin: RecordOrigin; command: string; rootBinding: string | null } | undefined {
    return this.#s.recordOf.get(projectId, ruleId) as { file: ProjectFile; origin: RecordOrigin; command: string; rootBinding: string | null } | undefined;
  }

  /** The root binding of a project record (`null`: none kept; `undefined`: no record). */
  bindingOf(projectId: string, ruleId: string): string | null | undefined {
    return this.recordOf(projectId, ruleId)?.rootBinding;
  }

  /** The ids of a project's `finisher.remembered.json` records adopted at trust. */
  adoptedIds(projectId: string): ReadonlySet<string> {
    const rows = this.#s.origins.all(projectId) as unknown as Array<{ ruleId: string; origin: RecordOrigin }>;
    return new Set(rows.filter((r) => r.origin === "adopt").map((r) => r.ruleId));
  }

  /**
   * Takes back an adopted allow on this server only (module docs): its record goes and the line
   * (id and command) is declined, in one transaction. `false` when no adopted record of that id is there.
   */
  decline(projectId: string, ruleId: string, by: string, at: number): boolean {
    return this.#atomic(() => {
      const r = this.recordOf(projectId, ruleId);
      if (r?.origin !== "adopt") return false;
      this.#s.decline.run(projectId, ruleId, r.command, by, at);
      this.forget(projectId, ruleId);
      return true;
    });
  }

  /** The lines declined on this server for a project, as `<ruleId>\0<command>`. */
  declined(projectId: string): ReadonlySet<string> {
    return new Set((this.#s.declined.all(projectId) as unknown as Array<{ ruleId: string; command: string }>).map((r) => declinedKey(r.ruleId, r.command)));
  }

  /** Drops a project's declined lines that `rules` (`finisher.remembered.json`'s, as read) no longer holds as an allow. */
  keepDeclined(projectId: string, rules: readonly Rule[]): void {
    const held = new Set(rules.filter((r) => r.effect === "allow").map((r) => declinedKey(r.id, r.command)));
    for (const row of this.#s.declined.all(projectId) as unknown as Array<{ ruleId: string; command: string }>) {
      if (!held.has(declinedKey(row.ruleId, row.command))) this.#s.undecline.run(projectId, row.ruleId, row.command);
    }
  }

  /**
   * Drops the records of a project's remembered rules of `file` that `rules` (that file's, as
   * read) no longer holds as written: the same id, effect and command, no `where`. A rule a person
   * took out and wrote back by hand is theirs, not a `remember`'s.
   */
  keepRemembered(projectId: string, file: ProjectFile, rules: readonly Rule[], readAt = performance.now()): void {
    const rows = this.#s.projectRecords.all(projectId, file) as unknown as Array<{ ruleId: string; effect: string; command: string }>;
    for (const row of rows) {
      const held = rules.some((r) => r.id === row.ruleId && r.effect === row.effect && r.command === row.command && r.where === undefined);
      // Written since that read, or still being written: the read cannot judge it (`#writes`).
      if (!held && !this.#writtenSince(projectId, row.ruleId, readAt)) this.forget(projectId, row.ruleId);
    }
  }

  /**
   * A project record's file write starts (`remember.ts`): until the function returned is called,
   * and for any read taken before then, `keepRemembered` keeps the record (`#writes`).
   */
  writing(projectId: string, ruleId: string): () => void {
    const key = `${projectId}\0${ruleId}`;
    this.#writes.set(key, Number.POSITIVE_INFINITY);
    return () => void this.#writes.set(key, performance.now());
  }

  #writtenSince(projectId: string, ruleId: string, readAt: number): boolean {
    // Finished writes long before any read still in flight are forgotten (a decision's read is bounded in seconds).
    const old = performance.now() - 60_000;
    for (const [k, at] of this.#writes) if (at < old) this.#writes.delete(k);
    const at = this.#writes.get(`${projectId}\0${ruleId}`);
    return at !== undefined && at >= readAt;
  }

  /** The file a project record names (`undefined`: no record of that id). */
  fileOfRecord(projectId: string, ruleId: string): ProjectFile | undefined {
    return this.recordOf(projectId, ruleId)?.file;
  }

  /** A rules-file record's rule moved to `finisher.remembered.json` (`localize.ts`, #678): its record follows it. */
  relocated(projectId: string, ruleId: string): void {
    this.#s.relocate.run(projectId, ruleId);
  }

  /** The project of a recorded project rule `ruleId`, its remembered file's first (`agent.rules.remove`, #678 review). */
  projectOfRecord(ruleId: string): string | undefined {
    return (this.#s.projectOfRecord.get(ruleId) as { projectId: string } | undefined)?.projectId;
  }

  /** Drops the record of a project file's remembered rule (its write was taken back). */
  forget(projectId: string, ruleId: string): void {
    this.#s.forget.run("project", projectId, ruleId);
  }

  /**
   * Whether `rule` is exactly what a `remember` wrote: an `allow` with no `where`, and an
   * `allow` record of its id, layer, project, session and command. A local rule is checked against its own
   * row's project and session; a project file's against the project whose file it is in.
   */
  proves(rule: Rule | LocalRule, projectId: string | undefined): boolean {
    if (rule.effect !== "allow" || rule.where !== undefined) return false;
    const l = rule as LocalRule;
    if (rule.layer === "local") return l.projectId !== undefined && this.#s.proves.get(l.projectId, rule.id, rule.command, l.sessionId ?? null) !== undefined;
    if (rule.layer === "project") return projectId !== undefined && this.#s.provesProject.get(projectId, rule.id, rule.command, fileOf(rule)) !== undefined;
    return false;
  }

  /**
   * The approval a project file's rule was remembered from, when the record proves it (as
   * `proves`), else `undefined` (`localize.ts` moves it to the `local` layer with that record).
   */
  provenBy(rule: Rule, projectId: string): string | undefined {
    if (rule.layer !== "project" || rule.effect !== "allow" || rule.where !== undefined) return undefined;
    return (this.#s.provenBy.get(projectId, rule.id, rule.command) as { approvalId: string } | undefined)?.approvalId;
  }

  /** Runs `f` in one transaction of `control.db`: a throw takes back every change it made. */
  atomically<A>(f: () => A): A {
    return this.#atomic(f);
  }

  #atomic<A>(f: () => A): A {
    this.#db.exec("SAVEPOINT remembered");
    try {
      const out = f();
      this.#db.exec("RELEASE remembered");
      return out;
    } catch (e) {
      this.#db.exec("ROLLBACK TO remembered");
      this.#db.exec("RELEASE remembered");
      throw e;
    }
  }

  #insert(r: NewLocalRule): LocalRule {
    this.#s.insert.run(
      r.id,
      r.projectId ?? null,
      r.sessionId ?? null,
      r.effect,
      r.command,
      r.where === undefined ? null : JSON.stringify(r.where),
      r.source,
      r.createdBy ?? null,
      r.createdAt,
    );
    return this.get(r.id)!;
  }

  get(id: string): LocalRule | undefined {
    const row = this.#s.get.get(id) as unknown as RuleRow | undefined;
    return row === undefined ? undefined : toRule(row);
  }

  /** Whether a rule was removed. */
  remove(id: string): boolean {
    this.#s.forgetLocal.run(id);
    return Number(this.#s.remove.run(id).changes) > 0;
  }

  /** Every local rule, oldest first. */
  all(): LocalRule[] {
    return (this.#s.all.all() as unknown as RuleRow[]).map(toRule);
  }

  /** The local rules that apply to a call in `projectId` (when known) by `sessionId` (when a session's). */
  applicable(projectId: string | undefined, sessionId: string | undefined): LocalRule[] {
    // `''` is no id: a missing project or session matches only the rules that name none.
    return (this.#s.applicable.all(projectId ?? "", sessionId ?? "") as unknown as RuleRow[]).map(toRule);
  }

  trustOf(projectId: string): ProjectTrust | undefined {
    const r = this.#s.trustOf.get(projectId) as { projectId: string; rulesHash: string; hooksHash: string | null; promptsHash: string | null; customiseHash: string | null; trustedAt: number; by: string } | undefined;
    if (r === undefined) return undefined;
    const optional = { ...(r.hooksHash === null ? {} : { hooksHash: r.hooksHash }), ...(r.promptsHash === null ? {} : { promptsHash: r.promptsHash }), ...(r.customiseHash === null ? {} : { customiseHash: r.customiseHash }) };
    return { projectId: r.projectId, rulesHash: r.rulesHash, ...optional, trustedAt: r.trustedAt, by: r.by };
  }

  trust(projectId: string, rulesHash: string, by: string, at: number): ProjectTrust {
    this.#s.trust.run(projectId, rulesHash, at, by);
    return this.trustOf(projectId)!;
  }

  /** Records the trusted prompt files' hash on the project's trust record (made by `trust`). */
  trustPrompts(projectId: string, promptsHash: string): ProjectTrust {
    this.#s.trustPrompts.run(promptsHash, projectId);
    return this.trustOf(projectId)!;
  }

  /** Records the trusted hooks file's hash on the project's trust record (made by `trust`; 7F). */
  trustHooks(projectId: string, hooksHash: string): ProjectTrust {
    this.#s.trustHooks.run(hooksHash, projectId);
    return this.trustOf(projectId)!;
  }

  /** Records the trusted project file's hash on the project's trust record (made by `trust`; 8I Task 8). */
  trustCustomise(projectId: string, customiseHash: string): ProjectTrust {
    this.#s.trustCustomise.run(customiseHash, projectId);
    return this.trustOf(projectId)!;
  }

  /**
   * Moves the project file's trust from `from` to `to` only while it is still `from` (8I Task 10:
   * `customise.set`'s own write of a trusted file): a trust decision made meanwhile stands. True
   * when it moved.
   */
  moveCustomiseTrust(projectId: string, from: string, to: string): boolean {
    return Number(this.#s.moveCustomise.run(to, projectId, from).changes) > 0;
  }
}
