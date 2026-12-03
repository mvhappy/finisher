// `finisherd plugin search|info|ls|install|update|rm|enable|disable|agents|project` (plan 8A Task 12b; spec §5.3,
// Decisions 19–21): the owner's plugin lifecycle. Reading needs no terminal. Everything that
// changes something needs one, and installs and updates go: `plugin.plan` (nothing runs; the plan
// is staged and checked) → the plan printed with its risks → the owner answers `y` (or, for
// third-party code, types the plugin's id back) → `plugin.install {planId, digest, accept}` with a
// fresh `console.challenge` code the console fetches itself. Removing with `--purge-data` deletes
// the plugin's data, so it takes the plugin's id typed back too. The digest is the one the server printed, so the owner approves exactly
// what was staged. "Agents may call this plugin unasked" (8J Task 2) is the plan's tick, given as
// `--agents allow|ask` and sent only when the plan offers it; `plugin agents` changes it later.
// `plugin project set <projectId> <id> on|off` (8I Task 11b) is a person's own per-project switch;
// off stops the plugin's hooks for the project too, so one that guards a blocking event (the
// server's `plugin.project.list` says `blockingHooks`) takes its id typed back.
import type { InstallPlan } from "@finisher/core-types";
import type { BundledAsksMore, InstalledRow, PluginInfoResult, PluginInstallSuccess, PluginProjectEntry, PluginProjectList, PluginSearchResult } from "@finisher/contracts";
import { ConsoleError, consoleError, valueOf } from "./client.ts";
import { ask, confirmed, proceed, requireTty, typeName, withChallenge } from "./confirm.ts";
import type { CommandContext } from "./commands/context.ts";
import { withConnection } from "./commands/context.ts";
import { has, one, onlyFlags, usage } from "./format.ts";
import { bundledAsksMoreText, infoLines, installedLine, listingLines, loopLines, pendingLines, renderPlan, widens } from "./plugin-render.ts";
import { safe } from "./safe.ts";
import type { ConsoleConnection } from "./client.ts";
import { verifiedBy } from "../plugins/provenance.ts";

const ID = /^@[a-z0-9][a-z0-9-]{1,38}\/[a-z0-9][a-z0-9-]{1,63}$/;
const VERSION = /^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/;

export async function plugin(ctx: CommandContext): Promise<number> {
  const [sub, ...rest] = ctx.args.words;
  switch (sub) {
    case "search":
      return search(ctx, rest);
    case "info":
      return info(ctx, rest);
    case "ls":
      return ls(ctx, rest);
    case "install":
      return install(ctx, rest, false);
    case "update":
      return install(ctx, rest, true);
    case "rm":
      return rm(ctx, rest);
    case "enable":
    case "disable":
      return setEnabled(ctx, sub, rest);
    case "agents":
      return agents(ctx, rest);
    case "project":
      return project(ctx, rest);
    default:
      return usage(sub === undefined ? "plugin needs a command" : `unknown plugin command: ${sub}`);
  }
}

function idOf(text: string | undefined, command: string): string {
  if (text === undefined || !ID.test(text)) usage(`${command} takes a plugin id such as @publisher/name`);
  return text;
}

/** `@publisher/name` or `@publisher/name@1.2.3`. */
function idAndVersion(command: string, rest: ReadonlyArray<string>, versionAllowed: boolean): { id: string; version?: string } {
  const [arg, ...more] = rest;
  if (arg === undefined || more.length > 0) usage(`${command} takes one plugin id`);
  const at = arg.lastIndexOf("@");
  if (at <= 0) return { id: idOf(arg, command) };
  const version = arg.slice(at + 1);
  if (!versionAllowed) usage(`${command} takes a plugin id without a version`);
  if (!VERSION.test(version)) usage(`${version} is not a version such as 1.2.3`);
  return { id: idOf(arg.slice(0, at), command), version };
}

async function search(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "plugin search", ["kind", "registry", "json"]);
  if (rest.length > 1) usage("plugin search takes one search text");
  const kind = one(ctx.args, "kind");
  if (kind !== undefined && kind !== "content" && kind !== "code") usage("--kind is content or code");
  const registry = one(ctx.args, "registry");
  const query = { ...(rest[0] === undefined ? {} : { text: rest[0] }), ...(kind === undefined ? {} : { kind }), ...(registry === undefined ? {} : { registry }) };
  const hits = await withConnection(ctx, async (c) => valueOf<PluginSearchResult>(await c.call("plugin.search", query)));
  if (has(ctx.args, "json")) ctx.output.out(JSON.stringify(hits));
  else if (hits.length === 0) ctx.output.out("No plugins found. Registries are searched as of their last refresh: `finisherd registry refresh`.");
  else for (const line of hits.flatMap(listingLines)) ctx.output.out(line);
  return 0;
}

