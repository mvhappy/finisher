// `finisherd agent start|ls|show|prompt|steer|interrupt|resume|end|rollback|watch|approve|delete|providers`
// (plan 7A Task 12; sub-project 7 §3.5): the owner's agent sessions from the console. Driving and
// reading sessions needs no terminal (they are `agent.run`/`agent.read`, as `fin` has them);
// answering an approval and deleting a session are a person's, with a terminal and a confirmation
// (`confirmed`, owner decision of 2026-11-08): a `y` to answer an approval, the session id's first
// 8 characters typed back to delete one. Text for people, `--json` for scripts; errors as the console prints them.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";
import type { AgentWarning } from "@finisher/contracts";
import type { WireApproval as Approval, WireNode as Node, WireRun as Run, WireSession as Session, WireWatchItem as WatchItem } from "./console-wire.ts";
import { projectIdIn } from "../chain/resolve.ts";
import { type ConsoleConnection, consoleError, valueOf } from "../console/client.ts";
import { parseDuration } from "../console/commands/agent.ts";
import { type CommandContext, withConnection } from "../console/commands/context.ts";
import { confirmed, proceed, requireTty, typeName } from "../console/confirm.ts";
import { all, type Args, has, one, onlyFlags, usage } from "../console/format.ts";
import { safe } from "../console/safe.ts";
import { moneyText, notRememberable } from "./approvals/index.ts";
import { rememberable, scopeRefused } from "./remember-scopes.ts";
import { rawOf } from "./tool-call.ts";
import { rootReach, workspaceReach } from "./workspace-wording.ts";

export const SESSION_COMMANDS = new Set(["start", "ls", "list", "show", "prompt", "steer", "interrupt", "resume", "end", "rollback", "watch", "approve", "delete", "providers"]);

const ULID = /^[0-9A-HJKMNP-TV-Za-hjkmnp-tv-z]{26}$/;
const STATUSES = new Set(["starting", "idle", "running", "waitingApproval", "interrupted", "ended"]);

/** A project id, or the id a project folder's `finisher.project.json` names. */
export async function projectArg(value: string): Promise<string> {
  if (ULID.test(value)) return value;
  const id = await projectIdIn(resolve(value));
  if (id === undefined) usage(`${value} is neither a project id nor a project folder`, "Pass the project's folder or its id.");
  return id;
}

const call = async <A>(c: ConsoleConnection, tag: string, payload: unknown) => valueOf<A>(await c.call(tag, payload));

export async function agentSessions(ctx: CommandContext, sub: string, rest: ReadonlyArray<string>): Promise<number> {
  switch (sub) {
    case "start":
      return start(ctx, rest);
    case "ls":
    case "list":
      return list(ctx, rest);
    case "show":
      return show(ctx, rest);
    case "prompt":
    case "steer":
      return send(ctx, sub, rest);
    case "interrupt":
    case "resume":
    case "end":
      return control(ctx, sub, rest);
    case "rollback":
      return rollback(ctx, rest);
    case "watch":
      return watch(ctx, rest);
    case "approve":
      return approve(ctx, rest);
    case "delete":
      return remove(ctx, rest);
    default:
      return providers(ctx, rest);
  }
}

function idOf(command: string, rest: ReadonlyArray<string>, more = false): string {
  const [id] = rest;
  if (id === undefined || (!more && rest.length > 1)) usage(`agent ${command} needs one session id (agent ls lists them)`);
  return id;
}

/** `5`, `2.50` (USD) as micros. */
function usdMicros(flag: string, v: string): number {
  if (!/^\d+(\.\d{1,6})?$/.test(v)) usage(`--${flag} needs an amount in USD such as 5 or 2.50`);
  return Math.round(Number(v) * 1_000_000);
}

/** `200000`, `200k`, `2m` as a count. */
function count(flag: string, v: string): number {
  const m = /^(\d+)([kKmM]?)$/.exec(v);
  if (m === null) usage(`--${flag} needs a whole number such as 200000, 200k or 2m`);
  return Number(m[1]) * ({ "": 1, k: 1_000, m: 1_000_000 } as const)[(m[2] ?? "").toLowerCase() as "" | "k" | "m"];
}

