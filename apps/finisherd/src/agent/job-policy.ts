// Jobs in the modes (plan 7G Task 13, Decision 18; OD6; spec §6.1): every mode holds
// `jobs.submit`, and a `plan` session's jobs are the read-only kinds only: perception
// (`media.look`, `media.listen`, `media.thumbs`, `media.waveform`) and what perception may need
// (`media.proxy`, `media.pcm`, `media.probeDeep`), and transcription (`plugin.analyze`, owner
// 2026-11-27); the capability probe a look waits for is the
// server's own job (`media/caps.ts`). `media.render`, `media.matteEncode` and every other kind
// need `draft` or `auto`. A job the plugin host submits for the session (`via`, of kind
// `plugin.hook` or `plugin.command`) is admitted as before 7G: only the host sets `via`
// (`jobs.submit` never passes one), and its rights (invoker ∩ grants) bound what it does. Any
// other kind meets the mode, `via` or not (defence in depth).
//
// The check sits where every job is admitted: the job engine's submit (`jobs/submit.ts`) asks
// `agentJobPolicy` for each job an `agent` owner submits, so `jobs.submit` and every typed RPC
// that submits (`media.render`, `media.look`, `media.listen`, `plugin.file.run`, …) meet it alike.
// The chain asks it too, ahead of the scope escalations, for the RPCs that name their kind
// (`planRefusal`: `media.render`, `plugin.file.run`, `jobs.submit`), so a plan session's
// `media.render --out` or `plugin.file.run` is the mode's refusal, not a missing `project.write`,
// and nothing (a preflight, `PreRender`, file staging) runs first.
// A refusal is `MODE_FORBIDS {mode, command}` (exit 7), `command` the kind's registry name.
// `workspace.gc` (7G Task 11) is a plan session's `MODE_FORBIDS` here too: it deletes files; and
// `models.fetch` (owner, 2026-11-27): plan mode never downloads a model.
// An agent credential that is not a session's has no mode: its scopes bound it.
import { type FinError, type FinRpcTag, isAgentSession, type Principal, type Session } from "@finisher/contracts";
import { finError } from "../errors.ts";
import type { JobAdmission } from "../jobs/api.ts";
import { ANALYZE_KIND } from "../jobs/kinds/analyze.ts";
import { COMMAND_KIND } from "../jobs/kinds/plugin.command.ts";
import { FILE_KIND } from "../jobs/kinds/plugin.file.ts";
import { HOOK_KIND } from "../jobs/kinds/plugin.hook.ts";
import { commandsOf } from "./command-of.ts";
import { egressAdmission } from "./egress-authorization.ts";

/** The kinds a `plan` session's jobs may be (module docs). */
export const PLAN_JOB_KINDS: ReadonlySet<string> = new Set([
  "media.look",
  "media.listen",
  "media.thumbs",
  "media.waveform",
  "media.proxy",
  "media.pcm",
  "media.probeDeep",
  // Transcription is plan-mode perception (owner, 2026-11-27); its job reads only `ready` models, and
  // a plan session's `analysis.run` never starts a download (`analysis/run.ts` `needModels`).
  ANALYZE_KIND,
]);

/** The registry name of the command a kind is (`media.render` → `render`); the kind itself when none names it. */
export function kindCommand(kind: string): string {
  return commandsOf(kind, {}).find((n) => !n.startsWith("rpc:")) ?? kind;
}

function modeForbids(mode: Session["mode"], kind: string): FinError {
  const command = kindCommand(kind);
  return finError("MODE_FORBIDS", `a ${mode} session cannot run ${command}: its jobs only read`, { mode, command, kind }, "Look, listen and transcribe from plan; render or run file commands from a draft or auto session.");
}

/** The kinds the plugin host submits for a session (`via`): admitted past the mode (module docs). */
const HOSTED_KINDS: ReadonlySet<string> = new Set([HOOK_KIND, COMMAND_KIND]);

/** The refusal for `session`'s job of `kind`, or none. */
function refusal(session: Session | undefined, kind: string): FinError | undefined {
  return session?.mode === "plan" && !PLAN_JOB_KINDS.has(kind) ? modeForbids(session.mode, kind) : undefined;
}

/**
 * [`JobAdmission`] over the agent sessions (`jobs/submit.ts` asks it for every owner's
 * job): the mode's refusal, then a plugin job of an agent's or an MCP client's without its egress check
 * (`egress-authorization.ts` `egressAdmission`, 8J Task 4 review).
 */
export function agentJobPolicy(sessions: { get(id: string): Session | undefined }): JobAdmission {
  return (owner, job) => (!isAgentSession(owner) || (job.via !== undefined && HOSTED_KINDS.has(job.kind)) ? undefined : refusal(sessions.get(owner.id), job.kind)) ?? egressAdmission(owner, job);
}

/** The kind an RPC submits, when it names one: `media.render`'s, `plugin.file.run`'s, a `jobs.submit`'s `kind`. */
function rpcKind(tag: FinRpcTag, payload: unknown): string | undefined {
  if (tag === "media.render") return "media.render";
  if (tag === "plugin.file.run") return FILE_KIND;
  if (tag !== "jobs.submit") return undefined;
  const kind = (payload as { kind?: unknown } | null)?.kind;
  return typeof kind === "string" ? kind : undefined;
}

/** `workspace.gc` deletes (7G Task 11): a `plan` session's is the mode's refusal, dry run or not (`fin workspace ls` reads). */
function gcRefusal(session: Session | undefined): FinError | undefined {
  if (session?.mode !== "plan") return undefined;
  return finError("MODE_FORBIDS", "a plan session cannot run workspace.gc: it deletes files", { mode: session.mode, command: "workspace.gc" }, "List the workspace with fin workspace ls; gc from a draft or auto session, or ask a person (finisherd workspace gc).");
}

/** `models.fetch` downloads (owner, 2026-11-27): never a `plan` session's. */
function fetchRefusal(session: Session | undefined): FinError | undefined {
  if (session?.mode !== "plan") return undefined;
  return finError("MODE_FORBIDS", "a plan session cannot run models.fetch: plan mode never downloads models", { mode: session.mode, command: "models.fetch" }, "List the models with fin models ls; a draft or auto session, or the user (the models UI), fetches them.");
}

/** The chain's ask of the same policy (stage 4, before the escalations): `principal`'s session, if any. */
export function planRefusal(tag: FinRpcTag, principal: Principal, payload: unknown, sessionOf: (p: Principal) => Session | undefined): FinError | undefined {
  if (tag === "workspace.gc") return isAgentSession(principal) ? gcRefusal(sessionOf(principal)) : undefined;
  if (tag === "models.fetch") return isAgentSession(principal) ? fetchRefusal(sessionOf(principal)) : undefined;
  const kind = rpcKind(tag, payload);
  return kind === undefined || !isAgentSession(principal) ? undefined : refusal(sessionOf(principal), kind);
}
