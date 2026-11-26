// Persistent status warnings of the agent runtime (owner decision F2; spec §8.9, §15), on
// `agent.session.start`'s answer, in `agent.providers`, in `server.status` and at start. They
// come from the one sandbox status source (`sandbox/status.ts`, plan 7C Decision 23): while the
// `agent` profile is not enforced on this host (not yet ready on this OS, or Landlock off),
// agent tools run as the user and a tool can read `local.key` and authenticate as `local`, so
// the session's scopes, branch and path reach constrain only tools that use `FIN_CREDENTIAL`
// as they should. While the user's login `PATH` could not be read (`LOGIN_PATH_UNREAD`, owner
// answer O11, `sandbox/login-path.ts`), sessions run with the server's own `PATH`: that warns too.
import type { AgentWarning } from "@finisher/contracts";
import { loginPathWarning } from "../sandbox/login-path.ts";
import { currentSandboxStatus, sandboxWarnings, type SandboxStatus } from "../sandbox/status.ts";

/** The agent runtime's warnings now: the `agent` profile's, if it is not enforced, then the login `PATH`'s. */
export function agentWarnings(status: SandboxStatus = currentSandboxStatus()): AgentWarning[] {
  const login = loginPathWarning();
  return [...sandboxWarnings(status, ["agent"]), ...(login === undefined ? [] : [login])];
}

/**
 * A session's warnings: the runtime's, and its own sandbox's when the server's do not hold it
 * (review 7D-2 S-a: the CLI's home not granted, owner question O5, while the profile is enforced).
 */
export function sessionWarnings(sandbox: { readonly warning?: AgentWarning } | undefined, status: SandboxStatus = currentSandboxStatus()): AgentWarning[] {
  const all = agentWarnings(status);
  const own = sandbox?.warning;
  const same = (w: AgentWarning) => own !== undefined && w.code === own.code && JSON.stringify(w.details) === JSON.stringify(own.details);
  return own === undefined || all.some(same) ? all : [...all, own];
}