function warn(ctx: CommandContext, warnings: ReadonlyArray<{ code: string; message: string; fix?: string }> | undefined): void {
  for (const w of warnings ?? []) {
    ctx.output.err(`finisherd: warning: ${safe(w.code)}: ${safe(w.message)}`);
    if (w.fix !== undefined) ctx.output.err(`finisherd: fix: ${safe(w.fix)}`);
  }
}

export function sessionLine(s: Session): string {
  const parts = [s.id, s.status, s.roleId ?? s.role, s.mode, `${s.provider}/${s.model}`, `project ${s.projectId}`];
  if (s.rootBranch !== undefined) parts.push(`branch ${s.rootBranch}`);
  if (s.title !== undefined) parts.push(JSON.stringify(safe(s.title)));
  return parts.join("  ");
}

async function start(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "agent start", ["project", "model", "role", "mode", "base", "title", "prompt", "prompt-file", "budget-usd", "budget-tokens", "provider", "harness", "json"]);
  if (rest.length > 0) usage("agent start takes flags only (the prompt goes in --prompt or --prompt-file)");
  const project = one(ctx.args, "project");
  if (project === undefined) usage("agent start needs --project <dir|id>");
  const promptText = one(ctx.args, "prompt");
  const promptFile = one(ctx.args, "prompt-file");
  if (promptText !== undefined && promptFile !== undefined) usage("give --prompt or --prompt-file, not both");
  const mode = one(ctx.args, "mode");
  if (mode !== undefined && !["plan", "draft", "auto"].includes(mode)) usage("--mode is plan, draft or auto");
  const provider = one(ctx.args, "provider");
  if (provider !== undefined && provider !== "openrouter" && provider !== "local") usage("--provider is openrouter or local");
  let prompt = promptText;
  if (promptFile !== undefined) {
    try {
      prompt = readFileSync(resolve(promptFile), "utf8");
    } catch {
      usage(`cannot read ${promptFile}`);
    }
  }
  const usd = one(ctx.args, "budget-usd");
  const tokens = one(ctx.args, "budget-tokens");
  const budget = { ...(usd === undefined ? {} : { moneyMicros: usdMicros("budget-usd", usd) }), ...(tokens === undefined ? {} : { tokens: count("budget-tokens", tokens) }) };
  const opt = (flag: string, key: string) => (one(ctx.args, flag) === undefined ? {} : { [key]: one(ctx.args, flag) });
  const payload = {
    projectId: await projectArg(project),
    ...opt("model", "model"),
    ...opt("role", "role"),
    ...opt("mode", "mode"),
    ...opt("base", "base"),
    ...opt("title", "title"),
    ...opt("provider", "provider"),
    ...opt("harness", "harness"),
    ...(prompt === undefined || prompt.trim() === "" ? {} : { prompt }),
    ...(Object.keys(budget).length === 0 ? {} : { budget }),
  };
  const r = await withConnection(ctx, (c) => call<{ sessionInfo: Session; runInfo?: Run; warnings?: { code: string; message: string; fix?: string }[] }>(c, "agent.session.start", payload));
  warn(ctx, r.warnings);
  if (has(ctx.args, "json")) ctx.output.out(JSON.stringify(r));
  else {
    ctx.output.out(`Started agent session ${r.sessionInfo.id}: ${sessionLine(r.sessionInfo)}`);
    ctx.output.out(r.runInfo === undefined ? `Give it work with: finisherd agent prompt ${r.sessionInfo.id} <text>` : `Run ${r.runInfo.id} started. Follow it with: finisherd agent watch ${r.sessionInfo.id}`);
  }
  return 0;
}

async function list(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "agent ls", ["project", "status", "json"]);
  if (rest.length > 0) usage("agent ls takes --project, --status and --json only");
  const status = one(ctx.args, "status");
  if (status !== undefined && !STATUSES.has(status)) usage(`--status is one of ${[...STATUSES].join(", ")}`);
  const project = one(ctx.args, "project");
  const q = { ...(project === undefined ? {} : { projectId: await projectArg(project) }), ...(status === undefined ? {} : { status }) };
  const sessions = await withConnection(ctx, async (c) => {
    const all: Session[] = [];
    for (let cursor: string | undefined; ; ) {
      const page = await call<{ sessions: Session[]; next?: string }>(c, "agent.session.list", { ...q, limit: 200, ...(cursor === undefined ? {} : { cursor }) });
      all.push(...page.sessions);
      if (page.next === undefined || all.length >= 1000) return all;
      cursor = page.next;
    }
  });
  if (has(ctx.args, "json")) ctx.output.out(JSON.stringify({ sessions }));
  else if (sessions.length === 0) ctx.output.out("No agent sessions.");
  else for (const s of sessions) ctx.output.out(sessionLine(s));
  return 0;
}

