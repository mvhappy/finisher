// A remembered answer (sub-project 7B Task 5, Decision 12; spec §7.3): `agent.approval.answer`
// with `remember` adds a rule, never a standing grant: `allow` or `deny` of exactly the
// approval's command (its subject's, as the server wrote it), visible in `agent.rules.list`
// with its source (`approval:<id>`), revocable like any rule, audited `agent.rule.add {from:
// <approval id>, layer}` once the answer is recorded (`Remembered.commit`, #751: an answer refused
// after the write is undone and leaves no row; the audit is append-only). Only a person answers (`agent.approve`, human-only), so only a
// person remembers. A card whose subject says `remember: false` (a shell under the managed
// `sandbox.notEnforced` rule: no rule could lift it) is refused `notRememberable`. A built-in
// workspace card names its path relative to the workspace (`subject.workspace`, no host path
// reaches the session): the rule written is the decided name it was made from
// (`builtin/workspace-names.ts` `decidedName`), so it lifts the next identical call. That name
// holds `<project>/workspace/<session>/`, so it lifts nothing in another session: such a card
// is remembered at `session` scope only, `project` and `projectLocal` refused (`INVALID_REQUEST
// {reason: workspaceCard}`, `approvals.ts` `scopesOf`; owner decision 2026-11-24, #592). A card
// naming a host-absolute path (`host-paths.ts`; a text card holding a host-path token too) or a
// shell text card is never written to the shared file: `project` is refused (`reason: hostPath | shellCard`; a host path in the session's
// workspace offers `session` alone, as #592), so the file never holds one machine's paths, which
// lift nothing elsewhere (owner decision 2026-11-24, #672). **Except a portable card** (#687 P1,
// `portable-names.ts`): a file-tool card naming a file of the session's project carries its
// portable name (`subject.portable`, `tool:<Tool>(${project}/<relative>)`) and offers `project`
// again; there the portable name is written, to the file's `portable` list, never the host path.
// The name is recomputed from the card's host path at answer time, off the event loop
// (`portableNowOf`, `portable-names.ts` `portableAt`; #717); a file moved or linked since
// (another name, or none), or one whose path or project folder does not answer in time, is
// refused `project` (`INVALID_REQUEST {reason: portableChanged}`). A
// portable card whose host path no rule can hold offers `project` alone (`portableOnly`). **A
// `${workspace}` card** (#687 P4, #671; a CLI card or a built-in one relative to the real
// workspace) offers `session` and `project`, never `projectLocal`: `project` writes its
// `${workspace}/<relative>` name, recomputed under `<project>/workspace/<session>` resolved now,
// so one answer holds that path in every session's own workspace of the project.
// These amend the shared-file default below. Where it is written (owner decision 2026-11-08):
//
// - `session`: the user's `local` layer (`control.db`, never travels), for that session only;
// - `projectLocal`: the `local` layer, for the session's project;
// - `project`: the project's remembered rules, `finisher.remembered.json` beside
//   `finisher.rules.json` (it travels with the project; owner decision 2026-11-24, #678, amending
//   the 2026-11-08 shared rules file), written by the server as the person's answer: the file read,
//   the rule appended (its other content kept; a new file is `{"version": 1, "rules": [...]}`),
//   then a temporary file renamed over it (atomic replace, the file's mode kept; `rules-file.ts`).
//   `finisher.rules.json` is never touched, so its hash, and every server's trust of it, stays
//   put. A file at that name that is not a regular file (a symlink, a folder, a FIFO) is refused
//   (`INVALID_REQUEST {reason: notRegular}`), never followed; one that is not rules, or of another
//   version, is not touched (`INVALID_REQUEST`). The rule applies once the project has a trust row
//   on this server (`trust.ts`), whatever the rules file's state; with none it is written and does
//   not apply (`notice`), while the answer's own one-time grant still does.
// - **Undo.** An answer refused after the write takes out only its own rule (by id): the file is
//   read again, so a rule another answer wrote meanwhile stays; with nothing in between the
//   previous bytes are put back (or the file removed). No trust changes, either way.
//
// - **Proof.** Each `allow` written here is also recorded in `agent_remembered` (`RuleStore`: a
//   local rule in the same transaction as its row; a project rule just before the file is
//   replaced, dropped again when the write fails or is undone, or when a person trusts the file
//   without it). That record, not the `approval:<id>` source, is what lets a remembered `allow`
//   lift a matching `ask` of its own project (owner decision 2026-11-08, `rules.ts`): from the
//   local, project, user and role layers, never a `deny`, never a managed `ask`. A remembered
//   `deny` has no record: a rule like any other, and edited into an allow it lifts nothing. So an
//   allow written into `finisher.remembered.json` by anything but this server's `remember` (a
//   person, an agent, another machine) lifts nothing here; its denies apply (`trust.ts`).
import { rmSync } from "node:fs";
import { join } from "node:path";
import type { Approval, ApprovalDecision, ListedRule, Principal, RememberScope, Session } from "@finisher/contracts";
import type { Audit } from "../control/audit.ts";
import { ulid } from "../control/ulid.ts";
import { finError } from "../errors.ts";
import { notRememberable, type Remembered, rememberable, scopeRefused, scopesOf } from "./approvals.ts";
import { auditRule } from "./audit-rule.ts";
import { decidedName } from "./builtin/workspace-names.ts";
import type { Clock } from "./clock.ts";
import type { PathEnv } from "./cli-kernel.ts";
import { cardPortable, type PortableNow, portableNowAt } from "./portable-names.ts";
import { LATE } from "./path-job.ts";
import { pathWorker, type PathWorker } from "./path-worker.ts";
import { bindingFor, isRootCommand, type RootRegistry } from "./portable-roots.ts";
import { exactlyRememberable, REMEMBERED_FILE } from "./remembered-file.ts";
import type { RuleStore } from "./rule-store.ts";
import { encodeRemembered as encode, fileFull, isObject, NEW_MODE, parsedRules as parsed, readRulesFile, replaceFile, type RulesFileUse, withoutEntry, withRemembered } from "./rules-file.ts";
import { RULES_FILE_MAX } from "./trust.ts";

