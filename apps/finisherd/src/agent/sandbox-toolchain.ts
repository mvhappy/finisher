// The user's own toolchains in a CLI session (owner answer O11, 2026-11-18, spec 7 §8.6.5): the
// session's `PATH` is the user's login `PATH` (`sandbox/login-path.ts`), then `finisherd`'s own
// entries it lacks, and its profile input reads, on top of the base toolchain, what fin-sandbox
// derives from that `PATH` and the home list (`sandboxUserToolchains`: install roots read-only,
// never the home, the project or a denied path). Every process of the sandbox gets both, the CLI
// and the commands it runs alike. A `PATH` entry that is a link outside every granted root is
// written as where it leads when a grant holds that (review S4): the grants name links resolved,
// and under the launcher's namespace a link outside them is not there. `VOLTA_HOME` and
// `ASDF_DATA_DIR` name the user's volta or asdf root when a grant is that root (re-review S2): the
// session's processes have a `HOME` of their own, where the shims would look. Only on this host's
// own OS (a test's simulated OS keeps its input), and not on Windows, which has no login shell and
// whose rows wait.
import { realpath, stat } from "node:fs/promises";
import { finError } from "../errors.ts";
import type { AgentInput } from "@finisher/core-types";
import { sandboxUserToolchains } from "@finisher/fin-node";
import { join } from "node:path";
import { mergePath, secretFile, secretFilesOf } from "../sandbox/login-path.ts";
import { TOOLCHAIN_ROOT_ENV } from "./sandbox-env.ts";
import { realPathNative } from "../real-path.ts";

export interface UserToolchainDeps {
  /** The user's login `PATH` (the server's `loginPathResolver`); absent or `undefined`: `finisherd`'s own. */
  readonly loginPath?: () => Promise<string | undefined>;
  /** The secret files the login shell named (`SOPS_AGE_KEY_FILE`, #189), denied to the session. */
  readonly loginSecrets?: () => readonly string[];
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
  // The named secret files, as given and where their links lead, join the deny list first, so no
  // grant below holds one (`agent_deny_read`).
  // The login shell's, and `finisherd`'s own (the read may have failed); each as given and where
  // its links lead, resolved off the event loop (#530).
  const given = [...(deps.loginSecrets?.() ?? []), ...secretFilesOf(process.env)];
  const resolved = await Promise.all(given.map((f) => realpath(f).catch(() => undefined)));
  const namedSecrets = [...given, ...resolved].map((f) => (f === undefined ? undefined : secretFile(f))).filter((f): f is string => f !== undefined);
  // Landlock grants inodes and Seatbelt the other path: a secret with a second hard link could be
  // read through a granted name, so it refuses the sandbox (fail closed, re-check 4 of #189).
  for (const f of new Set(namedSecrets)) {
    const links = await stat(f).then((s) => s.nlink).catch(() => 1);
    if (links > 1) {
      throw finError("SANDBOX_UNAVAILABLE", `the secret file ${f} has ${links} hard links; Finisher cannot deny its other names`, {
        profile: "agent",
        os: platform === "darwin" ? "macos" : platform,
        need: "a secret file with one link (copy it in place of the hard link, or remove the other names)",
      });
    }
  }
  const secrets = [...new Set([...(input.secretFiles ?? []), ...namedSecrets])];
  if (secrets.length > 0) input = { ...input, secretFiles: secrets };
  const extra = (deps.userToolchains ?? sandboxUserToolchains)(input, (path ?? "").split(":"));
  const toolchains = [...new Set([...(input.toolchains ?? []), ...extra])];
  const named = path === undefined ? undefined : pathThroughGrants(path, toolchains);
  // volta's, asdf's, elan's and rustup's shims and proxies find the user's root, which the grants
  // hold, through these variables, not the session's `HOME`.
  const roots: Record<string, string> = {};
  for (const [k, rel] of Object.entries(TOOLCHAIN_ROOT_ENV)) {
    const r = input.home === undefined ? undefined : realOrUndefined(join(input.home, rel));
    if (r !== undefined && toolchains.includes(r)) roots[k] = r;
  }
  return { env: { ...(named === undefined ? env : { ...env, PATH: named }), ...roots }, input: { ...input, toolchains } };
}

/** `path` with each link outside every root of `granted` written as where it leads, when a root holds that; each entry once. */
export function pathThroughGrants(path: string, granted: readonly string[], real: (p: string) => string | undefined = realOrUndefined): string {
  const held = (p: string) => granted.some((g) => p === g || p.startsWith(g.endsWith("/") ? g : `${g}/`));
  const entries = path.split(":").map((e) => {
    if (e === "" || held(e)) return e;
    const r = real(e);
    return r !== undefined && r !== e && held(r) ? r : e;
  });
  return [...new Set(entries)].join(":");
}

function realOrUndefined(p: string): string | undefined {
  try {
    return realPathNative(p);
  } catch {
    return undefined;
  }
}