/** One node as a line for a person (`agent watch`, `agent show --nodes`). */
export function nodeLine(n: Omit<Node, "session">): string {
  const p = (n.payload ?? {}) as Record<string, unknown>;
  const text = (v: unknown, max = 500) => {
    const s = typeof v === "string" ? v : JSON.stringify(v ?? null);
    return safe(s.length > max ? `${s.slice(0, max)}…` : s);
  };
  const large = n.blobRef === undefined ? undefined : `(large: ${n.blobRef.slice(0, 12)}…)`;
  const body = (() => {
    // A tool call: the provider's form (`raw`); a large one's input is in its blob (#322).
    const raw = n.kind === "toolCall" ? rawOf(n.payload) : undefined;
    if (raw !== undefined) return `${text(raw.tool, 64)} ${raw.input === undefined && large !== undefined ? large : text(raw.input, 300)}`;
    if (large !== undefined) return large;
    switch (n.kind) {
      case "userMessage":
        return `${p.trigger === "steer" ? "steer" : "you"}: ${text(p.text)}`;
      case "assistantMessage": {
        const blocks = Array.isArray(p.blocks) ? (p.blocks as { type?: unknown; text?: unknown }[]) : [];
        const said = blocks.filter((b) => b?.type === "text" && typeof b.text === "string").map((b) => b.text as string);
        return text(said.length > 0 ? said.join(" ") : p);
      }
      case "reasoning":
        return text(p.text ?? p.summary ?? "(reasoning)");
      case "toolResult":
        return `${p.ok === true ? "ok" : "failed"} ${text(p.output, 300)}`;
      case "error":
        return `${text(p.code, 64)}: ${text(p.message)}`;
      case "summary":
        return `summary (${text(p.prompt, 32)}): ${text(p.text)}`;
      default:
        return text(p, 300);
    }
  })();
  return `#${n.seq} ${n.kind}  ${body}${n.rolledBack === true ? "  (rolled back)" : ""}`;
}

/**
 * How a waiting approval is answered, for a person: `approve <id> allow|deny`, but a budget card
 * of the server's daily money cap, which no answer raises, names the next UTC day instead (as the
 * refusal's fix does, `budget-card.ts`).
 */
export function answerHint(a: Approval): string {
  const daily = a.kind === "budget" && (a.subject as { kind?: unknown } | null)?.kind === "dailyMoney";
  return daily ? `the server's daily money budget is used up; it clears at 00:00 UTC, then finisherd agent resume ${a.session}` : `finisherd agent approve ${a.id} allow|deny`;
}

/**
 * What a `plugin` card is about, for the approve question (8G Decision 5): what it pays for (the
 * card's server-written text, else its plugin and entry) and, for a paid call, its estimate and
 * the caller's ceiling, which is not a cap: a charge above it is still paid (Decision 8). "" for
 * any other card.
 */
export function pluginSentence(a: { readonly kind: string; readonly subject?: unknown }): string {
  if (a.kind !== "plugin") return ""; // kind-check: an approval's kind
  const sub = (a.subject ?? {}) as { text?: unknown; plugin?: { id?: unknown; version?: unknown }; entry?: unknown; cost?: { estimateMicros?: unknown; maxCostMicros?: unknown; currency?: unknown; basis?: unknown } };
  const what = typeof sub.text === "string" ? sub.text : `${String(sub.plugin?.id)} ${String(sub.plugin?.version)} ${String(sub.entry)}`;
  const about = ` It is for: ${safe(what)}.`;
  const c = sub.cost;
  const micros = (v: unknown): v is number => Number.isSafeInteger(v) && (v as number) >= 0;
  if (c === undefined || !micros(c.estimateMicros) || !micros(c.maxCostMicros) || typeof c.currency !== "string" || !/^[A-Z]{3}$/.test(c.currency)) return about;
  const basis = typeof c.basis === "string" ? ` (from the ${safe(c.basis)})` : "";
  return `${about} Its estimate is ${moneyText(c.estimateMicros, c.currency)}${basis}; the caller's ceiling is ${moneyText(c.maxCostMicros, c.currency)}, and a provider's charge above it is still paid.`;
}

