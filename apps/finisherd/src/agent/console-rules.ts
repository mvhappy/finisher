// `finisherd agent rules ls|add|rm|localize` and `finisherd project trust <dir|id>` (sub-project 7B
// Decision 7): the owner's command rules from the console. Listing needs no terminal; adding
// and removing a `local` rule and trusting a project's `finisher.rules.json` are a person's,
// with a terminal and a confirmation (`confirmed`, owner decision of 2026-11-08): `y` to add a
// rule, the rule id's first 8 characters typed back to remove one, the project id's first 8
// characters to trust a project's files (what its rules allow, its agents may do; what its
// hooks run, runs on their events). `agent rules localize <dir|id>` (#672) lists the host-path
// rules this server wrote into the shared file and moves them to the project's local layer, the
// project id's first 8 characters typed back, the run bound to the file as listed
// (`expectedHash`), and this server's other remembered allows there to `finisher.remembered.json`
// (#678); `--dry-run` only lists, and needs no terminal. Own rules of a file not trusted as it is
// are listed, not moved: trust the project first. `project trust` also adopts the remembered
// allows other people wrote (#687 P2, `adopt.ts`), each listed in full before the confirmation,
// bound to the remembered file as listed (`expectedRememberedHash`, sent only when it was shown);
// `agent rules rm <id>` of an adopted one declines it on this server, the file left as it is.
// Both `agent rules ls` and `project trust` print what of `finisher.remembered.json` is skipped
// (`skippedLines`), a portable entry refused for its segment (#751) with its fix. A root line
// (`${folder:<id>}`, `${library:<id>}`, #687 P5) says when it applies to nothing here; the trust
// shows the root lines it adopts in their own block, each with its root's folder on this server,
// and binds them (`expectedRootsHash`, sent only when the listing gave `rootsHash`). It prints the
// project's `finisher.customise.json` (8I Task 8, `console-customise.ts`) with the profile it names
// expanded and the plugin settings it sets, and binds it (`expectedCustomiseHash`).
import type { ProjectCustomiseListing } from "@finisher/contracts";
import type { WireListedHook as ListedHook, WireListedRule as ListedRule, WireSavedPrompt as ListedSavedPrompt } from "./console-wire.ts";
import { type ConsoleConnection, consoleError, valueOf } from "../console/client.ts";
import { type CommandContext, withConnection } from "../console/commands/context.ts";
import { confirmed, proceed, requireTty, typeName } from "../console/confirm.ts";
import { has, one, onlyFlags, usage } from "../console/format.ts";
import { safe } from "../console/safe.ts";
import { HOOKS_FILE } from "../hooks/config.ts";
import { projectArg } from "./console.ts";
import { projectScopeWritable } from "./adopt.ts";
import { CUSTOMISE_FILE, customiseBlock } from "./console-customise.ts";
import { promptLine } from "./console-prompts.ts";
import { CONFLICTED_FIX, REMEMBERED_FILE } from "./remembered-file.ts";
import { COST_OVER_FLAG, unknownWhereEffect } from "./rules-unknown-where.ts";
import { isRootRule, isWorkspaceRule, rootHostForm, rootNote, rootTrustLine, WORKSPACE_TRUST_LINE, workspaceNote } from "./workspace-wording.ts";

const call = async <A>(c: ConsoleConnection, tag: string, payload: unknown) => valueOf<A>(await c.call(tag, payload));

const HOST_PATH_NOTE = { own: "  [host path: this server's, agent rules localize moves it]", foreign: "  [host path: not this server's]", none: "" } as const;

/** What adoption says of a remembered line (#687 P2). */
const adoptionNote = (r: ListedRule) =>
  r.remembered === true ? (r.origin === "adopt" ? "  [adopted: lifts a matching ask]" : "  [remembered: lifts a matching ask]")
  : r.adoptable === true ? "  [not adopted: run finisherd project trust]"
  : r.declined === true ? "  [declined on this server]"
  : "";

