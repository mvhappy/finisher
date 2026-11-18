// Jobs in the modes (plan 7G Task 13, Decision 18; OD6; spec §6.1): every mode holds
// `jobs.submit`, and a `plan` session's jobs are the read-only kinds only: perception
// (`media.look`, `media.listen`, `media.thumbs`, `media.waveform`), what perception may need
// (`media.proxy`, `media.pcm`, `media.probeDeep`) and the capability probe a look waits for first
// (`media.capabilities`, `media/caps.ts`: refusing it would leave the media adapter unpinned and
// fail the shared probe for every caller). `media.render`, `media.matteEncode` and every other
// kind need `draft` or `auto`.
//
// The check sits where every job is admitted: the job engine's submit (`jobs/submit.ts`) asks
// `agentJobPolicy` for each job an `agent` owner submits, so `jobs.submit` and every typed RPC
// that submits (`media.render`, `media.look`, `media.listen`, …) meet it alike. The chain asks
// it too, ahead of the scope escalations, for the RPCs that name their kind (`planRefusal`:
// `media.render`, `jobs.submit`), so a plan session's `media.render --out` is the mode's refusal,
// not a missing `project.write`, and nothing (a preflight, `PreRender`) runs first.
// A refusal is `MODE_FORBIDS {mode, command}` (exit 7), `command` the kind's registry name.
// An agent credential that is not a session's has no mode: its scopes bound it.
import type { FinError, FinRpcTag, JobOwner, Principal, Session } from "@finisher/contracts";
import { finError } from "../errors.ts";
import { commandsOf } from "./command-of.ts";

/** The kinds a `plan` session's jobs may be (module docs). */
export const PLAN_JOB_KINDS: ReadonlySet<string> = new Set([
  "media.look",
  "media.listen",
  "media.thumbs",
  "media.waveform",
  "media.proxy",
  "media.pcm",
  "media.probeDeep",
  "media.capabilities",
]);

/** The engine's admission check: a refusal for `owner`'s job of `kind`, or none. */
export type JobAdmission = (owner: JobOwner, kind: string) => FinError | undefined;

/** The registry name of the command a kind is (`media.render` → `render`); the kind itself when none names it. */
export function kindCommand(kind: string): string {
  return commandsOf(kind, {}).find((n) => !n.startsWith("rpc:")) ?? kind;
}

function modeForbids(mode: Session["mode"], kind: string): FinError {
  const command = kindCommand(kind);
  return finError("MODE_FORBIDS", `a ${mode} session cannot run ${command}: its jobs only read`, { mode, command, kind }, "Look and listen from plan; render from a draft or auto session.");
}

/** The refusal for `session`'s job of `kind`, or none. */
function refusal(session: Session | undefined, kind: string): FinError | undefined {
  return session?.mode === "plan" && !PLAN_JOB_KINDS.has(kind) ? modeForbids(session.mode, kind) : undefined;
}

/** [`JobAdmission`] over the agent sessions (`jobs/submit.ts` asks it for every `agent` owner's job). */
export function agentJobPolicy(sessions: { get(id: string): Session | undefined }): JobAdmission {
  return (owner, kind) => (owner.kind === "agent" ? refusal(sessions.get(owner.id), kind) : undefined);
}

/** The kind an RPC submits, when it names one: `media.render`'s, a `jobs.submit`'s `kind`. */
function rpcKind(tag: FinRpcTag, payload: unknown): string | undefined {
  if (tag === "media.render") return "media.render";
  if (tag !== "jobs.submit") return undefined;
  const kind = (payload as { kind?: unknown } | null)?.kind;
  return typeof kind === "string" ? kind : undefined;
}

/** The chain's ask of the same policy (stage 4, before the escalations): `principal`'s session, if any. */
export function planRefusal(tag: FinRpcTag, principal: Principal, payload: unknown, sessionOf: (p: Principal) => Session | undefined): FinError | undefined {
  const kind = rpcKind(tag, payload);
  return kind === undefined || principal.kind !== "agent" ? undefined : refusal(sessionOf(principal), kind);
}