export function itemLine(i: WatchItem): string | undefined {
  switch (i.type) {
    case "nodeAdded":
      return nodeLine(i.nodeInfo);
    case "statusChanged":
      return `-- ${i.status}${i.reason === undefined ? "" : ` (${safe(i.reason)})`}`;
    case "approvalOpened":
      return `-- approval ${i.approval.id} (${i.approval.kind}) waits: ${answerHint(i.approval)}`;
    default:
      return undefined;
  }
}

async function show(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "agent show", ["nodes", "json"]);
  const id = idOf("show", rest);
  const r = await withConnection(ctx, async (c) => {
    const got = await call<{ sessionInfo: Session; runs: Run[]; approvals: Approval[] }>(c, "agent.session.get", { sessionId: id });
    if (!has(ctx.args, "nodes")) return { ...got, nodes: undefined };
    // The stored nodes come first on a watch, then the status: stop at the status.
    const nodes: Node[] = [];
    let stopped = false;
    let stop = () => {};
    const s = c.stream("agent.watch", { sessionId: id }, (v) => {
      const item = v as WatchItem;
      if (stopped) return;
      if (item.type === "nodeAdded") nodes.push(item.nodeInfo);
      else if (item.type === "statusChanged") {
        stopped = true;
        stop();
      }
    });
    stop = s.stop;
    const exit = await s.done;
    // Interrupted by us once the snapshot was in: how it ended does not matter.
    if (!stopped) valueOf(exit);
    return { ...got, nodes };
  });
  if (has(ctx.args, "json")) {
    ctx.output.out(JSON.stringify(r.nodes === undefined ? { sessionInfo: r.sessionInfo, runs: r.runs, approvals: r.approvals } : r));
    return 0;
  }
  const s = r.sessionInfo;
  ctx.output.out(sessionLine(s));
  if (s.roleId !== undefined) ctx.output.out(`role: ${safe(s.roleId)}${s.roleSha256 === undefined ? "" : `@${s.roleSha256.slice(0, 12)}`}`);
  if (s.promptId !== undefined) ctx.output.out(`prompt: ${safe(s.promptId)}${s.promptSha256 === undefined ? "" : `@${s.promptSha256.slice(0, 12)}`}`);
  if (s.statusReason !== undefined) ctx.output.out(`reason: ${safe(s.statusReason)}`);
  ctx.output.out(`usage: ${s.usage.input} in, ${s.usage.output} out, ${(s.usage.moneyMicros / 1_000_000).toFixed(4)} USD${s.usage.costBasis === undefined ? "" : ` (${s.usage.costBasis})`}`);
  for (const run of r.runs) ctx.output.out(`run ${run.id}  ${run.status}  ${run.trigger}${run.stopReason === undefined ? "" : `  ${safe(run.stopReason)}`}`);
  for (const a of r.approvals) ctx.output.out(`approval ${a.id}  ${a.kind}  ${safe(JSON.stringify(a.subject))}  (${answerHint(a)})`);
  for (const n of r.nodes ?? []) ctx.output.out(nodeLine(n));
  return 0;
}

async function send(ctx: CommandContext, verb: "prompt" | "steer", rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, `agent ${verb}`, ["json"]);
  const id = idOf(verb, rest, true);
  const text = rest.slice(1).join(" ");
  if (text.trim() === "") usage(`agent ${verb} needs the text after the session id`);
  const r = await withConnection(ctx, (c) => call<{ runInfo?: Run; queued?: boolean }>(c, `agent.session.${verb}`, { sessionId: id, text }));
  if (has(ctx.args, "json")) ctx.output.out(JSON.stringify(r));
  else if (verb === "prompt") ctx.output.out(`Run ${r.runInfo!.id} started. Follow it with: finisherd agent watch ${id}`);
  else ctx.output.out(r.queued ? "Queued for the next run." : "Sent to the running turn.");
  return 0;
}

