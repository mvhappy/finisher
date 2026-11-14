// A Codex instance's start-up exchange (plan 7E Task 10; Decisions 4, 8, 10, 12, 17): everything
// the adapter asks of a new `app-server` before the instance takes a turn. Every method is free
// (no `turn/start`, no login; `rpc.ts` refuses any method off its allow-list).
//
// `initialize {clientInfo, capabilities: {experimentalApi: true}}` (the `dynamicTools` need it) ·
// `initialized` · `config/read {includeLayers: true}` and `configRequirements/read` as sent ·
// `skills/list`, `hooks/list`, `plugin/installed`, `mcpServerStatus/list`, `app/installed` ·
// `model/list` (paged: Decision 10's per-instance list) · then `thread/start` with the plan's
// parameters, or `thread/resume` with `threadResumeParams`. The answers are the instance's facts
// (`InstanceFacts`), which the session's gate checks before anything reaches the runtime.
//
// - A `thread/start` refusal naming `dynamicTools` is `PROVIDER_VERSION {missing: "dynamicTools"}`.
// - A `thread/resume` of a thread the home has no rollout of (Task 0: `-32600 "no rollout found
//   for thread id <id>"`) is `PROVIDER_EXITED {reason: "transcriptLost"}` with 7D's fix text.
import type { FinError } from "@finisher/contracts";
import { Effect } from "effect";
import { finError } from "../../errors.ts";
import { type CliModel, discoverCodexModels } from "../catalogue/cli-models.ts";
import type { Closed, ThreadResumeParams } from "./generated/protocol.ts";
import type { CodexLaunch } from "./launch.ts";
import { type InstanceFacts, threadStartRefused } from "./probe-check.ts";
import type { CodexRpc } from "./rpc.ts";

/** How Finisher's sessions name themselves to Codex (`initialize.clientInfo`; the probe says `probe`). */
export const SESSION_CLIENT = { name: "finisher", version: "session" } as const;

export interface Handshake {
  readonly facts: InstanceFacts;
  readonly threadId: string;
  readonly models: readonly CliModel[];
}

const run = <A>(e: Effect.Effect<A, FinError>): Promise<A> =>
  Effect.runPromise(Effect.result(e)).then((r) => {
    if (r._tag === "Failure") throw r.failure;
    return r.success;
  });

/** Whether `e` is Codex's answer to resuming a thread it has no rollout of (Decision 17, Task 0). */
export function transcriptLost(e: FinError): boolean {
  const rpc = (e.details as { reason?: unknown; rpcError?: { message?: unknown } } | null) ?? null;
  return e.code === "PROVIDER_PROTOCOL" && rpc?.reason === "rpcError" && typeof rpc.rpcError?.message === "string" && /no rollout found/.test(rpc.rpcError.message);
}

const lost = (threadId: string) =>
  finError("PROVIDER_EXITED", "Codex has no transcript of this session to resume", { harness: "codex", reason: "transcriptLost", threadId }, "end this session and start a new one");

/**
 * The exchange over `rpc` for one instance of `plan` whose `CODEX_HOME` is `codexHome`
 * (`home.ts`); `resume` resumes that thread instead of starting one. Throws the first failure.
 */
export async function handshake(rpc: CodexRpc, plan: CodexLaunch, o: { readonly codexHome: string; readonly resume?: Closed<ThreadResumeParams> }): Promise<Handshake> {
  const initialize = await run(rpc.request("initialize", { clientInfo: SESSION_CLIENT, capabilities: { experimentalApi: true } }));
  await run(rpc.notify("initialized"));
  const config = (await run(rpc.requestRaw("config/read", { includeLayers: true }))).raw;
  const requirements = (await run(rpc.requestRaw("configRequirements/read", undefined))).raw;
  const cwds = [plan.startParams.cwd!];
  const lists = {
    skills: await run(rpc.request("skills/list", { cwds })),
    hooks: await run(rpc.request("hooks/list", { cwds })),
    plugins: await run(rpc.request("plugin/installed", {})),
    mcpServers: await run(rpc.request("mcpServerStatus/list", {})),
    apps: await run(rpc.request("app/installed", {})),
  };
  const models = await discoverCodexModels((_m, p) => run(rpc.request("model/list", p)));
  const resume = o.resume;
  const thread =
    resume === undefined
      ? await run(rpc.request("thread/start", plan.startParams).pipe(Effect.mapError(threadStartRefused)))
      : await run(rpc.request("thread/resume", resume).pipe(Effect.mapError((e) => (transcriptLost(e) ? lost(resume.threadId) : e))));
  return { facts: { initialize, config, requirements, ...lists, thread, codexHome: o.codexHome }, threadId: thread.thread.id, models };
}
