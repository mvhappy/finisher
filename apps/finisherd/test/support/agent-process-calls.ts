// The three calls a person's console makes to answer an approval, as any process holding
// `console.key` could make them (plan 7D/7E auto modes, Task AM-Q6): prove `console`, ask for a
// confirmation code, answer the approval with it, and mint a WebSocket ticket. No vitest here:
// `agent-process-child.ts` runs it in an agent's stand-in process, the test in its own.
import { connectProved, type Exit, keyOf, type NdjsonClient, ok, prove, type ServerInfo } from "./ndjson-client.ts";

export interface ProcessArgs {
  readonly info: ServerInfo;
  readonly serverData: string;
  readonly approvalId: string;
  /** What the stand-in's command does: the calls on a socket of its own, or on one a child connected and left (review B1). */
  readonly mode?: "command" | "handoff";
}

/** `over`: a client on a connection opened elsewhere (proved here as `console`). */
export async function confirmedCalls(a: ProcessArgs, over?: NdjsonClient): Promise<{ challenge: Exit; answer: Exit; ticket: Exit }> {
  const c = over ?? (await connectProved({ info: a.info, serverData: a.serverData }, "console"));
  if (over !== undefined) ok(await prove(over, a.info, keyOf(a.serverData, "console"), "console"));
  try {
    const challenge = await c.call("console.challenge", {});
    const code = challenge.ok ? (challenge.value as { code: string }).code : "none";
    const answer = await c.call("agent.approval.answer", { id: a.approvalId, decision: "deny", challenge: code });
    const ticket = await c.call("auth.ticket", { ttlS: 30 });
    return { challenge, answer, ticket };
  } finally {
    await c.close();
  }
}
