// Portable entries the stricter schema refuses (#751: a ':' since #717, a Windows device name):
// skipped as `refusedSegment` with their effect and command, and said so loudly by `agent rules
// ls` and the `project trust` prompt, with the fix: `rm <id> --project`, then rename the file or
// deny its host path on each server (a deny), or remember it again for this machine (an allow).
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import "../src/agent/store.ts";
import { REMEMBERED_FILE } from "../src/agent/remembered-file.ts";
import { encodeRemembered } from "../src/agent/rules-file.ts";
import { skippedLines } from "../src/agent/console-rules.ts";
import { runConsole } from "../src/console/main.ts";
import type { Prompt } from "../src/console/prompt.ts";
import { AgentServer, open } from "./support/agent-server.ts";
import { person } from "./support/person.ts";
import { addAsset, commit, ok, tx } from "./support/ndjson-client.ts";

let tmp: string;
let server: AgentServer;

beforeEach(() => {
  tmp = mkdtempSync(join(tmpdir(), "finisherd-agent-refused-"));
  const serverData = join(tmp, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  server = new AgentServer(serverData);
});

afterEach(async () => {
  await server.stop();
  rmSync(tmp, { recursive: true, force: true });
});

let n = 0;
const id = () => `01T${String(++n).padStart(23, "0")}`;

async function setUp() {
  await server.start();
  const local = await server.local();
  const dir = join(tmp, "P");
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir, name: "P", rate: "30" })).projectId;
  ok(await commit(local, projectId, tx(id(), 0, [addAsset()])));
  await open(server.core, local, projectId);
  const owner = await server.console();
  return { owner, projectId, dir };
}

const NOT_A_TERMINAL: Prompt = { isInteractive: () => false, show: () => undefined, ask: async () => "" };
async function run(argv: string[], prompt: Prompt = NOT_A_TERMINAL) {
  let out = "";
  let err = "";
  const exit = await runConsole([...argv, "--server-data", server.serverData], { prompt, output: { out: (t) => void (out += `${t}\n`), err: (t) => void (err += `${t}\n`) } });
  return { exit, out, err };
}

const DENY = { id: "colon", effect: "deny", command: "tool:Read(${project}/docs/a:b.md)" };
const ALLOW = { id: "nul", effect: "allow", command: "tool:Read(${project}/NUL)" };
const GOOD = { id: "d1", effect: "deny", command: "tool:Read(${project}/docs/secret.md)" };
const DENY_LINE =
  "skipped in finisher.remembered.json: colon (refusedSegment): deny tool:Read(${project}/docs/a:b.md) does NOT apply on any server: a path segment holds ':' or is a Windows device name. Remove the line with `finisherd agent rules rm colon --project <p>`, then rename the file, or deny its host path on each server (`finisherd agent rules add deny 'tool:Read(<absolute path to the project>/docs/a:b.md)' --project <p>`).";
const ALLOW_LINE =
  "skipped in finisher.remembered.json: nul (refusedSegment): allow tool:Read(${project}/NUL) lifts nothing: a path segment holds ':' or is a Windows device name. Remove the line with `finisherd agent rules rm nul --project <p>`; answer the card again and remember it for this machine (projectLocal).";
const write = (dir: string, portable: unknown[]) => writeFileSync(join(dir, REMEMBERED_FILE), encodeRemembered({ version: 1, rules: [], portable }));

