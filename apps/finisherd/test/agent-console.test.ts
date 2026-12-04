// The agent console commands (plan 7A Task 12): sessions from the console (`agent start|ls|show|
// prompt|end|watch|approve|delete|providers`), the OpenRouter key read without echo and never
// from the command line, the local endpoint, and the counsel gate. Commands run in-process
// against a real server through an injected `Prompt`; sessions run on the `fake` harness.
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createServer } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import type { Session } from "@finisher/contracts";
import { afterAll, afterEach, beforeAll, beforeEach, describe, expect, test } from "vitest";
import { sandboxStatus } from "@finisher/fin-node";
import { agentEnforced, sandboxEnv, unconfinedHost } from "./support/sandbox-env.ts";
import { DEFAULT_BUDGET } from "../src/agent/budget.ts";
import type { FakeScript } from "../src/agent/fake.ts";
import { runConsole } from "../src/console/main.ts";
import type { Prompt } from "../src/console/prompt.ts";
import { AgentServer } from "./support/agent-server.ts";
import { type Person, person as confirming } from "./support/person.ts";
import { addAsset, commit, type NdjsonClient, ok, tx } from "./support/ndjson-client.ts";
import { rulePath } from "../src/agent/rule-path.ts";

let tmp: string;
let server: AgentServer;
const hooks = process.env.FIN_TEST_HOOKS;

const msg = (text: string) => ({ type: "message", role: "assistant", blocks: [{ type: "text", text }] });
/** Turn 1 answers; turn 2 reports more usage than any small budget holds. */
const SCRIPT: FakeScript = {
  name: "console",
  turns: [
    [{ emit: [msg("hello from the agent"), { type: "turnCompleted", stopReason: "endTurn" }] }],
    [{ emit: [{ type: "usage", input: 400, output: 400, cacheRead: 0, cacheWrite: 0, reasoning: 0 }, msg("spent"), { type: "turnCompleted", stopReason: "endTurn" }] }],
  ],
};

beforeAll(() => {
  process.env.FIN_TEST_HOOKS = "1";
});
afterAll(() => {
  if (hooks === undefined) delete process.env.FIN_TEST_HOOKS;
  else process.env.FIN_TEST_HOOKS = hooks;
});

beforeEach(async () => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-agent-console-"));
  const serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  server = new AgentServer(serverData, { fakeScripts: [SCRIPT] });
  await server.start();
});

afterEach(async () => {
  await server.stop();
  rmSync(tmp, { recursive: true, force: true });
});

/** A person at a terminal (`support/person.ts`) whose answer to the hidden key question is `secret`. */
function person(secret = "", ...answers: string[]): Person & { secrets: number } {
  const p = Object.assign(confirming(...answers), { secrets: 0 });
  p.secret = async () => {
    p.secrets++;
    return secret;
  };
  return p;
}

const NOT_A_TERMINAL: Prompt = { isInteractive: () => false, show: () => undefined, ask: async () => "" };

/** `line` hears each stdout line as it is printed (a test can wait on a running `agent watch`). */
async function run(argv: string[], prompt: Prompt = NOT_A_TERMINAL, line?: (t: string) => void): Promise<{ code: number; out: string; err: string }> {
  let out = "";
  let err = "";
  const code = await runConsole([...argv, "--server-data", server.serverData], {
    prompt,
    output: {
      out: (t) => {
        out += `${t}\n`;
        line?.(t);
      },
      err: (t) => void (err += `${t}\n`),
    },
  });
  return { code, out, err };
}

async function project(local: NdjsonClient): Promise<{ id: string; dir: string }> {
  const dir = join(tmp, "P");
  const id = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "P", rate: "30" })).projectId;
  ok(await commit(local, id, tx("01aaaaaaaaaaaaaaaaaaaaaaa0", 0, [addAsset()])));
  return { id, dir };
}

async function until(local: NdjsonClient, sessionId: string, status: Session["status"]): Promise<Session> {
  for (let i = 0; i < 200; i++) {
    const { sessionInfo: session } = ok<{ sessionInfo: Session }>(await local.call("agent.session.get", { sessionId }));
    if (session.status === status) return session;
    await new Promise((r) => setTimeout(r, 10));
  }
  throw new Error(`session ${sessionId} never became ${status}`);
}

