// The start-up approval of developer mode (sp8b plan Task 11, Decision 19; spec §5.5):
// `finisherd [serve] --plugin-dir <dir>` needs a person at an interactive terminal. The folder is
// validated, what it is and every permission it asks for are shown (each manifest string through
// `safe()`), with the high-risk and `PLUGINS_UNCONFINED` warnings first, and the person approves
// them for this run before the server starts: `y`, or the plugin's id typed back when any
// permission is high-risk (`net`, `secrets`, `media:file`, `hooks:modify`, …). Anything else
// starts nothing. The prompt writes to stderr: a serving finisherd keeps stdout empty.
//
// The folder is the developer's and may change while the person reads (#437): after the answer it
// is loaded again, and a plugin that changed (its real path or its validated manifest) is shown
// again under a line saying so and asked again; activation in `serve` loads it once more and asks
// through the same approval. At most `DEV_SCREENS` screens per start, both places together.
//
// Residual (as every console confirmation, `confirm.ts`): a program driving a pseudo-terminal
// passes the terminal check; sub-project 7's sandbox closes it for agents.
import { existsSync } from "node:fs";
import type { CommandContribution } from "@finisher/core-types";
import { permissionRisks } from "@finisher/fin-node";
import { type ApprovedDevPlugin, type DevPlugin, DevRefusal, devDataDir, devUnconfined, legacyDevDataDir, loadDevPlugin, sameDevPlugin } from "../plugins/host/dev.ts";
import type { SandboxWarning } from "../sandbox/status.ts";
import { ConsoleError, consoleError } from "./client.ts";
import { ask, proceed, requireTty, typeName } from "./confirm.ts";
import { exitCodeOf } from "@finisher/contracts/errors";
import { permissionText } from "./plugin-render.ts";
import { type Prompt, ttyPrompt } from "./prompt.ts";
import { safe } from "./safe.ts";

/** The flag, as the console names it. */
export const PLUGIN_DIR_FLAG = "--plugin-dir";

/** Screens one start shows at most, the console's and activation's together (#437). */
export const DEV_SCREENS = 3;

/** The line above a screen that shows a plugin again because it changed (no manifest text). */
export const DEV_CHANGED = "!! THE PLUGIN'S MANIFEST CHANGED AFTER IT WAS SHOWN. Read it again:";

/** What the screen needs besides the plugin: the warning, and whether its data folder exists. */
export interface DevScreen {
  readonly unconfined: SandboxWarning | undefined;
  /** `plugins/pdata/@dev/<name>/` (or the older `plugins/data/…`) from an earlier run, when it exists. */
  readonly existingData?: string | undefined;
}

/** What the person reads before approving `dev` (loud warnings first). */
export function devPluginLines(dev: DevPlugin, { unconfined, existingData }: DevScreen): string[] {
  const m = dev.manifest;
  const lines = [
    "!! DEVELOPER PLUGIN — THIRD-PARTY CODE, HIGH RISK",
    `   ${safe(m.id)} ${safe(m.version)} is code from ${safe(dev.dir)}. It runs with your rights on this`,
    "   computer, for this run only, unsigned and never re-checked. Agents and MCP clients cannot reach it.",
    "",
  ];
  if (unconfined !== undefined) lines.push(`!! ${unconfined.code}`, `   ${unconfined.message}`, `   ${unconfined.fix}`, "");
  lines.push(`${safe(m.id)} ${safe(m.version)} by ${safe(m.publisher.name)}, licence ${safe(m.license)}`);
  const commands: ReadonlyArray<CommandContribution> = m.contributes?.commands ?? [];
  if (commands.length > 0) lines.push(`Commands: ${commands.map((c) => safe(c.name)).join(", ")}`);
  const permissions = m.permissions ?? [];
  if (permissions.length === 0) lines.push("Permissions: none");
  else {
    lines.push(`Permissions (${permissions.length}), granted until this server stops:`);
    const risks = permissionRisks(permissions);
    permissions.forEach((p, i) => lines.push(`  [${safe(risks[i])}] ${permissionText(p)}`));
  }
  if (existingData !== undefined) lines.push(`Existing plugin data will be visible to it: ${safe(existingData)}`);
  return lines;
}