export { exactlyRememberable };

export interface RememberDeps {
  readonly ruleStore: RuleStore;
  readonly sessions: { get(id: string): Session | undefined };
  /** The folder of a project (open, else indexed). */
  readonly dirOf: (projectId: string) => string | undefined;
  readonly audit: Audit;
  readonly clock: Clock;
  /** The file system a portable card's path is resolved on (tests); default this process's. */
  readonly platform?: NodeJS.Platform | PathEnv;
  /** Resolves a card's target at answer time off the event loop (`path-worker.ts`); default this finisherd's. */
  readonly paths?: PathWorker;
  /** The server's linked folders and libraries (#687 P5): a card's file under one is remembered by its root, its record bound to the mapping. */
  readonly roots?: RootRegistry;
}

/** Errors name the remembered file and the answer's `remember`, and offer `projectLocal` instead (`rules-file.ts`). */
const USE: RulesFileUse = { field: "remember", instead: ", or remember with projectLocal", file: REMEMBERED_FILE };
const readFile = (path: string) => readRulesFile(path, USE);

const NOTICE_UNTRUSTED = `The rule is written to ${REMEMBERED_FILE} and does not apply until a person trusts the project (finisherd project trust); this answer's one-time grant still applies.`;

/** What the answer-time lookup found off the event loop (`portableNowOf`): the card's portable name, and the session's workspace's real path for a card named relative to it. */
export interface AnswerNow {
  readonly portable?: PortableNow;
  readonly workspace?: string;
}

/**
 * The command a card remembers: its subject's, or for a built-in workspace card named relative
 * to the workspace (`subject.workspace`) the decided name it was made from (module docs), under
 * the real workspace the answer-time lookup resolved (`real`; without it none, #530 review).
 */
function commandOf(d: RememberDeps, a: Approval, real: string | undefined): string | undefined {
  const command = isObject(a.subject) && typeof a.subject.command === "string" ? a.subject.command : undefined;
  const root = isObject(a.subject) ? a.subject.workspace : undefined;
  if (command === undefined || (root !== "real" && root !== "given")) return command;
  const s = d.sessions.get(a.sessionId);
  const dir = s === undefined ? undefined : d.dirOf(s.projectId);
  return dir === undefined ? undefined : decidedName(command, root, join(dir, "workspace", a.sessionId), process.platform, real);
}