async function control(ctx: CommandContext, verb: "interrupt" | "resume" | "end", rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, `agent ${verb}`, verb === "resume" ? ["json", "resend-returned"] : ["json"]);
  // `agent resume <id> [text…] [--resend-returned]`: a run starts at once, each argument one
  // text joined as the runtime joins held steers (a blank line), or the last run's
  // `steerReturned` texts taken by the server.
  const prompt = verb === "resume" ? rest.slice(1).join("\n\n") : "";
  const resend = verb === "resume" && has(ctx.args, "resend-returned") ? { resendReturned: true } : {};
  const id = idOf(verb, prompt === "" ? rest : rest.slice(0, 1));
  const r = await withConnection(ctx, (c) => call<ControlAnswer>(c, `agent.session.${verb}`, { sessionId: id, ...(prompt.trim() === "" ? {} : { prompt }), ...resend }));
  if (has(ctx.args, "json")) ctx.output.out(JSON.stringify(r.runInfo === undefined && r.notice === undefined ? { sessionInfo: r.sessionInfo } : r));
  else {
    const line = sessionControlLine(r, verb);
    if (line.err !== undefined) ctx.output.err(line.err);
    ctx.output.out(line.out);
  }
  return 0;
}

interface ControlAnswer {
  readonly sessionInfo: Session;
  readonly runInfo?: Run;
  readonly notice?: string;
  readonly roleChange?: { readonly pinned: boolean; readonly available: boolean };
}

/** What `agent interrupt|resume|end` prints: the session line, and a `roleChanged` notice saying what the session now runs (8J Task 12). */
export function sessionControlLine(r: ControlAnswer, verb: "interrupt" | "resume" | "end"): { out: string; err?: string } {
  const s = r.sessionInfo;
  const out = `${sessionLine(s)}${verb === "end" && s.rootBranch !== undefined ? "  (its branch stays)" : ""}${r.runInfo === undefined ? "" : `\nRun ${r.runInfo.id} started. Follow it with: finisherd agent watch ${s.id}`}`;
  if (r.notice !== "roleChanged") return { out };
  const change = r.roleChange;
  const why =
    change?.available === false ? "its role is no longer available (its pack was removed, disabled or revoked), so every call is denied"
    : change?.pinned === true ? "its role definition changed since it started; it keeps the definition it started with (tools, rules, prompt and spawn roles)"
    : "its role definition changed since it started; it started before definitions were pinned, so it now runs the updated definition (rules, prompt and spawn roles; its tools stay as recorded)";
  return { out, err: `finisherd: notice: roleChanged: ${why}` };
}

/** `agent rollback <id> --to-run <seq>` (7B Task 8): the session back to the end of that run. */
async function rollback(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "agent rollback", ["to-run", "json"]);
  const id = idOf("rollback", rest);
  const to = one(ctx.args, "to-run");
  if (to === undefined || !/^\d+$/.test(to)) usage("agent rollback needs --to-run <seq>, a run's number (0: before the first)", "List the runs with `finisherd agent show <id>`.");
  type Answer = { sessionInfo: Session; undone: string[]; branches: string[]; conversation: "rolledBack" | "kept"; restored?: string[]; archivedBranches?: string[]; warnings?: AgentWarning[] };
  const r = await withConnection(ctx, (c) => call<Answer>(c, "agent.session.rollback", { sessionId: id, toRun: Number(to) }));
  if (has(ctx.args, "json")) {
    ctx.output.out(JSON.stringify(r));
    return 0;
  }
  ctx.output.out(`Rolled ${id} back to run ${to}: ${r.undone.length} transaction(s) undone on ${r.branches.length} branch(es).`);
  if ((r.restored ?? []).length > 0) ctx.output.out(`Redid ${r.restored!.length} of its later undo(s): what they took back is back.`);
  if ((r.archivedBranches ?? []).length > 0) ctx.output.out(`Left archived branch(es) as they were: ${safe(r.archivedBranches!.join(", "))}.`);
  if (r.conversation === "kept") ctx.output.out("Its provider keeps the later runs in its own history (it cannot roll back); the session goes on from there.");
  for (const w of r.warnings ?? []) ctx.output.err(`finisherd: warning: ${safe(w.code)}: ${safe(w.message)}`);
  ctx.output.out(sessionLine(r.sessionInfo));
  return 0;
}