async function info(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "plugin info", ["json"]);
  const { id } = idAndVersion("plugin info", rest, false);
  const r = await withConnection(ctx, async (c) => valueOf<PluginInfoResult>(await c.call("plugin.info", { id })));
  if (has(ctx.args, "json")) ctx.output.out(JSON.stringify(r));
  else for (const line of infoLines(r.id, r.installed, r.registries)) ctx.output.out(line);
  return 0;
}

interface PluginList {
  plugins: InstalledRow[];
  bundled?: { integrity: string; plugins: Array<{ id: string; version: string; ok: boolean; code?: string; asksMore?: BundledAsksMore }> };
  problems?: Array<{ id: string; version: string; reason: string }>;
}

async function ls(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "plugin ls", ["json"]);
  if (rest.length > 0) usage("plugin ls takes no arguments");
  const list = await withConnection(ctx, async (c) => valueOf<PluginList>(await c.call("plugin.list", {})));
  if (has(ctx.args, "json")) ctx.output.out(JSON.stringify(list));
  else {
    if (list.plugins.length === 0) ctx.output.out("No plugins installed.");
    for (const p of list.plugins) for (const line of [installedLine(p), ...pendingLines(p), ...loopLines(p)]) ctx.output.out(line);
    for (const b of verifiedBy.shippedChecks(list)) {
      if (!b.ok) ctx.output.out(`!! ${safe(b.id)} ${safe(b.version)}: ${safe(b.code ?? "its files do not match this build")}`);
      else if (b.asksMore !== undefined) ctx.output.out(bundledAsksMoreText({ id: b.id, version: b.version, asksMore: b.asksMore }));
    }
    for (const p of list.problems ?? []) ctx.output.out(`!! ${safe(p.id)} ${safe(p.version)}: ${safe(p.reason)}; it was switched off`);
  }
  return 0;
}

/** `REGISTRY_AMBIGUOUS` is a question for the person: which registry? (exit 2, like any missing argument). */
function askForRegistry(e: ConsoleError): ConsoleError {
  const d = (e.error.details ?? {}) as { id?: string; reason?: string; registry?: string; registries?: string[] };
  if (d.reason === "rootChanged") {
    return consoleError(
      "USAGE",
      `registry ${safe(d.registry ?? "?")}, which ${safe(d.id ?? "this plugin")} was installed from, now has another root: it is not the same registry`,
      { reason: "rootChanged", registry: d.registry },
      "Check the registry you trust, then say which one to take the update from with --registry <id>.",
    );
  }
  return consoleError(
    "USAGE",
    `${d.registries?.length ?? "several"} registries list ${safe(d.id ?? "this plugin")}: ${(d.registries ?? []).map(safe).join(", ")}`,
    { reason: "ambiguous", registries: d.registries ?? [] },
    "Say which one with --registry <id>.",
  );
}

async function plan(c: ConsoleConnection, ctx: CommandContext, request: Record<string, unknown>, downgrade: boolean): Promise<InstallPlan> {
  try {
    return downgrade
      ? await confirmed<InstallPlan>(c, ctx.prompt, `This plans a DOWNGRADE of ${String(request.id)} to ${String(request.version)}. Nothing is installed until you approve the plan.`, proceed, "plugin.plan", request)
      : valueOf<InstallPlan>(await c.call("plugin.plan", request));
  } catch (e) {
    throw e instanceof ConsoleError && e.error.code === "REGISTRY_AMBIGUOUS" ? askForRegistry(e) : e;
  }
}

