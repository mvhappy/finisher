// The `presence` step's node side (#321, arch D50 plan Tasks 8-9): the scripted agent the
// client-path run's server is started with, and the check that the server stored nothing of
// presence. Test tooling, never shipped.
//
// The agent is the `fake` harness (`apps/finisherd/src/agent/fake.ts`), which exists only in a
// test-hooks fin-node run with `FIN_TEST_HOOKS=1`; its one turn spawns, through the session's
// sandbox, a child that reads `AGENT_FILE` (found by walking up from its workspace,
// `<project>/workspace/<session>`), trims the item named there with the release `fin` (one commit
// on the session's branch, as the e2e `hooks` scenario's turns do) and waits while that file is
// there: the run stays live, so the server keeps the session's presence up, until the spec
// removes the file.
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

/** The file the agent's turn reads its item from and waits on, in the project folder. */
export const AGENT_FILE = "presence-agent.json";

/** The turn's child, run as `node -e CHILD <fin>`. */
const CHILD = [
  'const fs = require("node:fs"), path = require("node:path"), cp = require("node:child_process");',
  "const fin = process.argv[1];",
  "let dir = process.cwd(), file;",
  `for (let i = 0; i < 6 && file === undefined; i++) { const f = path.join(dir, ${JSON.stringify(AGENT_FILE)}); if (fs.existsSync(f)) file = f; else dir = path.dirname(dir); }`,
  `if (file === undefined) { console.error("no ${AGENT_FILE} above " + process.cwd()); process.exit(3); }`,
  'const { item } = JSON.parse(fs.readFileSync(file, "utf8"));',
  'const r = cp.spawnSync(fin, ["item", "trim", item, "--end", "-1/30"], { stdio: "inherit" });',
  "if (r.status !== 0) process.exit(r.status ?? 1);",
  "const until = Date.now() + 300000, cell = new Int32Array(new SharedArrayBuffer(4));",
  "while (fs.existsSync(file) && Date.now() < until) Atomics.wait(cell, 0, 0, 100);",
].join("\n");

/** `FIN_TEST_FAKE_SCRIPTS`' content: one script, one turn (the child, then the turn's end). */
export function fakeAgentScripts(fin: string): unknown[] {
  return [{ name: "presence", turns: [[{ spawn: [process.execPath, "-e", CHILD, fin] }, { emit: [{ type: "turnCompleted", stopReason: "endTurn" }] }]] }];
}

/** The server's agent settings for the run: `fin` for its sessions, neither real CLI. */
export const agentSettings = (fin: string) => ({ finPath: fin, claudeCode: { enabled: false }, codex: { enabled: false } });

/**
 * Every file under `dirs` whose bytes hold `needle` (sockets and other non-files skipped). A file
 * the running server holds an OS lock on (Windows' `LockFileEx` byte-range locks make reading it
 * fail with `EBUSY`: its server, database, lease and font lock files) cannot be read; it is listed
 * in `locked` with its size instead (6F Task 25).
 */
export function filesHolding(dirs: readonly string[], needle: string, locked: Array<{ path: string; size: number }> = [], read: (path: string) => Buffer = readFileSync): string[] {
  const want = Buffer.from(needle, "utf8");
  const out: string[] = [];
  const holds = (p: string, size: number): boolean => {
    try {
      return read(p).includes(want);
    } catch (e) {
      if ((e as NodeJS.ErrnoException).code !== "EBUSY") throw e;
      locked.push({ path: p, size });
      return false;
    }
  };
  const walk = (dir: string): void => {
    for (const name of readdirSync(dir)) {
      const p = join(dir, name);
      let st;
      try {
        st = statSync(p);
      } catch {
        continue; // removed meanwhile
      }
      if (st.isDirectory()) walk(p);
      else if (st.isFile() && holds(p, st.size)) out.push(p);
    }
  };
  for (const d of dirs) walk(d);
  return out;
}