async function watch(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "agent watch", ["json"]);
  const id = idOf("watch", rest);
  const json = has(ctx.args, "json");
  await withConnection(ctx, async (c) => {
    const s = c.stream("agent.watch", { sessionId: id }, (v) => {
      const item = v as WatchItem;
      if (json) return ctx.output.out(JSON.stringify(item));
      const line = itemLine(item);
      if (line !== undefined) ctx.output.out(line);
    });
    const stopOnSigint = () => s.stop();
    process.once("SIGINT", stopOnSigint);
    try {
      // Ends when the session ends (or the server does).
      valueOf(await s.done);
    } finally {
      process.off("SIGINT", stopOnSigint);
    }
  });
  return 0;
}

const RAISABLE = ["tokens", "money", "wallMs"];
const KINDS = [...RAISABLE, "dailyMoney"];

/**
 * `--add` in `kind`'s unit (the card's own kind unless `--kind` names another of the session's):
 * USD for money, a count for tokens, a duration for the wall clock. The server's daily money cap
 * is no session's budget, so nothing raises it: it clears at the next UTC day.
 */
function addFor(kind: unknown, v: string): Record<string, number> {
  if (kind === "money") return { moneyMicros: usdMicros("add", v) };
  if (kind === "tokens") return { tokens: count("add", v) };
  if (kind === "wallMs") return { wallMs: (parseDuration("add", v, false) ?? 0) * 1000 };
  if (kind === "dailyMoney") {
    return usage(
      "the server's daily money budget cannot be raised: it clears at 00:00 UTC",
      `Resume the session then, or raise one of its own budgets with --kind ${RAISABLE.join("|")} --add <amount>.`,
    );
  }
  return usage(`--add raises a budget; this one is ${String(kind)}`);
}

/**
 * The raises of `agent approve … allow` as `[kind, amount]` pairs, checked before anything is
 * asked (owner answer 2026-11-15: one approval may raise several kinds): repeated `--kind K
 * --add N` pairs, paired in order, each kind once; or one bare `--add N`, in the card's own kind
 * (`undefined` until the card is read).
 */
function raisePairs(a: Args): Array<[string | undefined, string]> {
  const kinds = all(a, "kind");
  const adds = all(a, "add");
  for (const k of kinds) if (!KINDS.includes(k)) usage(`--kind is ${RAISABLE.join(", ")}`);
  if (adds.length === 0 && kinds.length > 0) usage("--kind goes with --add");
  const pairsFix = "Raise several kinds as pairs: --kind tokens --add 200k --kind money --add 5.";
  if (kinds.length === 0) return adds.length > 1 ? usage("a bare --add raises the card's own kind, once", pairsFix) : adds.map((v) => [undefined, v]);
  if (kinds.length !== adds.length) usage("each --kind takes one --add", pairsFix);
  const twice = kinds.find((k, i) => kinds.indexOf(k) !== i);
  if (twice !== undefined) usage(`--kind ${twice} is given twice`, "Name each kind once, with its whole --add.");
  return kinds.map((k, i) => [k, adds[i]!]);
}