/** The session's workspace's real path now, off the event loop (a path job); undefined when it is gone, fails or does not answer. */
async function realWorkspaceOf(d: RememberDeps, given: string): Promise<string | undefined> {
  const platform = d.platform ?? process.platform;
  const job = { workspace: given, platform: typeof platform === "string" ? platform : process.platform, naming: { workspace: given } };
  const answer = await (d.paths ?? pathWorker()).run(job, platform);
  return answer === LATE || answer.named === undefined || !answer.named.ok ? undefined : answer.named.workspace;
}

/**
 * The answer-time lookup (module docs), off the event loop: for a card named relative to the real
 * workspace, that workspace's real path now (#530 review: never resolved on the loop); at
 * `project`, the card's portable name now. It writes nothing, so `agent.approval.answer` runs it
 * interruptibly and then writes and records the answer in one uninterruptible step
 * (`approvals.ts`; #717 review B1: an answer interrupted mid-lookup writes no rule).
 */
export async function portableNowOf(d: RememberDeps, a: Approval, scope: RememberScope): Promise<AnswerNow | undefined> {
  const s = d.sessions.get(a.sessionId);
  const dir = s === undefined ? undefined : d.dirOf(s.projectId);
  const given = dir === undefined ? undefined : join(dir, "workspace", a.sessionId);
  const workspace = given !== undefined && isObject(a.subject) && a.subject.workspace === "real" ? await realWorkspaceOf(d, given) : undefined;
  const command = scope === "project" ? commandOf(d, a, workspace) : undefined;
  // Under the session's workspace resolved now (#687 P4): a `${workspace}` name, or a `${project}` one outside it.
  const portable = command === undefined || dir === undefined || cardPortable(a.subject, command) === undefined ? undefined : await portableNowAt(command, dir, d.platform, given, d.roots?.roots() ?? [], d.paths);
  return portable === undefined && workspace === undefined ? undefined : { ...(portable === undefined ? {} : { portable }), ...(workspace === undefined ? {} : { workspace }) };
}

/** `portableNowOf`, then `remember`, then its audit row (`commit`): a test helper (the answer path splits them, `approvals.ts`). */
export async function rememberAnswer(d: RememberDeps, a: Approval, decision: ApprovalDecision, scope: RememberScope, by: Principal): Promise<Remembered> {
  const r = remember(d, a, decision, scope, by, await portableNowOf(d, a, scope));
  r.commit();
  return r;
}

/**
 * The rule a `remember` asks for, written where its scope says (module docs). `looked`: what the
 * answer-time lookup found (`portableNowOf`); without its portable name a portable card is
 * refused `project`, and without its workspace a card named relative to the real workspace
 * remembers nothing: neither is looked up here on the event loop.
 */