/**
 * The `where` conditions the server cannot evaluate yet, and what the rule does without them (#185):
 * `costOver` said in full; a name this console does not know (a later server's) said generically.
 */
const unknownWhereNote = (r: ListedRule) =>
  r.unknownWhere === undefined || r.unknownWhere.length === 0 ? "" : `  [${r.unknownWhere.map((n) => (n === "costOver" ? `costOver: ${unknownWhereEffect(r.effect)}` : `${safe(n)}: the server cannot evaluate it yet`)).join("; ")}]`;

export function ruleLine(r: ListedRule): string {
  const where = `${r.where === undefined ? "" : `  where ${safe(JSON.stringify(r.where))}`}${unknownWhereNote(r)}`;
  const scope = r.session !== undefined ? `  session ${r.session}` : r.projectId !== undefined ? `  project ${r.projectId}` : "";
  return `${r.id}  ${r.layer}  ${r.effect} ${safe(r.command)}${where}${scope}  (${safe(r.source)})${r.applies ? "" : "  [ignored: project not trusted]"}${workspaceNote(r.command)}${rootNote(r)}${adoptionNote(r)}${HOST_PATH_NOTE[r.hostPath ?? "none"]}${renameNote(r)}`;
}

/**
 * The adoption block of `project trust` (#687 P2): every remembered allow the trust adopts, line by
 * line (never a count alone), and the counts of those it does not (host paths or shell text; declined
 * here). Empty when there is nothing to say.
 */
