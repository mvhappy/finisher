// The user's own toolchains in a CLI session (owner answer O11, 2026-11-18, spec 7 §8.6.5): the
// session's `PATH` is the user's login `PATH` (`sandbox/login-path.ts`), then `finisherd`'s own
// entries it lacks, and its profile input reads, on top of the base toolchain, what fin-sandbox
// derives from that `PATH` and the home list (`sandboxUserToolchains`: install roots read-only,
// never the home, the project or a denied path). Every process of the sandbox gets both, the CLI
// and the commands it runs alike. Only on this host's own OS (a test's simulated OS keeps its
// input), and not on Windows, which has no login shell and whose rows wait.
import type { AgentInput } from "@finisher/core-types";
import { sandboxUserToolchains } from "@finisher/fin-node";
import { mergePath } from "../sandbox/login-path.ts";

export interface UserToolchainDeps {
  /** The user's login `PATH`, read once per server (`loginPathOnce`); absent: `finisherd`'s own. */
  readonly loginPath?: () => Promise<string | undefined>;
  /** The reads it adds (default: fin-node's `sandboxUserToolchains`; tests). */
  readonly userToolchains?: (input: AgentInput, path: readonly string[]) => string[];
}

/** `env` with the login `PATH` and `input` with the toolchain reads it adds (module docs). */
export async function withUserToolchains(
  env: Record<string, string>,
  input: AgentInput,
  deps: UserToolchainDeps,
  platform: NodeJS.Platform,
): Promise<{ readonly env: Record<string, string>; readonly input: AgentInput }> {
  if (platform === "win32" || platform !== process.platform) return { env, input };
  const path = mergePath(await deps.loginPath?.(), env.PATH);
  const next = path === undefined ? env : { ...env, PATH: path };
  const extra = (deps.userToolchains ?? sandboxUserToolchains)(input, (path ?? "").split(":"));
  return { env: next, input: { ...input, toolchains: [...new Set([...(input.toolchains ?? []), ...extra])] } };
}