export function remember(d: RememberDeps, a: Approval, decision: ApprovalDecision, scope: RememberScope, by: Principal, looked?: AnswerNow): Remembered {
  const portableNow = looked?.portable;
  // A card no rule could lift offers no remember (plan 7D/7E auto modes AM-2; `approvals.ts` refuses first).
  if (!rememberable(a)) throw notRememberable(a);
  // Only the scopes the card offers (module docs, #592, #672): `approvals.ts` refuses first.
  if (!scopesOf(a).includes(scope)) throw scopeRefused(a, scope);
  const command = commandOf(d, a, looked?.workspace);
  if (command === undefined && isObject(a.subject) && a.subject.workspace === "real") {
    throw finError("INVALID_REQUEST", "this approval's workspace did not resolve in time, so its file cannot be named to remember", { field: "remember", reason: "workspaceUnresolved" }, "answer without remember, or retry once the workspace's folder answers");
  }
  if (command === undefined) throw finError("INVALID_REQUEST", "this approval names no command to remember", { field: "remember", reason: "noCommand" }, "answer without remember");
  // At `project`, a portable card writes its portable name (module docs): that is what must be exact.
  const portable = scope === "project" ? cardPortable(a.subject, command) : undefined;
  // Exactly the card's command: one a rule cannot hold, holding a `*` (a rule would read it as a
  // glob and match more), or a bare tool name (`tool:Read`: every call of the tool, Batch M
  // review) is refused, so a remembered rule never breaks a layer or widens.
  if (portable === undefined && !exactlyRememberable(command)) {
    throw finError("INVALID_REQUEST", "this approval's command cannot be written as an exact rule", { field: "remember", reason: "notExact" }, "answer without remember, and add a rule by hand if you want one (`finisherd agent rules add`)");
  }
  const s = d.sessions.get(a.sessionId);
  if (s === undefined) throw finError("SESSION_NOT_FOUND", "the approval's session is gone", { sessionId: a.sessionId });
  const now = d.clock.now();
  const who = `${by.kind}:${by.id}`;
  const source = `approval:${a.id}`;
  // The `agent.rule.add` row is written by `commit`, once the answer is recorded (module docs, #751).
  const audited = (details: Record<string, string>) => {
    let done = false;
    return () => {
      if (done) return;
      done = true;
      d.audit.append({ kind: "agent.rule.add", principal: { kind: by.kind, id: by.id }, outcome: "ok", details: { rpc: "agent.approval.answer", ...details } });
    };
  };

  if (scope !== "project") {
    const rule = d.ruleStore.add({
      id: ulid(now),
      effect: decision,
      command,
      projectId: s.projectId,
      ...(scope === "session" ? { sessionId: s.id } : {}),
      source,
      createdBy: who,
      createdAt: now,
    }, decision === "allow" ? a.id : undefined);
    const commit = audited({ ...auditRule(rule.id), layer: "local", value: decision, projectId: s.projectId, ...(scope === "session" ? { sessionId: s.id } : {}), from: a.id });
    const listed: ListedRule = { ...rule, applies: true };
    return { rule: listed, undo: () => void d.ruleStore.remove(rule.id), commit };
  }

  const dir = d.dirOf(s.projectId);
  if (dir === undefined) throw finError("PROJECT_NOT_FOUND", "the session's project is not on this server", { projectId: s.projectId }, "open the project, or remember with projectLocal");
  // A portable card writes its portable name, still the one it was asked with (module docs), and
  // (#687 P5) a root's under the mapping it was looked up under, still the root's mapping now.
  const binding = portable === undefined || !isRootCommand(portable) ? undefined : bindingFor(d.roots?.roots() ?? [], portable);
  if (portable !== undefined && (portableNow?.name !== portable || portableNow.binding !== binding)) {
    // The other scopes only where the card offers them (a portable-only card offers none: its host path no rule can hold).
    const others = scopesOf(a).filter((x) => x !== "project");
    const other = others.length === 0 ? undefined : others.join(" or ");
    throw finError(
      "INVALID_REQUEST",
      `approval ${a.id}'s file is no longer ${portable} (moved or linked since it was asked, or it or the project folder did not answer in time): ${other === undefined ? "it cannot be remembered now" : `it can be remembered for ${other} only, not project`}`,
      { field: "remember", reason: "portableChanged", approval: a.id, scope },
      other === undefined ? "answer without remember" : `answer with remember ${other}, or without remember`,
    );
  }
  const stored = portable ?? command;
  const path = join(dir, REMEMBERED_FILE);
  const found = readFile(path);
  const before = found?.bytes;
  const id = ulid(now);
  const entry = { id, effect: decision, command: stored };
  const next = portable === undefined ? withRemembered(before, [entry], USE) : withRemembered(before, [], USE, [entry]);
  if (next.length > RULES_FILE_MAX) throw fileFull(USE, true);
  // The record first: a failed write takes it back, so an allow in the file always has its proof.
  if (decision === "allow") d.ruleStore.remembered({ ruleId: id, layer: "project", projectId: s.projectId, effect: "allow", command: stored, approvalId: a.id, createdAt: now, file: "remembered", ...(binding === undefined ? {} : { rootBinding: binding }) });
  try {
    replaceFile(path, next, found?.mode ?? NEW_MODE);
  } catch (e) {
    d.ruleStore.forget(s.projectId, id);
    throw e;
  }
  // It applies with any trust row of the project on this server (`trust.ts`, #678).
  const applies = d.ruleStore.trustOf(s.projectId) !== undefined;
  const listed: ListedRule = { id, effect: decision, command: stored, layer: "project", source: REMEMBERED_FILE, createdBy: who, createdAt: now, applies };
  return {
    rule: listed,
    ...(applies ? {} : { notice: NOTICE_UNTRUSTED }),
    // An answer refused after the write takes its own rule back out (module docs).
    undo: () => undoWrite(d, { projectId: s.projectId, path, id, before, next }),
    commit: audited({ ...auditRule(id), layer: "project", value: decision, projectId: s.projectId, from: a.id }),
  };
}