export function adoptionBlock(rules: readonly ListedRule[], rootsHash?: string): { readonly text?: string; readonly adopting: number; readonly ids: readonly string[] } {
  const own = rules.filter((r) => r.source === REMEMBERED_FILE && r.effect === "allow");
  // Root lines only from a server that binds them (`rootsHash`, #687 P5).
  const adopting = own.filter((r) => r.adoptable === true && (rootsHash !== undefined || !isRootRule(r.command)));
  const declined = own.filter((r) => r.declined === true).length;
  const foreign = own.filter((r) => r.remembered !== true && r.adoptable !== true && r.declined !== true && !projectScopeWritable(r.command)).length;
  const unmapped = own.filter((r) => r.rootState === "unmapped" && r.remembered !== true && r.adoptable !== true && r.declined !== true).length;
  const ids = adopting.map((r) => r.id);
  if (adopting.length + declined + foreign + unmapped === 0) return { adopting: 0, ids };
  const not = `Not adopted: ${foreign} name host paths or shell text, ${declined} you removed earlier${unmapped === 0 ? "" : `, ${unmapped} name a folder or library not mapped here (\`finisherd folder map <id> <dir>\`, or a \`library.add\` request with that \`id\`)`}.`;
  if (adopting.length === 0) return { text: `Adopted with this trust: none.\n${not}`, adopting: 0, ids };
  const line = (r: ListedRule) => {
    const { adoptable: _, ...shown } = r;
    return `  ${ruleLine(shown)}`;
  };
  const roots = adopting.filter((r) => isRootRule(r.command));
  const rootBlock = roots.length === 0 ? [] : ["Of a linked folder or a library, each the one file there on this server (and on every server that maps the same id):", ...roots.map((r) => `${line(r)}${rootTrustLine(r)}`)];
  const head = [`Adopted with this trust: ${adopting.length} allows other people remembered (${REMEMBERED_FILE}).`, "Agents of this project then run exactly these without asking:", ...(adopting.some((r) => isWorkspaceRule(r.command)) ? [WORKSPACE_TRUST_LINE] : [])];
  const lines = adopting.filter((r) => !isRootRule(r.command)).map(line);
  return { text: [...head, ...lines, ...rootBlock, ...(declined + foreign + unmapped === 0 ? [] : [not])].join("\n"), adopting: adopting.length, ids };
}

/** What an old command name in a rule or hook means now (arch D54). */
export function renameNote(r: Pick<ListedRule, "renamed" | "oldNamesOnly">): string {
  if (r.renamed !== undefined) return `  [renamed: now ${safe(r.renamed.to)}${r.renamed.state === "retired" ? ", old name retired" : ""}]`;
  return r.oldNamesOnly === true ? "  [matches old names only]" : "";
}

/**
 * A project hook as `project trust` shows it: id, event, what it matches, the program it runs,
 * and what makes it weigh more: its own file, everyone's calls, a `fin` credential, its timeout
 * and what a failure answers.
 */
export function hookLine(h: ListedHook): string {
  const opt = (label: string, v: unknown) => (v === undefined ? "" : `  ${label} ${safe(String(v))}`);
  const extra = `${opt("file", h.path)}${opt("principals", h.principals)}${h.finCredential === true ? "  fin" : ""}${opt("timeout", h.timeoutS === undefined ? undefined : `${h.timeoutS}s`)}${opt("onTimeout", h.onTimeout)}`;
  return `${safe(h.id)}  ${h.event}${opt("match", h.match)}  run ${safe(JSON.stringify(h.argv ?? []))}${extra}  (${safe(h.source)})${h.applies ? "" : "  [not trusted]"}${renameNote(h)}`;
}

export async function agentRules(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  const [sub, ...more] = rest;
  if (sub === "ls" || sub === "list") return list(ctx, more);
  if (sub === "add") return add(ctx, more);
  if (sub === "rm") return remove(ctx, more);
  if (sub === "localize") return localize(ctx, more);
  return usage(sub === undefined ? "agent rules needs ls, add, rm or localize" : `unknown agent rules command: ${sub}`);
}

async function list(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "agent rules ls", ["project", "session", "json"]);
  if (rest.length > 0) usage("agent rules ls takes --project, --session and --json only");
  const project = one(ctx.args, "project");
  const session = one(ctx.args, "session");
  const payload = { ...(project === undefined ? {} : { projectId: await projectArg(project) }), ...(session === undefined ? {} : { sessionId: session }) };
  const r = await withConnection(ctx, (c) => call<{ rules: ListedRule[]; projectRules?: string; rememberedSkipped?: Skipped[] }>(c, "agent.rules.list", payload));
  if (has(ctx.args, "json")) {
    ctx.output.out(JSON.stringify(r));
    return 0;
  }
  if (r.projectRules !== undefined) ctx.output.out(`project rules (finisher.rules.json): ${r.projectRules}`);
  if (r.rules.length === 0) ctx.output.out("No command rules: every command is allowed within the credential's scopes.");
  for (const rule of r.rules) ctx.output.out(ruleLine(rule));
  for (const line of skippedLines(r.rememberedSkipped)) ctx.output.out(line);
  return 0;
}

/** An entry of `rememberedSkipped` as the server answers it (contracts `AgentRulesListSuccess`). */
type Skipped = { id?: string; reason: string; effect?: string; command?: string };

/**
 * A refused portable command with its root replaced by `<absolute path to the project>` (the deny
 * hint, #751 review); `${workspace}` by one session's folder there (#687 P4), exactly: a `*` would
 * cross `/` in a tool rule and deny more (#763), so the hint says to add it once for each session, and again for each session started later (#763 review).
 */
const hostForm = (command: string): string => rootHostForm(command.replace("${project}", "<absolute path to the project>").replace("${workspace}", "<absolute path to the project>/workspace/<session>"));

const REFUSED_WHY = "a path segment holds ':' or is a Windows device name";

/**
 * What of finisher.remembered.json is skipped (#678), for `agent rules ls` and the `project trust`
 * prompt: an entry, or the whole file. A conflicted file (#687 Q9) says how to fix it; a portable
 * entry refused for its segment (#751) says that it applies on no server, and how to fix it.
 */
export function skippedLines(skipped: readonly Skipped[] | undefined): string[] {
  return (skipped ?? []).map((k) => {
    const head = `skipped in finisher.remembered.json: ${k.id === undefined ? "the whole file" : safe(k.id)}`;
    if (k.reason === "refusedSegment" && k.id !== undefined && k.command !== undefined) {
      const rm = `\`finisherd agent rules rm ${safe(k.id)} --project <p>\``;
      return k.effect === "deny"
        ? `${head} (refusedSegment): deny ${safe(k.command)} does NOT apply on any server: ${REFUSED_WHY}. Remove the line with ${rm}, then rename the file, or deny its host path ${isWorkspaceRule(k.command) ? "in each session's workspace " : ""}on each server (\`finisherd agent rules add deny '${safe(hostForm(k.command))}' --project <p>\`${isWorkspaceRule(k.command) ? ", once for each session, and again for each session started later" : ""}).`
        : `${head} (refusedSegment): allow ${safe(k.command)} lifts nothing: ${REFUSED_WHY}. Remove the line with ${rm}; answer the card again and remember it for ${isWorkspaceRule(k.command) ? "this session (session)" : "this machine (projectLocal)"}.`;
    }
    return `${head} (${k.reason}${k.reason === "conflicted" ? `: ${CONFLICTED_FIX}` : ""})`;
  });
}