async function install(ctx: CommandContext, rest: ReadonlyArray<string>, update: boolean): Promise<number> {
  const command = update ? "plugin update" : "plugin install";
  onlyFlags(ctx.args, command, update ? ["registry", "allow-downgrade", "auto-update", "no-auto-update", "accept-copyleft", "agents"] : ["registry", "auto-update", "accept-copyleft", "agents"]);
  const { id, version } = idAndVersion(command, rest, true);
  const registry = one(ctx.args, "registry");
  const downgrade = has(ctx.args, "allow-downgrade");
  if (downgrade && version === undefined) usage("--allow-downgrade needs the exact version: plugin update <id>@<version> --allow-downgrade");
  if (has(ctx.args, "auto-update") && has(ctx.args, "no-auto-update")) usage("--auto-update and --no-auto-update contradict each other");
  const autoUpdate = has(ctx.args, "auto-update") ? true : has(ctx.args, "no-auto-update") ? false : undefined;
  const agentsFlag = one(ctx.args, "agents");
  if (agentsFlag !== undefined && agentsFlag !== "allow" && agentsFlag !== "ask") usage("--agents is allow or ask");
  requireTty(ctx.prompt, command);
  const request = {
    id,
    ...(version === undefined ? {} : { version }),
    ...(registry === undefined ? {} : { registry }),
    ...(update ? { update: true } : {}),
    ...(downgrade ? { allowDowngrade: true } : {}),
  };
  const done = await withConnection(ctx, async (c) => {
    const p = await plan(c, ctx, request, downgrade);
    // A plan holds one of the maker's few slots (`TOO_MANY_PLANS`) and its staged files until it
    // is installed or expires: every way out of here but a finished install gives it up (review M3).
    let finished = false;
    try {
      const shown = renderPlan(p);
      for (const line of shown.lines) ctx.prompt.show(line);
      if (update && !widens(p) && p.action === "update") ctx.prompt.show("This update asks for nothing the installed version did not.");
      if (shown.copyleft && !has(ctx.args, "accept-copyleft")) {
        throw consoleError("USAGE", "this plugin is under copyleft terms: nothing was installed", { reason: "copyleft" }, "Read the licence, then run the command again with --accept-copyleft.");
      }
      // Like `fin`, the tick goes only to a plan that offers it: the server refuses it otherwise.
      const offered = p.agentAccess?.offered === true;
      if (agentsFlag !== undefined && !offered) ctx.prompt.show(`--agents does not apply: ${safe(p.plugin.id)} holds neither net nor secrets, so agents call it as any other plugin.`);
      const agentsUnasked = offered && agentsFlag !== undefined ? agentsFlag === "allow" : undefined;
      const accepting = shown.thirdPartyCode ? ", and accepts the risk of its third-party code above" : "";
      // Untouched, a kept unasked is named too: the person approves it again with this update.
      const kept = offered && p.agentAccess?.current === true && p.agentAccess.reset !== true;
      const ticking = agentsUnasked === undefined ? (kept ? ", and agents keep calling it without asking you" : "") : agentsUnasked ? ", and lets agents call it without asking you" : ", and has agents ask you before calling it";
      await ask(ctx.prompt, `This ${p.action}s ${safe(p.plugin.id)} ${safe(p.plugin.version)}, exactly as the plan above${accepting}${ticking}.`, shown.thirdPartyCode ? typeName("plugin's id", p.plugin.id) : proceed, "plugin.install");
      const body = {
        planId: p.planId,
        digest: p.digest,
        accept: { ...(shown.copyleft ? { copyleft: true } : {}), ...(shown.thirdPartyCode ? { thirdPartyCode: true } : {}), ...(agentsUnasked === undefined ? {} : { agentsUnasked }) },
        ...(autoUpdate === undefined ? {} : { autoUpdate }),
      };
      // The answer as sent: the installed row is `installed` on the wire (#571).
      const result = await withChallenge<typeof PluginInstallSuccess.Encoded>(c, "plugin.install", body);
      finished = true;
      return result;
    } finally {
      if (!finished) await c.call("plugin.discard", { planId: p.planId }).catch(() => undefined); // best effort: it expires anyway
    }
  });
  const row = done.installed;
  const did = done.action === "install" ? "Installed" : done.action === "update" ? "Updated" : "Downgraded";
  ctx.output.out(`${did} ${safe(row.id)} ${safe(row.version)}${row.enabled ? " (enabled)" : " (switched off: this version of Finisher cannot run code plugins yet)"}.`);
  if (row.autoUpdate) ctx.output.out("It updates itself when a refresh finds a newer version that asks for nothing more.");
  return 0;
}

async function rm(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "plugin rm", ["purge-data"]);
  const { id } = idAndVersion("plugin rm", rest, false);
  const purge = has(ctx.args, "purge-data");
  requireTty(ctx.prompt, "plugin rm");
  await withConnection(ctx, (c) =>
    confirmed(c, ctx.prompt, `This removes ${id} and its files${purge ? ", and deletes the data it stored" : "; the data it stored is kept"}.`, purge ? typeName("plugin's id", id) : proceed, "plugin.remove", { id, ...(purge ? { purgeData: true } : {}) }),
  );
  ctx.output.out(`Removed ${id}.`);
  return 0;
}