async function approve(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "agent approve", ["add", "kind", "remember", "json"]);
  const [id, decision, ...more] = rest;
  if (id === undefined || (decision !== "allow" && decision !== "deny") || more.length > 0) usage("agent approve needs an approval id and allow or deny");
  if (has(ctx.args, "add") && decision === "deny") usage("--add goes with allow");
  // `--kind`: which of the session's budgets the `--add` after it raises (default: the card's own kind).
  const pairs = raisePairs(ctx.args);
  // 7B Task 5: a rule of exactly the card's command, for the session, the project's shared file or the project locally.
  const remember = one(ctx.args, "remember");
  if (remember !== undefined && remember !== "session" && remember !== "project" && remember !== "projectLocal") usage("--remember is session, project or projectLocal");
  requireTty(ctx.prompt, "agent approve");
  const { approval, rule, notice } = await withConnection(ctx, async (c) => {
    const { approvals } = await call<{ approvals: Approval[] }>(c, "agent.approval.list", { status: "open" });
    const found = approvals.find((a) => a.id === id);
    if (found === undefined) throw consoleError("APPROVAL_NOT_FOUND", "no open approval with that id", { id }, "list them with `finisherd agent show <session>`");
    const subject = (found.subject ?? {}) as { kind?: unknown; used?: unknown; limit?: unknown };
    if (pairs.length > 0 && found.kind !== "budget") usage(`--add raises a budget approval; this one is ${found.kind}`);
    // A scope the card does not offer (its `rememberScopes`, #672) is refused before the question, as the server would.
    const offered = (found.subject as { rememberScopes?: unknown } | null)?.rememberScopes;
    if (remember !== undefined && Array.isArray(offered) && !offered.includes(remember)) {
      // As the server answers (`approvals/`): `notRememberable` under `remember: false`, else the
      // scope's refusal, none offered included (a command no rule can hold: `notExact`, #756).
      const e = !rememberable(found) ? notRememberable(found) : scopeRefused(found, remember);
      throw consoleError(e.code, `${e.message} (${String((e.details as { reason?: unknown } | undefined)?.reason)})`, e.details as Record<string, unknown>, e.fix);
    }
    const raised = pairs.map(([k, v]) => [k ?? String(subject.kind), v] as const);
    const raise = raised.length === 0 ? undefined : Object.assign({}, ...raised.map(([k, v]) => addFor(k, v))) as Record<string, number>;
    const by = raised.map(([k, v]) => `its ${k} budget by ${v}`).join(" and ");
    const what =
      decision === "deny"
        ? `This denies approval ${id} (${found.kind}) of session ${found.session}.${pluginSentence(found)}`
        : `This allows approval ${id} (${found.kind}) of session ${found.session}${raise === undefined ? "" : `, raising ${by}`}${found.kind === "budget" ? ", and resumes the session" : ""}.${pluginSentence(found)}`;
    // At project, a portable card's rule is its portable name (#687 P1), what the file gets.
    const named = found.subject as { command?: unknown; portable?: unknown } | null;
    const ruleText = remember === "project" && typeof named?.portable === "string" ? named.portable : (named?.command ?? found.kind);
    const remembered = remember === undefined ? "" : ` It also adds a rule: ${decision} ${safe(String(ruleText))} ${remember === "session" ? "for this session" : remember === "project" ? `in the project's shared finisher.remembered.json${workspaceReach(decision, String(ruleText))}${rootReach(decision, String(ruleText), String(named?.command))}` : "for this project, on this server only"}.`;
    return confirmed<{ approval: Approval; rule?: { id: string; layer: string }; notice?: string }>(c, ctx.prompt, `${what}${remembered}`, proceed, "agent.approval.answer", {
      id,
      decision,
      ...(raise === undefined ? {} : { add: raise }),
      ...(remember === undefined ? {} : { remember }),
    });
  });
  if (has(ctx.args, "json")) ctx.output.out(JSON.stringify({ approval, ...(rule === undefined ? {} : { rule }), ...(notice === undefined ? {} : { notice }) }));
  else {
    ctx.output.out(`Approval ${approval.id}: ${approval.status}${approval.decision === undefined ? "" : ` (${approval.decision})`}.`);
    if (rule !== undefined) {
      const how = rule.layer === "project" ? `\`finisherd agent rules rm ${rule.id}\` on this server (a hand edit of finisher.remembered.json is seen only at this server's next read of the project's rules)` : `\`finisherd agent rules rm ${rule.id}\``;
      ctx.output.out(`Rule ${rule.id} added (${rule.layer} layer); to remove it, ${how}.`);
    }
    if (notice !== undefined) ctx.output.out(safe(notice));
  }
  return 0;
}