describe("a refused portable entry is said loudly (#751)", () => {
  test("agent rules ls prints the exact lines; --json carries the effect and the command", async () => {
    const { projectId, dir } = await setUp();
    write(dir, [DENY, ALLOW, GOOD, { id: "bad", effect: "deny", command: "tool:Read(${project}/..)" }]);
    const ls = await run(["agent", "rules", "ls", "--project", projectId]);
    expect(ls.exit).toBe(0);
    const lines = ls.out.split("\n");
    expect(lines).toContain(DENY_LINE);
    expect(lines).toContain(ALLOW_LINE);
    expect(lines).toContain("skipped in finisher.remembered.json: bad (invalid)");
    const json = JSON.parse((await run(["agent", "rules", "ls", "--project", projectId, "--json"])).out) as { rememberedSkipped: unknown[] };
    // In the file's order, which is by the id's hash (#687 Q9), so compared as a set.
    const want = [{ id: "colon", reason: "refusedSegment", effect: "deny", command: DENY.command }, { id: "nul", reason: "refusedSegment", effect: "allow", command: ALLOW.command }, { id: "bad", reason: "invalid" }];
    expect(json.rememberedSkipped).toHaveLength(want.length);
    expect(json.rememberedSkipped).toEqual(expect.arrayContaining(want));
  });

  test("the project trust prompt shows the same lines before the confirmation", async () => {
    const { projectId, dir } = await setUp();
    write(dir, [DENY, ALLOW]);
    const p = person();
    const trusted = await run(["project", "trust", projectId], p);
    expect(trusted.exit).toBe(0);
    const confirm = p.shown.findIndex((t) => t.startsWith(`This trusts project ${projectId}`));
    expect(confirm).toBeGreaterThan(0);
    const deny = p.shown.indexOf(DENY_LINE);
    const allow = p.shown.indexOf(ALLOW_LINE);
    expect(deny).toBeGreaterThanOrEqual(0);
    expect(allow).toBeGreaterThan(deny);
    expect(allow).toBeLessThan(confirm);
  });

  test("rm <id> --project takes the refused line out, the rest byte-stable, audited", async () => {
    const { owner, projectId, dir } = await setUp();
    // A ULID-shaped id: an audit row keeps only such ids in its details (#744 tracks the others).
    const refused = { ...DENY, id: "01KAAAAAAAAAAAAAAAAAAAAAAA" };
    write(dir, [refused, GOOD, ALLOW]);
    const removed = await run(["agent", "rules", "rm", refused.id, "--project", projectId], person());
    expect(removed.out).toContain(`Removed rule ${refused.id}.`);
    expect(readFileSync(join(dir, REMEMBERED_FILE)).equals(encodeRemembered({ version: 1, rules: [], portable: [GOOD, ALLOW] }))).toBe(true);
    const { entries } = ok<{ entries: Array<{ kind: string; details: Record<string, unknown> }> }>(await owner.call("auth.audit.list", { kind: "agent.rule.remove" }));
    expect(entries.map((e) => e.details)).toContainEqual({ rpc: "agent.rules.remove", ruleId: refused.id, layer: "project", projectId });
  });

  test.runIf(process.platform !== "win32")("the hinted local deny of the host path is accepted (a ':' in a host path is a rule command)", async () => {
    const { projectId, dir } = await setUp();
    const command = `tool:Read(${join(dir, "docs", "a:b.md")})`;
    const added = await run(["agent", "rules", "add", "deny", command, "--project", projectId], person());
    expect(added.exit).toBe(0);
    expect(added.out).toContain(`local  deny ${command}`);
  });

  test("a refused ${workspace} deny hints each session's own folder, exactly: no `*`, which crosses `/` in a tool rule (#763)", () => {
    const [line] = skippedLines([{ id: "w", reason: "refusedSegment", effect: "deny", command: "tool:Read(${workspace}/docs/a:b.md)" }]);
    expect(line).toBe(
      "skipped in finisher.remembered.json: w (refusedSegment): deny tool:Read(${workspace}/docs/a:b.md) does NOT apply on any server: a path segment holds ':' or is a Windows device name. Remove the line with `finisherd agent rules rm w --project <p>`, then rename the file, or deny its host path in each session's workspace on each server (`finisherd agent rules add deny 'tool:Read(<absolute path to the project>/workspace/<session>/docs/a:b.md)' --project <p>`, once for each session, and again for each session started later).",
    );
    expect(line).not.toContain("workspace/*");
  });
});