/** `plugin enable [--project <projectId>]` (8J Task 1: ends that project's crash loop alone), `plugin disable`. */
async function setEnabled(ctx: CommandContext, sub: "enable" | "disable", rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, `plugin ${sub}`, sub === "enable" ? ["project"] : []);
  const { id } = idAndVersion(`plugin ${sub}`, rest, false);
  const projectId = sub === "enable" ? one(ctx.args, "project") : undefined;
  requireTty(ctx.prompt, `plugin ${sub}`);
  const what = projectId === undefined ? `This ${sub}s ${id} on this server.` : `This ends ${id}'s crash loop in project ${safe(projectId)}.`;
  const { installed: row } = await withConnection(ctx, (c) =>
    confirmed<{ installed: InstalledRow }>(c, ctx.prompt, what, proceed, `plugin.${sub}`, { id, ...(projectId === undefined ? {} : { projectId }) }),
  );
  ctx.output.out(projectId === undefined ? `${safe(row.id)} is now ${row.enabled ? "enabled" : "disabled"}.` : `${safe(row.id)}'s crash loop in project ${safe(projectId)} has ended: it runs there again.`);
  return 0;
}

/** `plugin agents <id> allow|ask` (8J Task 2): whether agents may call a plugin holding `net` or `secrets` without asking. */
async function agents(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "plugin agents", []);
  const [arg, answer, ...more] = rest;
  if (more.length > 0 || (answer !== "allow" && answer !== "ask")) usage("plugin agents takes a plugin id and allow or ask");
  const { id } = idAndVersion("plugin agents", arg === undefined ? [] : [arg], false);
  const unasked = answer === "allow";
  requireTty(ctx.prompt, "plugin agents");
  const what = unasked ? `This lets agents call ${id} without asking you.` : `This has agents ask you before calling ${id}.`;
  await withConnection(ctx, (c) => confirmed<{ installed: InstalledRow }>(c, ctx.prompt, what, proceed, "plugin.agents.set", { id, unasked }));
  ctx.output.out(unasked ? `Agents may now call ${id} without asking you.` : `Agents now ask you before calling ${id}.`);
  return 0;
}

/** `plugin project set <projectId> <id> on|off` (8I Task 11b): a person's own switch of a plugin for one project. */
async function project(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "plugin project", []);
  const [sub, projectId, arg, answer, ...more] = rest;
  if (sub !== "set") return usage(sub === undefined ? "plugin project needs a command: set" : `unknown plugin project command: ${sub}`);
  if (projectId === undefined || more.length > 0 || (answer !== "on" && answer !== "off")) usage("plugin project set takes a project id, a plugin id and on or off");
  const id = idOf(arg, "plugin project set");
  const enabled = answer === "on";
  requireTty(ctx.prompt, "plugin project set");
  const set = await withConnection(ctx, async (c) => {
    // Whether it guards a blocking event, as the server sees it now: then off is typed back.
    const listed = valueOf<PluginProjectList>(await c.call("plugin.project.list", { projectId }));
    const guards = listed.plugins.find((p) => p.id === id)?.blockingHooks === true;
    const where = `project ${safe(projectId)}`;
    const what = enabled
      ? `This switches ${id} back on for ${where} (the server's switch and the other terms still apply).`
      : guards
        ? `This switches ${id} off for ${where}: its commands and content are hidden there, and its hooks stop there too, including a handler that guards a blocking event.`
        : `This switches ${id} off for ${where}: its commands, content and hooks stop there.`;
    await ask(ctx.prompt, what, !enabled && guards ? typeName("plugin's id", id) : proceed, "plugin.project.set");
    const body = { projectId, id, enabled, ...(!enabled && guards ? { confirm: id } : {}) };
    try {
      return await withChallenge<{ pluginProject: PluginProjectEntry }>(c, "plugin.project.set", body);
    } catch (e) {
      // An update added a guard since the list: the server asks for the id typed back, once.
      if (!(e instanceof ConsoleError && e.error.code === "CONFIRMATION_REQUIRED" && (e.error.details as { reason?: unknown } | undefined)?.reason === "blockingHooks" && body.confirm === undefined)) throw e;
      await ask(ctx.prompt, `${id} now guards a blocking event: switching it off for ${where} stops that guard there too.`, typeName("plugin's id", id), "plugin.project.set");
      return withChallenge<{ pluginProject: PluginProjectEntry }>(c, "plugin.project.set", { ...body, confirm: id });
    }
  });
  const entry = set.pluginProject;
  ctx.output.out(`${safe(entry.id)} is now ${enabled ? "on" : "off"} for project ${safe(projectId)}${entry.offered ? "." : `; it is not offered there (${entry.narrowedBy.map((n) => n.by).join(", ")}).`}`);
  return 0;
}
