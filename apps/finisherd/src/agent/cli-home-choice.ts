// The CLI home each CLI harness runs on (#874, owner decision B): `agents.claudeCode.home` or
// `agents.codex.home`, else `finisherd`'s own `CLAUDE_CONFIG_DIR`/`CODEX_HOME`, else the login
// shell's (`sandbox/login-path.ts` `HOME_VARS`), else the CLI's default (`~/.claude` with
// `~/.claude.json`, `~/.codex`). The choice is handed on as the environment the CLI home code
// reads (`withCliHome`): `resolveCliHome`, `cliEnv` and the CLI-home guard (`cli-home-rule.ts`)
// work as before, on the chosen home. A relative value is refused (`chooseCliHome`).
import type { Harness } from "@finisher/contracts";
import { chooseCliHome, cliHomeHarness, resolveCliHome, withCliHome } from "./cli-home-core.ts";
import { claudeCodeSettings, codexSettings } from "./settings.ts";

type LoginHomes = () => Promise<Readonly<Partial<Record<string, string>>>>;

/** The login shell's home variables (the newest agent runtime's resolver, `wiring.ts`), newest last. */
const sources: LoginHomes[] = [];

/** Makes `source` the newest login-home source; the function it returns removes it alone. */
export function pushLoginHomesSource(source: LoginHomes): () => void {
  sources.push(source);
  return () => {
    const n = sources.lastIndexOf(source);
    if (n >= 0) sources.splice(n, 1);
  };
}

/** The harness's `agents.<harness>.home` (re-read at each use), when it has one. */
export function homeSetting(harness: Harness, serverData: string): string | undefined {
  if (harness === "claudeCode") return claudeCodeSettings(serverData).home;
  if (harness === "codex") return codexSettings(serverData).home;
  return undefined;
}

/**
 * `parent` with `harness`'s home variable set to the chosen home (module docs): what
 * `resolveCliHome` and `cliEnv` are given. Throws `PROVIDER_UNAVAILABLE {reason: relativeHome}`.
 */
export async function cliHomeParent(harness: Harness, serverData: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv, login: LoginHomes | undefined = sources.at(-1)): Promise<NodeJS.ProcessEnv> {
  if (!cliHomeHarness(harness, parent) || harness === "fake") return parent;
  const setting = homeSetting(harness, serverData);
  // Only read when nothing above it decides (the login read can take seconds the first time).
  const decided = setting !== undefined || (parent[harness === "codex" ? "CODEX_HOME" : "CLAUDE_CONFIG_DIR"] ?? "").trim() !== "";
  const homes = decided || login === undefined ? {} : await login().catch(() => ({}));
  return withCliHome(harness, parent, chooseCliHome(harness, platform, parent, { setting, login: homes }));
}

/**
 * The resolved home `harness` runs on now, `""` when it has none: detection keys its sign-in
 * answers and runs by it (review of e1c555581), so a home switched within `AUTH_TTL_MS` is read
 * anew, never answered from another home's.
 */
export async function cliHomeKey(harness: Harness, serverData: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv): Promise<string> {
  return (await resolveCliHome(harness, platform, await cliHomeParent(harness, serverData, platform, parent)))?.dir ?? "";
}

/**
 * The home `harness` is chosen on (module docs) when it is not the CLI's default, for the sign-in
 * commands to name (review of e1c555581): the variable's value, else `undefined`.
 */
export async function chosenHome(harness: "claudeCode" | "codex", serverData: string, platform: NodeJS.Platform, parent: NodeJS.ProcessEnv, login?: LoginHomes): Promise<string | undefined> {
  const name = harness === "codex" ? "CODEX_HOME" : "CLAUDE_CONFIG_DIR";
  const v = (await cliHomeParent(harness, serverData, platform, parent, login))[name];
  return v === undefined || v.trim() === "" ? undefined : v;
}