/** What an undo needs of the write it takes back. */
interface Written {
  readonly projectId: string;
  readonly path: string;
  /** The rule's id in the file. */
  readonly id: string;
  /** The file before the write (`undefined`: none), and the write. */
  readonly before: Buffer | undefined;
  readonly next: Buffer;
}

/** Takes the rule of `w` back out of the file (module docs). Best effort. */
function undoWrite(d: RememberDeps, w: Written): void {
  d.ruleStore.forget(w.projectId, w.id);
  let now: { bytes: Buffer; mode: number } | undefined;
  try {
    now = readFile(w.path);
  } catch {
    return;
  }
  if (now === undefined) return;
  const j = parsed(now.bytes);
  if (j === undefined) return;
  const less = withoutEntry(j, w.id);
  if (less === undefined) return;
  // Nothing in between: the previous bytes exactly (or no file). Else the file as it is, less the rule.
  const after = now.bytes.equals(w.next) ? w.before : encode(less);
  if (after === undefined) rmSync(w.path, { force: true });
  else replaceFile(w.path, after, now.mode);
}

/**
 * `agent.rules.remove` of a rule of `finisher.remembered.json` (#678 review): its entry (by id)
 * taken out (a whole rewrite, as `remember` writes it) and then its record forgotten (a
 * `remembered` record only), so it lifts nothing even if the line comes back. Nothing is forgotten
 * unless the entry was taken out, except when the file cannot be read whole (a newer version, not
 * rules, a link, unreadable): the file is left alone and the record forgotten all the same
 * (`forgotten`: forgetting only stops a lift), so the revocation sticks while pruning cannot run.
 * `removed: false` when the file holds no entry of that id; the id of a remembered rule of
 * `finisher.rules.json` (a remember before #678) is refused (`inRulesFile`: edit that file and
 * trust the project again, or `agent rules localize`).
 */
export function removeRemembered(d: Pick<RememberDeps, "dirOf" | "ruleStore">, projectId: string, id: string): { removed: boolean; forgotten?: true } {
  const dir = d.dirOf(projectId);
  if (dir === undefined) throw finError("PROJECT_NOT_FOUND", "no such project on this server", { projectId }, "open the project first");
  const use: RulesFileUse = { field: "id", instead: "", file: REMEMBERED_FILE };
  const path = join(dir, REMEMBERED_FILE);
  const record = d.ruleStore.fileOfRecord(projectId, id);
  let found: { bytes: Buffer; mode: number } | undefined;
  try {
    found = readRulesFile(path, use);
    // Validates the file as `remember` would write it (rules, this version) before changing it.
    if (found !== undefined) withRemembered(found.bytes, [], use);
  } catch (e) {
    if (record !== "remembered") throw e;
    d.ruleStore.forget(projectId, id);
    return { removed: false, forgotten: true };
  }
  const j = found === undefined ? undefined : parsed(found.bytes)!;
  // Out of `rules` or `portable` (#687 P1), every other key kept.
  const less = j === undefined ? undefined : withoutEntry(j, id);
  if (less === undefined) {
    if (record === "rules") {
      throw finError("INVALID_REQUEST", `rule ${id} is in finisher.rules.json, not ${REMEMBERED_FILE}`, { field: "id", reason: "inRulesFile", projectId }, "edit finisher.rules.json and trust the project again, or run `finisherd agent rules localize`");
    }
    return { removed: false };
  }
  replaceFile(path, encode(less), found!.mode);
  if (record === "remembered") d.ruleStore.forget(projectId, id);
  return { removed: true };
}