describe("agent sessions from the console", () => {
  test("with the agent row forced, a start prints no unsandboxed warning (twin, #425)", async ({ skip }) => {
    sandboxEnv({ ready: "agent" });
    agentEnforced(sandboxStatus(), "agent console start twin", skip);
    const local = await server.local();
    const p = await project(local);
    const started = await run(["agent", "start", "--project", p.dir, "--harness", "fake", "--prompt", "say hello", "--json"]);
    expect(started.code, started.err).toBe(0);
    expect(started.err).not.toContain("SANDBOX_DISABLED");
    const { sessionInfo: session } = JSON.parse(started.out) as { sessionInfo: Session };
    await until(local, session.id, "idle");
  });

  test("start by folder, ls, show, watch until the end, delete with the id typed back", async () => {
    // Pinned to an unconfined host: it reads the unsandboxed warning (its twin follows).
    unconfinedHost();
    const local = await server.local();
    const p = await project(local);
    const started = await run(["agent", "start", "--project", p.dir, "--harness", "fake", "--prompt", "say hello", "--json"]);
    expect(started.code, started.err).toBe(0);
    // The persistent warning goes to stderr; the answer to stdout.
    expect(started.err).toContain("SANDBOX_DISABLED");
    const { sessionInfo: session } = JSON.parse(started.out) as { sessionInfo: Session };
    expect(session.projectId).toBe(p.id);
    await until(local, session.id, "idle");
    const ls = await run(["agent", "ls"]);
    expect(ls.out).toContain(`${session.id}  idle  @finisher/agents:editor  draft  local/fake`);
    expect((await run(["agent", "ls", "--status", "ended"])).out).toContain("No agent sessions.");
    const show = await run(["agent", "show", session.id, "--nodes"]);
    expect(show.code, show.err).toBe(0);
    expect(show.out).toContain("userMessage  you: say hello");
    expect(show.out).toContain("assistantMessage  hello from the agent");
    // `agent watch` renders the nodes as lines and exits once the session ends.
    const watching = run(["agent", "watch", session.id]);
    await new Promise((r) => setTimeout(r, 100));
    expect((await run(["agent", "end", session.id])).out).toContain("(its branch stays)");
    const watched = await watching;
    expect(watched.code, watched.err).toBe(0);
    const lines = watched.out.trim().split("\n");
    expect(lines[0]).toMatch(/^#1 userMessage {2}you: say hello$/);
    expect(lines).toContain("-- ended (userEnded)");
    // Deleting is the owner's: a terminal and the session id's first 8 characters typed back.
    const refused = await run(["agent", "delete", session.id]);
    expect(refused.code).toBe(7);
    expect(refused.err).toContain("CONSOLE_NEEDS_TTY");
    expect((await run(["agent", "delete", session.id], person("", "y"))).err).toContain("CONFIRMATION_REQUIRED");
    const owner = person();
    const deleted = await run(["agent", "delete", session.id], owner);
    expect(deleted.code, deleted.err).toBe(0);
    expect(owner.shown[0]).toContain(`This deletes agent session ${session.id}`);
    expect(owner.shown).toContain(`To confirm, type the session id's first 8 characters: ${session.id.slice(0, 8)}`);
    expect((await run(["agent", "show", session.id])).code).toBe(3);
  });

  test("agent resume <id> <text>: resumes and prompts in one command (steers handed back, sent again)", async () => {
    const local = await server.local();
    const p = await project(local);
    const started = await run(["agent", "start", "--project", p.id, "--harness", "fake", "--prompt", "one", "--json"]);
    const { sessionInfo: session } = JSON.parse(started.out) as { sessionInfo: Session };
    await until(local, session.id, "idle");
    expect((await run(["agent", "interrupt", session.id])).code).toBe(0);
    await until(local, session.id, "interrupted");
    // An interrupted session takes no prompt ...
    expect((await run(["agent", "prompt", session.id, "again"])).code).not.toBe(0);
    // ... but resume with the text starts a run on it at once: each argument one steer's text,
    // joined as the runtime joins held steers (a blank line).
    const r = await run(["agent", "resume", session.id, "also this", "and this"]);
    expect(r.code, r.err).toBe(0);
    expect(r.out).toMatch(/Run \S+ started/);
    await until(local, session.id, "idle");
    const prompts = server.core.store.nodes(session.id).filter((n) => n.kind === "userMessage").map((n) => (n.payload as { text: string }).text);
    expect(prompts.at(-1)).toBe("also this\n\nand this");
    // --resend-returned takes the texts from the last run's notice: none here.
    expect((await run(["agent", "interrupt", session.id])).code).toBe(0);
    const none = await run(["agent", "resume", session.id, "--resend-returned"]);
    expect(none.code).not.toBe(0);
    expect(none.err).toMatch(/handed no steers back/);
    expect((await run(["agent", "resume", session.id, "x", "--resend-returned"])).code).not.toBe(0);
    // Without text, a plain resume.
    expect((await run(["agent", "resume", session.id])).code).toBe(0);
  });

  test("a budget approval is answered with --add, which resumes the session", async () => {
    const local = await server.local();
    const p = await project(local);
    const started = await run(["agent", "start", "--project", p.id, "--harness", "fake", "--budget-tokens", "500", "--prompt", "one", "--json"]);
    const { sessionInfo: session } = JSON.parse(started.out) as { sessionInfo: Session };
    await until(local, session.id, "idle");
    expect((await run(["agent", "prompt", session.id, "spend", "it"])).code).toBe(0);
    const stopped = await until(local, session.id, "interrupted");
    expect(stopped.statusReason).toBe("BUDGET_EXCEEDED");
    const shown = await run(["agent", "show", session.id]);
    const approval = /approval (\S+) {2}budget/.exec(shown.out)?.[1];
    expect(approval, shown.out).toBeDefined();
    expect((await run(["agent", "approve", approval!, "allow", "--add", "5k"])).code).toBe(7);
    const owner = person();
    const r = await run(["agent", "approve", approval!, "allow", "--add", "5k"], owner);
    expect(r.code, r.err).toBe(0);
    expect(owner.asked).toEqual(["Proceed? [y/N] "]);
    expect(owner.shown[0]).toContain("raising its tokens budget by 5k, and resumes the session");
    expect(r.out).toContain("(allow)");
    expect((await until(local, session.id, "idle")).status).toBe("idle");
  });

  test("--kind raises another kind of a budget card, in that kind's unit; never the server's day", async () => {
    const local = await server.local();
    const p = await project(local);
    const started = await run(["agent", "start", "--project", p.id, "--harness", "fake", "--budget-tokens", "500", "--prompt", "one", "--json"]);
    const { sessionInfo: session } = JSON.parse(started.out) as { sessionInfo: Session };
    await until(local, session.id, "idle");
    expect((await run(["agent", "prompt", session.id, "spend", "it"])).code).toBe(0);
    await until(local, session.id, "interrupted");
    const card = server.core.store.approvals(session.id).find((a) => a.kind === "budget" && a.status === "open")!;
    expect(card.subject).toMatchObject({ kind: "tokens" });
    const ledger = server.core.store.ledger();
    const before = { tokens: ledger.read(session.id, "tokens").limit, money: ledger.read(session.id, "money").limit! };
    // Refused before anything is asked: an unknown kind, --kind without --add, the server's day.
    for (const argv of [["--kind", "coins", "--add", "5"], ["--kind", "money"]]) {
      const r = await run(["agent", "approve", card.id, "allow", ...argv], person());
      expect(r.code, r.err).toBe(2);
    }
    const daily = await run(["agent", "approve", card.id, "allow", "--kind", "dailyMoney", "--add", "5"], person());
    expect(daily.code).toBe(2);
    expect(daily.err).toContain("clears at 00:00 UTC");
    expect(server.core.store.approval(card.id)).toMatchObject({ status: "open" });
    // `--add 2.50` with `--kind money` is USD (not 2 tokens), and raises money only: the tokens are
    // still used up, so the server refuses it (owner answer 2026-11-15), raising nothing, and the
    // fix is the whole command with both kinds.
    const owner = person();
    const r = await run(["agent", "approve", card.id, "allow", "--kind", "money", "--add", "2.50"], owner);
    expect(r.code, r.err).toBe(7);
    expect(owner.shown[0]).toContain("raising its money budget by 2.50, and resumes the session");
    expect(r.err).toContain("BUDGET_EXCEEDED");
    expect(r.err).toMatch(new RegExp(`finisherd agent approve ${card.id} allow --kind tokens --add \\d+ --kind money --add 2\\.5\\b`));
    expect(ledger.read(session.id, "money").limit).toBe(before.money);
    expect(ledger.read(session.id, "tokens").limit).toBe(before.tokens);
    expect(server.core.store.approval(card.id)).toMatchObject({ status: "open" });
    // Both kinds in one approval, as repeated pairs, each in its own unit.
    const both = person();
    const ok2 = await run(["agent", "approve", card.id, "allow", "--kind", "tokens", "--add", "1m", "--kind", "money", "--add", "2.50"], both);
    expect(ok2.code, ok2.err).toBe(0);
    expect(both.shown[0]).toContain("raising its tokens budget by 1m and its money budget by 2.50, and resumes the session");
    expect(ledger.read(session.id, "money").limit).toBe(before.money + 2_500_000);
    expect(ledger.read(session.id, "tokens").limit).toBe(before.tokens! + 1_000_000);
    expect(server.core.store.approval(card.id)).toMatchObject({ status: "answered", decision: "allow" });
    expect((await until(local, session.id, "idle")).status).toBe("idle");
  });

  test("repeated --kind/--add pairs: each --kind takes one --add, each kind once, a bare --add alone", async () => {
    const local = await server.local();
    const p = await project(local);
    const started = await run(["agent", "start", "--project", p.id, "--harness", "fake", "--budget-tokens", "500", "--prompt", "one", "--json"]);
    const { sessionInfo: session } = JSON.parse(started.out) as { sessionInfo: Session };
    await until(local, session.id, "idle");
    expect((await run(["agent", "prompt", session.id, "spend", "it"])).code).toBe(0);
    await until(local, session.id, "interrupted");
    const card = server.core.store.approvals(session.id).find((a) => a.kind === "budget" && a.status === "open")!;
    const refused: [string[], RegExp][] = [
      [["--kind", "tokens", "--add", "5", "--kind", "money"], /each --kind takes one --add/],
      [["--kind", "tokens", "--add", "5", "--add", "6"], /each --kind takes one --add/],
      [["--add", "5", "--add", "6"], /a bare --add raises the card's own kind, once/],
      [["--kind", "tokens", "--add", "5", "--kind", "tokens", "--add", "6"], /--kind tokens is given twice/],
      [["--kind", "coins", "--add", "5", "--kind", "tokens", "--add", "6"], /--kind is tokens, money, wallMs/],
      [["--kind", "tokens", "--add", "5", "--kind", "dailyMoney", "--add", "6"], /clears at 00:00 UTC/],
      [["--kind", "tokens", "--add", "5", "--kind", "money", "--add", "five"], /amount in USD/],
    ];
    for (const [argv, why] of refused) {
      const asked = person();
      const r = await run(["agent", "approve", card.id, "allow", ...argv], asked);
      expect(r.code, `${argv.join(" ")}: ${r.err}`).toBe(2);
      expect(r.err).toMatch(why);
      expect(asked.asked).toEqual([]);
    }
    const deny = await run(["agent", "approve", card.id, "deny", "--kind", "tokens", "--add", "5"], person());
    expect(deny.code).toBe(2);
    expect(deny.err).toContain("--add goes with allow");
    expect(server.core.store.approval(card.id)).toMatchObject({ status: "open" });
  });

  test("--kind wallMs --add 30m is a duration, raised in ms; a short raise's fix names whole seconds", async () => {
    const local = await server.local();
    const p = await project(local);
    const started = await run(["agent", "start", "--project", p.id, "--harness", "fake", "--prompt", "one", "--json"]);
    const { sessionInfo: session } = JSON.parse(started.out) as { sessionInfo: Session };
    await until(local, session.id, "idle");
    expect((await run(["agent", "interrupt", session.id])).code).toBe(0);
    await until(local, session.id, "interrupted");
    // The session's wall clock used up 20 minutes past its limit, and its card.
    const ledger = server.core.store.ledger();
    const limit = ledger.read(session.id, "wallMs").limit!;
    ledger.add(session.id, "wallMs", { used: limit + 1_200_000 - ledger.read(session.id, "wallMs").used });
    const subject = { kind: "wallMs", used: limit + 1_200_000, limit };
    const { approval: card } = server.core.store.openApproval({ sessionId: session.id, kind: "budget", subject, argsHash: "budget:wallMs", expiresAt: server.time.now() + 60_000 });
    // Not a duration: refused before anything is asked.
    const bad = person();
    const typo = await run(["agent", "approve", card.id, "allow", "--kind", "wallMs", "--add", "30x"], bad);
    expect(typo.code).toBe(2);
    expect(typo.err).toContain("needs a duration");
    expect(bad.asked).toEqual([]);
    // 10m is 600 000 ms: 600 001 ms short of room, so refused, raising nothing; the fix is the
    // whole raise in seconds, rounded up (1 200 001 ms: 1201s).
    const short = person();
    const r = await run(["agent", "approve", card.id, "allow", "--kind", "wallMs", "--add", "10m"], short);
    expect(r.code, r.err).toBe(7);
    expect(short.shown[0]).toContain("raising its wallMs budget by 10m, and resumes the session");
    expect(r.err).toContain('"needed":{"wallMs":600001}');
    expect(r.err).toContain(`finisherd agent approve ${card.id} allow --kind wallMs --add 1201s`);
    expect(ledger.read(session.id, "wallMs").limit).toBe(limit);
    expect(server.core.store.approval(card.id)).toMatchObject({ status: "open" });
    // 30m: 1 800 000 ms raised, past what was used, and the session resumes.
    const owner = person();
    const ok = await run(["agent", "approve", card.id, "allow", "--kind", "wallMs", "--add", "30m"], owner);
    expect(ok.code, ok.err).toBe(0);
    expect(owner.shown[0]).toContain("raising its wallMs budget by 30m, and resumes the session");
    expect(ledger.read(session.id, "wallMs").limit).toBe(limit + 1_800_000);
    expect(server.core.store.approval(card.id)).toMatchObject({ status: "answered", decision: "allow" });
    expect((await until(local, session.id, "idle")).status).toBe("idle");
  });

  test("a daily money card: --add needs another --kind; show and watch name the next UTC day, not allow|deny", async () => {
    const local = await server.local();
    const p = await project(local);
    const started = await run(["agent", "start", "--project", p.id, "--harness", "fake", "--prompt", "one", "--json"]);
    const { sessionInfo: session } = JSON.parse(started.out) as { sessionInfo: Session };
    await until(local, session.id, "idle");
    expect((await run(["agent", "interrupt", session.id])).code).toBe(0);
    await until(local, session.id, "interrupted");
    // The server's own cap (a card at a lower limit than today's would have room again).
    const cap = DEFAULT_BUDGET.dailyMoneyMicros;
    const subject = { kind: "dailyMoney", used: cap, limit: cap };
    const { approval: card } = server.core.store.openApproval({ sessionId: session.id, kind: "budget", subject, argsHash: "budget:dailyMoney", expiresAt: server.time.now() + 60_000 });
    const hint = `it clears at 00:00 UTC, then finisherd agent resume ${session.id}`;
    const shown = await run(["agent", "show", session.id]);
    const line = shown.out.split("\n").find((l) => l.startsWith(`approval ${card.id}  budget`));
    expect(line, shown.out).toContain(hint);
    expect(line).not.toContain("allow|deny");
    // `--add` in the card's own kind: the server's day cannot be raised.
    const own = await run(["agent", "approve", card.id, "allow", "--add", "5"], person());
    expect(own.code).toBe(2);
    expect(own.err).toContain("clears at 00:00 UTC");
    expect(own.err).toContain("--kind");
    // A resume past the card shows that same card again to a watcher, with the day's fix text.
    // The watch's snapshot replays no approval, so the resume waits until the watch is in: its
    // snapshot's status line. The re-shown card then comes before the end's status, on one stream.
    let subscribed = () => {};
    const inWatch = new Promise<void>((r) => (subscribed = r));
    const watching = run(["agent", "watch", session.id], NOT_A_TERMINAL, (l) => {
      if (l.startsWith("-- interrupted")) subscribed();
    });
    await Promise.race([inWatch, watching.then((w) => Promise.reject(new Error(`the watch ended first: ${w.out}${w.err}`)))]);
    const resumed = await run(["agent", "resume", session.id]);
    expect(resumed.code).not.toBe(0);
    expect(resumed.err).toContain("BUDGET_EXCEEDED");
    expect((await run(["agent", "end", session.id])).code).toBe(0);
    const watched = await watching;
    const surfaced = watched.out.split("\n").filter((l) => l.startsWith(`-- approval ${card.id}`));
    expect(surfaced.length, watched.out).toBeGreaterThan(0);
    for (const l of surfaced) {
      expect(l).toContain(hint);
      expect(l).not.toContain("allow|deny");
    }
  });

  test("a rule approval is answered with --remember, which adds a rule (7B Task 5)", async () => {
    const local = await server.local();
    const p = await project(local);
    const started = await run(["agent", "start", "--project", p.id, "--harness", "fake", "--prompt", "one", "--json"]);
    const { sessionInfo: session } = JSON.parse(started.out) as { sessionInfo: Session };
    await until(local, session.id, "idle");
    server.core.store.startRun(session.id, { trigger: "prompt" });
    const subject = { command: "checkpoint", rpc: "history.checkpoint", args: {}, branches: [], rule: "r1", layer: "local", text: "checkpoint {}" };
    const { approval } = server.core.store.openApproval({ sessionId: session.id, kind: "rule", subject, argsHash: "hmac-sha256:00", expiresAt: server.time.now() + 60_000 });
    expect((await run(["agent", "approve", approval.id, "deny", "--remember", "forever"], person())).code).toBe(2);
    const owner = person();
    const r = await run(["agent", "approve", approval.id, "deny", "--remember", "session"], owner);
    expect(r.code, r.err).toBe(0);
    expect(owner.shown[0]).toContain("It also adds a rule: deny checkpoint for this session.");
    expect(r.out).toContain("(deny)");
    const rule = /Rule (\S+) added \(local layer\)/.exec(r.out)?.[1];
    expect(rule, r.out).toBeDefined();
    expect(server.agents.ruleStore.get(rule!)).toMatchObject({ effect: "deny", command: "checkpoint", sessionId: session.id, source: `approval:${approval.id}` });
  });

  test("--remember project on a portable card names the portable form it writes, never the host path (#687 P1)", async () => {
    const local = await server.local();
    const p = await project(local);
    mkdirSync(join(p.dir, "docs"), { recursive: true });
    writeFileSync(join(p.dir, "docs", "a.md"), "a");
    const started = await run(["agent", "start", "--project", p.id, "--harness", "fake", "--prompt", "one", "--json"]);
    const { sessionInfo: session } = JSON.parse(started.out) as { sessionInfo: Session };
    await until(local, session.id, "idle");
    server.core.store.startRun(session.id, { trigger: "prompt" });
    const command = `tool:Read(${join(p.dir, "docs", "a.md")})`;
    const subject = { command, rpc: "provider.request", args: {}, branches: [], rule: "harness.ask", layer: "local", text: command, portable: "tool:Read(${project}/docs/a.md)" };
    const { approval } = server.core.store.openApproval({ sessionId: session.id, kind: "provider", subject, argsHash: "hmac-sha256:00", expiresAt: server.time.now() + 60_000 });
    const owner = person();
    const r = await run(["agent", "approve", approval.id, "allow", "--remember", "project"], owner);
    expect(r.code, r.err).toBe(0);
    expect(owner.shown[0]).toContain("It also adds a rule: allow tool:Read(${project}/docs/a.md) in the project's shared finisher.remembered.json.");
    expect(owner.shown[0]).not.toContain(join(p.dir, "docs"));
  });

  test("--remember project on a ${workspace} card says it holds in every session's own workspace; projectLocal is refused (#687 P4)", async () => {
    const local = await server.local();
    const p = await project(local);
    const started = await run(["agent", "start", "--project", p.id, "--harness", "fake", "--prompt", "one", "--json"]);
    const { sessionInfo: session } = JSON.parse(started.out) as { sessionInfo: Session };
    await until(local, session.id, "idle");
    server.core.store.startRun(session.id, { trigger: "prompt" });
    mkdirSync(join(p.dir, "workspace", session.id, "notes"), { recursive: true });
    writeFileSync(join(p.dir, "workspace", session.id, "notes", "a.md"), "a");
    const card = () => {
      const command = `tool:Read(${rulePath(join(realpathSync.native(p.dir), "workspace", session.id, "notes", "a.md"), process.platform)})`;
      const subject = { command, rpc: "provider.request", args: {}, branches: [], rule: "harness.ask", layer: "local", text: command, portable: "tool:Read(${workspace}/notes/a.md)" };
      return server.core.store.openApproval({ sessionId: session.id, kind: "provider", subject, argsHash: "hmac-sha256:00", expiresAt: server.time.now() + 60_000 }).approval;
    };
    const refused = await run(["agent", "approve", card().id, "allow", "--remember", "projectLocal"], person());
    expect(refused.code).not.toBe(0);
    expect(refused.err).toContain("names a file of this session's workspace: it can be remembered for session or project only, not projectLocal");
    const owner = person();
    const r = await run(["agent", "approve", card().id, "allow", "--remember", "project"], owner);
    expect(r.code, r.err).toBe(0);
    expect(owner.shown[0]).toContain(
      "It also adds a rule: allow tool:Read(${workspace}/notes/a.md) in the project's shared finisher.remembered.json: agents then do this without asking at notes/a.md in every session's own workspace of this project, on this server now and on another once a person trusts the project there.",
    );
    expect(owner.shown[0]!.slice(owner.shown[0]!.indexOf("It also adds a rule"))).not.toContain(session.id);
    const denier = person();
    const d = await run(["agent", "approve", card().id, "deny", "--remember", "project"], denier);
    expect(d.code, d.err).toBe(0);
    expect(denier.shown[0]).toContain("It also adds a rule: deny tool:Read(${workspace}/notes/a.md) in the project's shared finisher.remembered.json: every session of this project is refused notes/a.md in its own workspace, on every server that trusts the project.");
    // Listed with its note.
    expect((await run(["agent", "rules", "ls", "--project", p.id])).out).toContain("allow tool:Read(${workspace}/notes/a.md)  (finisher.remembered.json)  [ignored: project not trusted]  [each session's own workspace]");
  });

  test("--remember at a scope the card does not offer is refused before the question, with the server's reason (#672)", async () => {
    const local = await server.local();
    const p = await project(local);
    const started = await run(["agent", "start", "--project", p.id, "--harness", "fake", "--prompt", "one", "--json"]);
    const { sessionInfo: session } = JSON.parse(started.out) as { sessionInfo: Session };
    await until(local, session.id, "idle");
    server.core.store.startRun(session.id, { trigger: "prompt" });
    const subject = { command: "tool:Read(/data/notes.md)", rpc: "provider.request", args: {}, branches: [], rule: "harness.ask", layer: "local", text: "tool:Read(/data/notes.md) {}" };
    const { approval } = server.core.store.openApproval({ sessionId: session.id, kind: "provider", subject, argsHash: "hmac-sha256:00", expiresAt: server.time.now() + 60_000 });
    const owner = person();
    const r = await run(["agent", "approve", approval.id, "allow", "--remember", "project"], owner);
    expect(r.code).not.toBe(0);
    expect(owner.asked).toEqual([]);
    expect(r.err).toContain("INVALID_REQUEST");
    expect(r.err).toContain("hostPath");
    expect(r.err).toContain("session or projectLocal");
    expect(server.core.store.approval(approval.id)!.status).toBe("open");
  });

  test("--remember on a card that offers no scope is refused notRememberable before the question (#672 re-check O2)", async () => {
    const local = await server.local();
    const p = await project(local);
    const started = await run(["agent", "start", "--project", p.id, "--harness", "fake", "--prompt", "one", "--json"]);
    const { sessionInfo: session } = JSON.parse(started.out) as { sessionInfo: Session };
    await until(local, session.id, "idle");
    server.core.store.startRun(session.id, { trigger: "prompt" });
    const subject = { command: "tool:Glob(src)", rpc: "provider.request", args: {}, branches: [], rule: "harness.ask", layer: "local", text: "tool:Glob(src) {}", remember: false };
    const { approval } = server.core.store.openApproval({ sessionId: session.id, kind: "provider", subject, argsHash: "hmac-sha256:01", expiresAt: server.time.now() + 60_000 });
    const owner = person();
    const r = await run(["agent", "approve", approval.id, "allow", "--remember", "session"], owner);
    expect(r.code).not.toBe(0);
    expect(owner.asked).toEqual([]);
    expect(r.err).toContain("notRememberable");
    expect(server.core.store.approval(approval.id)!.status).toBe("open");
  });

  test("agent rollback takes --to-run <seq> as its usage says (found by the e2e subagents scenario)", async () => {
    const local = await server.local();
    const p = await project(local);
    const started = await run(["agent", "start", "--project", p.id, "--harness", "fake", "--prompt", "one", "--json"]);
    const { sessionInfo: session } = JSON.parse(started.out) as { sessionInfo: Session };
    await until(local, session.id, "idle");
    // `--to-run 0` with a space: the session id is the only word (before the fix, `0` was a second one: USAGE).
    const r = await run(["agent", "rollback", session.id, "--to-run", "0", "--json"]);
    expect(r.err).not.toContain("USAGE");
    expect(r.code, r.err).toBe(0);
    expect(JSON.parse(r.out)).toMatchObject({ sessionInfo: { id: session.id }, undone: [] });
  });

  test("agent providers", async () => {
    const r = await run(["agent", "providers"]);
    expect(r.code, r.err).toBe(0);
    expect(r.out).toContain("builtin  ");
    expect(r.out).toContain("fake  available");
    expect(r.out).toContain("openrouter key: not set for the server");
    expect(r.out).toContain("local endpoint: not set");
  });
});

describe("provider keys, the local endpoint and the counsel gate from the console", () => {
  test("provider key set reads the key without echo and refuses one on the command line", async () => {
    const KEY = "sk-or-v1-consoletest0123456789";
    // On the command line: refused before anything is asked or sent.
    const argv = person(KEY);
    const inline = await run(["provider", "key", "set", "openrouter", KEY], argv);
    expect(inline.code).toBe(2);
    expect(inline.err).toContain("never from the command line");
    expect(argv.secrets).toBe(0);
    expect((await run(["provider", "key", "set", "openrouter"])).code).toBe(7);
    const anthropic = await run(["provider", "key", "set", "anthropic"], person(KEY));
    expect(anthropic.code).toBe(5);
    expect(anthropic.err).toContain("PROVIDER_UNAVAILABLE");
    const local = await run(["provider", "key", "set", "local"], person(KEY));
    expect(local.code).toBe(5);
    expect(local.err).toContain("finisherd provider local set");
    const owner = person(KEY);
    const set = await run(["provider", "key", "set", "openrouter", "--label", "team"], owner);
    expect(set.code, set.err).toBe(0);
    expect(owner.secrets).toBe(1);
    expect(owner.asked).toEqual(["Proceed? [y/N] "]);
    expect(set.out).toMatch(/Stored key \S+ \("team"\) as the server's default\./);
    const ls = await run(["provider", "key", "ls"]);
    expect(ls.out).toContain('"team"  server default');
    for (const r of [set, ls, await run(["provider", "key", "ls", "--json"]), await run(["agent", "providers", "--json"])]) {
      expect(r.out + r.err).not.toContain(KEY);
    }
    expect(owner.shown.join("\n")).not.toContain(KEY);
    expect((await run(["agent", "providers"])).out).toContain("openrouter key: set for the server");
    const id = /^(\S+)/.exec(ls.out)![1]!;
    // Removing takes the key id's first 8 characters typed back.
    expect((await run(["provider", "key", "rm", id], person("", "y"))).err).toContain("CONFIRMATION_REQUIRED");
    const removing = person();
    expect((await run(["provider", "key", "rm", id], removing)).out).toContain(`Removed key ${id}.`);
    expect(removing.asked).toEqual(["Type the key id's first 8 characters to confirm: "]);
  });

  test("provider key set refuses a terminal that cannot hide input instead of asking with an echo (L4)", async () => {
    const KEY = "sk-or-v1-noecho0123456789";
    let asked = 0;
    const shown: string[] = [];
    // Interactive, but only the echoing `ask`: no `secret`.
    const echoing: Prompt = {
      isInteractive: () => true,
      show: (text) => void shown.push(text),
      ask: async () => {
        asked++;
        return KEY;
      },
    };
    const r = await run(["provider", "key", "set", "openrouter"], echoing);
    expect(r.code).toBe(7);
    expect(r.err).toContain("CONSOLE_NEEDS_TTY");
    expect(asked).toBe(0);
    expect(r.out + r.err + shown.join("\n")).not.toContain(KEY);
    expect((await run(["provider", "key", "ls"])).out).not.toContain("server default");
  });

  test("provider local set, show, test and rm", async () => {
    const models = createServer((req, res) => {
      if (req.url === "/v1/models") res.writeHead(200, { "content-type": "application/json" }).end(JSON.stringify({ data: [{ id: "qwen3:8b" }] }));
      else res.writeHead(404).end();
    });
    await new Promise<void>((r) => models.listen(0, "127.0.0.1", r));
    const url = `http://127.0.0.1:${(models.address() as AddressInfo).port}/v1`;
    try {
      expect((await run(["provider", "local", "set", url])).code).toBe(7);
      const bad = await run(["provider", "local", "set", "ftp://127.0.0.1/v1"], person());
      expect(bad.code).toBe(5);
      const set = await run(["provider", "local", "set", url], person());
      expect(set.code, set.err).toBe(0);
      expect((await run(["provider", "local", "show"])).out.trim()).toBe(`custom  ${url}`);
      const t = await run(["provider", "local", "test"]);
      expect(t.code, t.err).toBe(0);
      expect(t.out).toContain("Models: qwen3:8b");
      expect((await run(["agent", "providers"])).out).toContain("local endpoint: custom (answers)");
    } finally {
      await new Promise((r) => models.close(r));
    }
    const down = await run(["provider", "local", "test"]);
    expect(down.code).toBe(5);
    expect(down.err).not.toContain(new URL(url).port);
    const removing = person();
    expect((await run(["provider", "local", "rm"], removing)).out).toContain("Removed the local endpoint.");
    expect(removing.shown).toContain("To confirm, type the word: local");
    expect((await run(["provider", "local", "show"])).out).toContain("No local endpoint is set.");
  });

  test("training closed-targets shows the gate and records it with a y", async () => {
    expect((await run(["training", "closed-targets"])).out).toMatch(/^pendingCounsel: /);
    expect((await run(["training", "closed-targets", "cleared"])).code).toBe(7);
    expect((await run(["training", "closed-targets", "maybe"], person())).code).toBe(2);
    const owner = person();
    const r = await run(["training", "closed-targets", "excluded"], owner);
    expect(r.code, r.err).toBe(0);
    expect(owner.shown[0]).toContain("It is audited.");
    expect(owner.asked).toEqual(["Proceed? [y/N] "]);
    expect((await run(["training", "closed-targets", "cleared"], person("", "n"))).err).toContain("CONFIRMATION_REQUIRED");
    expect((await run(["training", "closed-targets", "--json"])).out.trim()).toBe(JSON.stringify({ state: "excluded" }));
    const settings = JSON.parse(readFileSync(join(server.serverData, "settings.json"), "utf8")) as { training: unknown };
    expect(settings.training).toEqual({ closedModelTargets: "excluded" });
  });
});