/** Whether approving `dev` needs its id typed back: any of its permissions is high-risk. */
export const highRisk = (dev: DevPlugin): boolean => permissionRisks(dev.manifest.permissions ?? []).includes("high");

/**
 * The developer plugin of `pluginDir`, served from `serverData`, once the person approved it on
 * `prompt` (the terminal by default), or `undefined` without the flag. Throws
 * `CONSOLE_NEEDS_TTY` without a terminal, the validation's `FinError` for a folder that is not a
 * developer plugin (or is, holds or sits in server data), and `CONFIRMATION_REQUIRED` when declined
 * (`devManifestChanging` when it was still changing after `DEV_SCREENS` screens). The answer's
 * `reapprove` asks again at activation, on the same prompt and budget.
 */
export async function approveDevPlugin(pluginDir: string | undefined, serverData: string, prompt?: Prompt, unconfined = devUnconfined): Promise<ApprovedDevPlugin | undefined> {
  if (pluginDir === undefined) return undefined;
  const asked = prompt ?? ttyPrompt(process.stdin, process.stderr);
  requireTty(asked, PLUGIN_DIR_FLAG);
  let screens = 0;
  // Shows `shown` until the person approves a plugin that a load after their answer still finds.
  const confirm = async (load: () => Promise<DevPlugin>, first: DevPlugin, changed: boolean): Promise<DevPlugin> => {
    for (let shown = first, again = changed; ; again = true) {
      if (screens >= DEV_SCREENS) {
        throw consoleError("CONFIRMATION_REQUIRED", "the plugin's manifest kept changing while you were asked, so nothing was started", { tag: PLUGIN_DIR_FLAG, reason: "devManifestChanging" }, "Finish editing the plugin's manifest, then start the server again.");
      }
      screens++;
      const id = String(shown.manifest.id);
      const data = [devDataDir(serverData, id), legacyDevDataDir(serverData, id)].find((d) => existsSync(d));
      const lines = devPluginLines(shown, { unconfined: unconfined(), existingData: data });
      await ask(asked, (again ? [DEV_CHANGED, ...lines] : lines).join("\n"), highRisk(shown) ? typeName("plugin's id", id) : proceed, PLUGIN_DIR_FLAG);
      const now = await load();
      if (sameDevPlugin(now, shown)) return now;
      shown = now;
    }
  };
  const dev = await confirm(() => loadDevPlugin(pluginDir, serverData), await loadDevPlugin(pluginDir, serverData), false);
  return { ...dev, serverData, reapprove: (changed) => confirm(() => loadDevPlugin(changed.dir, serverData), changed, true) };
}

/** `start`'s report of a failed server start, when developer mode's activation refused it (#437): its exit code. */
export function devRefusedAtStart(e: unknown, write?: (text: string) => void): number | undefined {
  return e instanceof DevRefusal ? devRefused(e, write) : undefined;
}

/** Writes why the start was refused (`finisherd: CODE: message`, its fix) and answers the exit code; a `DevRefusal` (activation's) alike. */
export function devRefused(e: unknown, write: (text: string) => void = (t) => void process.stderr.write(t)): number {
  if (e instanceof DevRefusal) return devRefused(e.refusal, write);
  const f = e instanceof ConsoleError ? e.error : (e as { code?: unknown; message?: unknown; fix?: unknown; class?: unknown });
  const code = typeof f.code === "string" ? f.code : "INTERNAL";
  write(`finisherd: ${safe(code)}: ${safe(typeof f.message === "string" ? f.message : String(e))}\n`);
  if (typeof f.fix === "string") write(`finisherd: fix: ${safe(f.fix)}\n`);
  return exitCodeOf(code, f.class);
}