const whole = (flag: string, v: string | undefined) => {
  if (v === undefined) return undefined;
  if (!/^\d+$/.test(v)) usage(`--${flag} needs a whole number`);
  return Number(v);
};

async function add(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  // `where.costOver` has no per-call cost estimate yet (#185): said by name, not as an unknown flag.
  if (has(ctx.args, "cost-over")) usage(COST_OVER_FLAG);
  onlyFlags(ctx.args, "agent rules add", ["project", "session", "branch", "mode", "preset", "bytes-over", "minutes-over", "json"]);
  const [effect, command, ...more] = rest;
  if ((effect !== "allow" && effect !== "ask" && effect !== "deny") || command === undefined || more.length > 0) {
    usage("agent rules add needs allow, ask or deny and one command pattern", "For example: finisherd agent rules add deny 'plugin.*' --project <dir|id>");
  }
  const mode = one(ctx.args, "mode");
  if (mode !== undefined && !["plan", "draft", "auto"].includes(mode)) usage("--mode is plan, draft or auto");
  const opt = (flag: string, key: string, v: unknown = one(ctx.args, flag)) => (v === undefined ? {} : { [key]: v });
  const where = {
    ...opt("branch", "branch"),
    ...opt("mode", "mode"),
    ...opt("preset", "preset"),
    ...opt("bytes-over", "bytesOver", whole("bytes-over", one(ctx.args, "bytes-over"))),
    ...opt("minutes-over", "minutesOver", whole("minutes-over", one(ctx.args, "minutes-over"))),
  };
  const project = one(ctx.args, "project");
  const session = one(ctx.args, "session");
  const payload = {
    effect,
    command,
    ...(Object.keys(where).length === 0 ? {} : { where }),
    ...(project === undefined ? {} : { projectId: await projectArg(project) }),
    ...(session === undefined ? {} : { sessionId: session }),
  };
  requireTty(ctx.prompt, "agent rules add");
  const scope = session !== undefined ? `session ${session}` : project !== undefined ? `project ${payload.projectId}` : "every project";
  const { rule } = await withConnection(ctx, (c) =>
    confirmed<{ rule: ListedRule }>(c, ctx.prompt, `This adds a local rule: ${effect} ${command} for agent sessions of ${scope}.`, proceed, "agent.rules.add", payload),
  );
  ctx.output.out(has(ctx.args, "json") ? JSON.stringify({ rule }) : `Added ${ruleLine(rule)}`);
  return 0;
}

