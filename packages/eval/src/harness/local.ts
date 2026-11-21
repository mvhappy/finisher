// The `local` variant (plan 7H owner decision 1): the built-in agent on the server's `local`
// preset, a model server on this machine (Ollama, LM Studio; in tests the loopback fake model
// server of `scripts/e2e/agent-model.mjs`). Zero cost: no key, no network. After each boot the
// endpoint is set as the owner sets it (`agent.local.set`, the console's challenge); the address
// is the owner's setting, never a record's.
import type { Harness } from "../drive.ts";
import { consoleCall } from "../server.ts";

export interface LocalOptions {
  /** The model server's base URL (`http://127.0.0.1:<port>/v1`); a resumed run may leave it out (the server keeps it). */
  readonly endpoint?: string;
  readonly model: string;
}

/** Only an address on this machine: the local preset never leaves it. */
export function checkLoopback(endpoint: string): void {
  let host: string;
  try {
    host = new URL(endpoint).hostname;
  } catch {
    throw new Error(`--local-endpoint ${JSON.stringify(endpoint)} is not a URL`);
  }
  if (!["127.0.0.1", "localhost", "[::1]", "::1"].includes(host)) throw new Error(`--local-endpoint must be on this machine (127.0.0.1, localhost or ::1), not ${host}`);
}

/** `local:<model>` → cli `local`, variant `builtin:<model>`. */
export function localHarness(o: LocalOptions): Harness {
  if (o.endpoint !== undefined) checkLoopback(o.endpoint);
  const endpoint = o.endpoint;
  return {
    cli: "local",
    variant: `builtin:${o.model}`,
    harness: "builtin",
    afterStart: async (server) => {
      if (endpoint !== undefined) await consoleCall(server, "agent.local.set", { endpoint });
    },
    startFields: () => ({ harness: "builtin", provider: "local", model: o.model }),
  };
}