async function remove(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "agent delete", ["gc-workspace"]);
  const id = idOf("delete", rest);
  const gc = has(ctx.args, "gc-workspace");
  requireTty(ctx.prompt, "agent delete");
  const r = await withConnection(ctx, async (c) => {
    const { sessionInfo: session } = await call<{ sessionInfo: Session }>(c, "agent.session.get", { sessionId: id });
    return confirmed<{ gc?: { deletedFiles: readonly string[]; bytes: number; skipped: readonly unknown[]; more?: true }; gcError?: { code: string; message: string; fix?: string } }>(
      c,
      ctx.prompt,
      `This deletes agent session ${id} (${session.role}, ${session.status}): it ends now and its conversation, runs and approvals are removed. ${session.rootBranch === undefined ? "" : `Its branch ${session.rootBranch} stays. `}${gc ? `Its unregistered files in workspace/${id}/, and the copies it placed in assets/ that no commit ever named and that are 24 h old or more, are deleted too. ` : ""}What the journal recorded under your consent stays too.`,
      typeName("session id's first 8 characters", id.slice(0, 8)),
      "agent.session.delete",
      { sessionId: id, ...(gc ? { gcWorkspace: true } : {}) },
    );
  });
  ctx.output.out(`Deleted agent session ${id}.`);
  // #731: the folder's files went with it; one the gc could not reach stays for `workspace gc`.
  if (r.gc !== undefined) ctx.output.out(`Deleted ${r.gc.deletedFiles.length} workspace files (${r.gc.bytes} bytes)${r.gc.skipped.length > 0 ? `, ${r.gc.skipped.length} skipped` : ""}${r.gc.more === true ? "; more remain: run finisherd workspace gc" : ""}.`);
  if (r.gcError !== undefined) ctx.output.err(`The workspace files stay (${r.gcError.code}: ${r.gcError.message}); finisherd workspace gc collects them later.`);
  return 0;
}

/** What `agent providers` shows of one harness's line (`ProviderInfo` as the wire carries it). */
export interface ProviderLine {
  readonly harness: string;
  readonly detected: boolean;
  readonly version?: string;
  readonly signedIn?: boolean | null;
  readonly authMethod?: string;
  readonly planType?: string;
  readonly enabled?: boolean;
  readonly warnings?: ReadonlyArray<{ readonly code: string; readonly message: string; readonly fix?: string }>;
  readonly error?: { readonly code: string; readonly message: string; readonly fix?: string };
}

/**
 * One harness in `agent providers`' text: its line, its problem's fix, then each sign-in warning and its fix
 * (`accountUnidentified`, 7E Owner Q7a). The sign-in method and plan type are one word each;
 * no label or e-mail is ever on the wire to print.
 */
export function providerLine(p: ProviderLine): string[] {
  const how = [p.authMethod, p.planType === undefined ? undefined : `plan ${p.planType}`].filter((x) => x !== undefined).map((x) => safe(x));
  const signed = p.harness === "builtin" || p.signedIn === undefined || p.signedIn === null ? "" : p.signedIn ? `  signed in${how.length === 0 ? "" : ` (${how.join(", ")})`}` : "  not signed in";
  return [
    `${p.harness}  ${p.detected ? "available" : "not available"}${p.version === undefined ? "" : `  ${safe(p.version)}`}${signed}${p.enabled === false ? "  off" : ""}${p.error === undefined ? "" : `  ${p.error.code}: ${safe(p.error.message)}`}`,
    // The problem's fix (#831: the repair of a Codex install without its code-mode host).
    ...(p.error?.fix === undefined ? [] : [`  fix: ${safe(p.error.fix)}`]),
    ...(p.warnings ?? []).flatMap((w) => [`  warning: ${safe(w.code)}: ${safe(w.message)}`, ...(w.fix === undefined ? [] : [`  fix: ${safe(w.fix)}`])]),
  ];
}

async function providers(ctx: CommandContext, rest: ReadonlyArray<string>): Promise<number> {
  onlyFlags(ctx.args, "agent providers", ["json"]);
  if (rest.length > 0) usage("agent providers takes --json only");
  type Answer = {
    providers: ProviderLine[];
    openrouter: { keySet: boolean; projects?: string[] };
    local: { configured: boolean; preset?: string; reachable?: boolean };
    warnings?: { code: string; message: string; fix?: string }[];
  };
  const r = await withConnection(ctx, (c) => call<Answer>(c, "agent.providers", {}));
  if (has(ctx.args, "json")) {
    ctx.output.out(JSON.stringify(r));
    return 0;
  }
  for (const p of r.providers) for (const l of providerLine(p)) ctx.output.out(l);
  const own = r.openrouter.projects ?? [];
  ctx.output.out(`openrouter key: ${r.openrouter.keySet ? "set for the server" : "not set for the server"}${own.length === 0 ? "" : `; own keys for ${own.join(", ")}`}`);
  ctx.output.out(`local endpoint: ${r.local.configured ? `${r.local.preset} (${r.local.reachable ? "answers" : "does not answer"})` : "not set"}`);
  warn(ctx, r.warnings);
  return 0;
}