async function remove(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "agent rules rm", ["project"]);
  const [id, ...more] = rest;
  if (id === undefined || more.length > 0) usage("agent rules rm needs one rule id (agent rules ls lists them)");
  // A rule of the project's finisher.remembered.json (#678 review): this server's remembered allow
  // is found by its record; any other rule there is named with its project.
  const project = one(ctx.args, "project");
  const projectId = project === undefined ? undefined : await projectArg(project);
  requireTty(ctx.prompt, "agent rules rm");
  const what = projectId === undefined ? `rule ${id} (a local rule, or this server's remembered rule)` : `rule ${id} of project ${projectId}`;
  const { removed, forgotten, declined } = await withConnection(ctx, (c) =>
    confirmed<{ removed: boolean; forgotten?: boolean; declined?: boolean }>(c, ctx.prompt, `This removes ${what}.`, typeName("rule id's first 8 characters", id.slice(0, 8)), "agent.rules.remove", { id, ...(projectId === undefined ? {} : { projectId }) }),
  );
  // An adopted allow (#687 P2): declined here, the line left for everyone else.
  if (declined === true) ctx.output.out(`Rule ${id} no longer lifts on this server; stays in the file for others (\`rm ${id} --project <p>\` removes it for everyone).`);
  else if (forgotten === true) ctx.output.out(`Rule ${id} lifts nothing on this server any more; finisher.remembered.json cannot be read whole here and was left as it is (fix it to take the line out).`);
  else ctx.output.out(removed ? `Removed rule ${id}.` : `No such rule ${id}: nothing changed (a rule of finisher.remembered.json needs --project; other files are edited by hand).`);
  return 0;
}

type Localized = { movedRules: ListedRule[]; untrusted?: ListedRule[]; foreign: ListedRule[]; relocated?: ListedRule[]; conflicted?: ListedRule[]; rulesHash: string; rememberedHash?: string };
const rules = (n: number) => `${n} rule${n === 1 ? "" : "s"}`;

/** `finisherd agent rules localize <dir|id> [--dry-run] [--json]` (module docs). */
async function localize(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "agent rules localize", ["dry-run", "json"]);
  const [target, ...more] = rest;
  if (target === undefined || more.length > 0) usage("agent rules localize needs one project (its folder or id)");
  const projectId = await projectArg(target);
  const json = has(ctx.args, "json");
  const show = (r: Localized, done: boolean) => {
    if (json) return ctx.output.out(JSON.stringify(r));
    // An older server answers without `untrusted` or `relocated`.
    const relocated = r.relocated ?? [];
    const untrusted = r.untrusted ?? [];
    if (r.movedRules.length + relocated.length === 0) ctx.output.out(`Nothing to move${untrusted.length === 0 ? ": no rule of finisher.rules.json was remembered on this server" : ""}.`);
    if (r.movedRules.length > 0) ctx.output.out(`${done ? "Moved" : "Would move"} ${rules(r.movedRules.length)} to project ${projectId}'s local layer:`);
    for (const m of r.movedRules) ctx.output.out(`  ${ruleLine(m)}`);
    if (relocated.length > 0) ctx.output.out(`${done ? "Moved" : "Would move"} ${rules(relocated.length)} to finisher.remembered.json:`);
    for (const m of relocated) ctx.output.out(`  ${ruleLine(m)}`);
    if (untrusted.length > 0) ctx.output.out(`${rules(untrusted.length)} of this server's stay: the file is not trusted as it is (trust the project first, then run localize):`);
    for (const u of untrusted) ctx.output.out(`  ${ruleLine(u)}`);
    const conflicted = r.conflicted ?? [];
    if (conflicted.length > 0) ctx.output.out(`${rules(conflicted.length)} stay: finisher.remembered.json holds the same id with another rule (fix one of the files by hand):`);
    for (const c of conflicted) ctx.output.out(`  ${ruleLine(c)}`);
    if (r.foreign.length > 0) ctx.output.out(`${rules(r.foreign.length)} not this server's stay in the file (remove them by hand if no one needs them):`);
    for (const f of r.foreign) ctx.output.out(`  ${ruleLine(f)}`);
  };
  if (has(ctx.args, "dry-run")) {
    show(await withConnection(ctx, (c) => call<Localized>(c, "agent.rules.localize", { projectId, dryRun: true })), false);
    return 0;
  }
  requireTty(ctx.prompt, "agent rules localize");
  const r = await withConnection(ctx, async (c) => {
    const plan = await call<Localized>(c, "agent.rules.localize", { projectId, dryRun: true });
    const relocated = plan.relocated ?? [];
    if (plan.movedRules.length + relocated.length === 0) return plan;
    for (const m of [...plan.movedRules, ...relocated]) ctx.prompt.show(ruleLine(m));
    const where = [
      ...(plan.movedRules.length === 0 ? [] : [`${rules(plan.movedRules.length)} naming host paths into its local layer on this server`]),
      ...(relocated.length === 0 ? [] : [`${rules(relocated.length)} into finisher.remembered.json, which applies with any trust of the project`]),
    ].join(" and ");
    return confirmed<Localized>(
      c,
      ctx.prompt,
      `This moves the rules above out of project ${projectId}'s finisher.rules.json: ${where} (they keep lifting as before); the file is rewritten once, and its trust moves to the new file.`,
      typeName("project id's first 8 characters", projectId.slice(0, 8)),
      "agent.rules.localize",
      // What was shown: a file changed since is refused.
      { projectId, expectedHash: plan.rulesHash, ...(plan.rememberedHash === undefined ? {} : { expectedRememberedHash: plan.rememberedHash }) },
    );
  });
  show(r, true);
  return 0;
}

/** `finisherd project trust <dir|id>`: the project's rules file applies from now, as it is now. */
export async function projectTrust(ctx: CommandContext, target: string): Promise<number> {
  onlyFlags(ctx.args, "project trust", []);
  const projectId = await projectArg(target);
  requireTty(ctx.prompt, "project trust");
  const r = await withConnection(ctx, async (c) => {
    const { rules, rulesHash, rememberedHash, rememberedSkipped, rootsHash, projectCustomise } = await call<{ rules: ListedRule[]; rulesHash?: string; rememberedHash?: string; rememberedSkipped?: Skipped[]; rootsHash?: string; projectCustomise?: ProjectCustomiseListing }>(c, "agent.rules.list", { projectId });
    if (rulesHash === undefined) {
      throw consoleError("INVALID_REQUEST", `project ${projectId}'s finisher.rules.json cannot be read`, { projectId, reason: "unreadable" }, "fix or remove it, then trust the project again");
    }
    // The project's rules, then the remembered allows the trust adopts (#687 P2), each once.
    const file = rules.filter((x) => x.layer === "project" && x.adoptable !== true);
    for (const rule of file) ctx.prompt.show(ruleLine(rule));
    // Shown only with the remembered file's hash (an older server gives none): the trust binds what was shown.
    const adoption = rememberedHash === undefined ? { adopting: 0, ids: [] } : adoptionBlock(rules, rootsHash);
    if (adoption.text !== undefined) ctx.prompt.show(adoption.text);
    // What of the remembered file the trust does not take (#751: a refused line, said loudly).
    for (const line of skippedLines(rememberedSkipped)) ctx.prompt.show(line);
    // The project's saved prompts (prompts/*.json) are trusted as shown too, when every file loads.
    const saved = await call<{ prompts: ListedSavedPrompt[]; ignored?: ListedSavedPrompt[]; invalid?: unknown[]; promptsHash?: string }>(c, "agent.savedPrompt.list", { projectId });
    const own = [...saved.prompts.filter((p) => p.source === "project"), ...(saved.ignored ?? [])];
    for (const p of own) ctx.prompt.show(`${promptLine(p)}\n${p.template.split("\n").map((l) => `    ${safe(l)}`).join("\n")}`);
    const broken = (saved.invalid ?? []).some((b) => (b as { source: string }).source.startsWith("prompts/"));
    const promptsHash = broken ? undefined : saved.promptsHash;
    if (broken) ctx.output.err("finisherd: a prompt file does not load; its prompts stay untrusted (see `agent prompts --project`)");
    // The project's hooks (finisher.hooks.json, 7F): each with its event and the program it runs.
    const hooks = await call<{ hooks: ListedHook[]; hooksHash?: string; projectHooksReason?: string; projectHooksFiles?: string[] }>(c, "agent.hooks.list", { projectId });
    const ownHooks = hooks.hooks.filter((h) => h.layer === "project");
    for (const h of ownHooks) ctx.prompt.show(hookLine(h));
    // The trusted hash binds the scripts the hooks name too: an edit to one stops them all.
    const named = hooks.projectHooksFiles ?? [];
    if (named.length > 0) ctx.prompt.show(`The trust binds ${HOOKS_FILE} and the project files its hooks name: ${named.map(safe).join(", ")}`);
    const hooksBroken = hooks.hooksHash === undefined || hooks.projectHooksReason === "invalidHooks";
    const hooksHash = hooksBroken ? undefined : hooks.hooksHash;
    if (hooksBroken) ctx.output.err(`finisherd: ${HOOKS_FILE} or a file it names does not load; its hooks stay untrusted (fix it, then trust the project again)`);
    // The project file (8I Task 8): shown in full, its profile expanded; bound when it loads (an older server lists none).
    const customise = customiseBlock(projectCustomise);
    for (const block of customise.shown) ctx.prompt.show(block);
    if (customise.warn !== undefined) ctx.output.err(customise.warn);
    const alsoPrompts = promptsHash === undefined || own.length === 0 ? "" : ` and its ${own.length} saved prompts (prompts/*.json, above)`;
    // Hooks run their programs on agents' calls, and on people's too for `PreMerge`/`PostMerge` and `principals: all`.
    const people = ownHooks.some((h) => h.principals === "all" || h.event === "PreMerge" || h.event === "PostMerge") ? ", and some on people's calls too (PreMerge, PostMerge or principals all)" : "";
    const alsoHooks = hooksHash === undefined || ownHooks.length === 0 ? "" : ` and its ${ownHooks.length} hooks (${HOOKS_FILE} and the files it names, above: each runs its program on its event in agent sessions${people})`;
    const adopts = adoption.adopting === 0 ? "" : `, and this adopts the ${adoption.adopting} remembered allows above; remove one later with \`finisherd agent rules rm <id>\``;
    return confirmed<{ rulesHash: string; rulesTotal: number; promptsHash?: string; hooksHash?: string; customiseHash?: string; adoptedTotal?: number }>(
      c,
      ctx.prompt,
      `This trusts project ${projectId}'s finisher.rules.json as it is now (${file.length} rules above)${alsoPrompts}${alsoHooks}${customise.also}: they apply until a file changes${adopts}.`,
      typeName("project id's first 8 characters", projectId.slice(0, 8)),
      "agent.project.trust",
      // What was shown: a file changed since is refused.
      {
        projectId,
        expectedHash: rulesHash,
        ...(promptsHash === undefined ? {} : { expectedPromptsHash: promptsHash }),
        ...(hooksHash === undefined ? {} : { expectedHooksHash: hooksHash }),
        ...(customise.expected === undefined ? {} : { expectedCustomiseHash: customise.expected }),
        // The lines it showed as adopted: the trust adopts no other (#687 P2 re-check).
        ...(rememberedHash === undefined ? {} : { expectedRememberedHash: rememberedHash, expectedAdopt: adoption.ids, ...(rootsHash === undefined ? {} : { expectedRootsHash: rootsHash }) }),
      },
    );
  });
  const extra = (label: string, hash: string | undefined) => (hash === undefined || hash === "none" ? "" : `, ${label} ${hash}`);
  const adopted = r.adoptedTotal === undefined ? "" : `, adopted ${r.adoptedTotal}`;
  ctx.output.out(`Trusted project ${projectId}: ${r.rulesTotal} rules (${r.rulesHash})${extra("saved prompts", r.promptsHash)}${extra("hooks", r.hooksHash)}${extra(CUSTOMISE_FILE, r.customiseHash)}${adopted}.`);
  return 0;
}
