// Helpers of the "claude" e2e scenario (7D Task 16): the fake CLI's install, what it observed, a
// person answering approval cards from the console, a listing that proves nothing was written, the
// console answers the leak grep reads, and the reaping of a CLI a killed server left behind.
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { copyFileSync, existsSync, lstatSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join, posix, win32 } from "node:path";
import { TARGET_DIR, consoleRpc, log } from "./lib.mjs";

/** The release `fake-claude` cargo builds under `targetDir` for `platform` (`fake-claude.exe` on Windows). */
export const fakeClaudePath = (targetDir, platform = process.platform) =>
  (platform === "win32" ? win32 : posix).join(targetDir, "release", platform === "win32" ? "fake-claude.exe" : "fake-claude");
export const FAKE_CLAUDE = fakeClaudePath(TARGET_DIR);
export const VERSION = "2.1.321";

/** Every console answer of the run (and every refusal), named by its tag: the leak grep reads them. */
export const rpcLog = [];

/** `consoleRpc`, its answer (or refusal) kept in `rpcLog`. */
export async function rpc(server, tag, payload, opts) {
  try {
    const r = await consoleRpc(server, tag, payload, opts);
    rpcLog.push({ name: `rpc ${tag}`, text: JSON.stringify(r) });
    return r;
  } catch (e) {
    rpcLog.push({ name: `rpc ${tag} (refused)`, text: String(e?.message ?? e) });
    throw e;
  }
}

/**
 * Installs the fake CLI as Claude Code's native build lays itself out: the fake binary itself is
 * `<dir>/claude/versions/<version>`, and its sidecar (`fake-claude.json`) and the script file
 * (rewritten between processes by `setScript`) sit beside it, inside the one directory the
 * launcher grants the CLI's install (`installTreeRead`, 7D Task 14). The CLI runs on its own home
 * (plan 7D Task 19: the scenario's `CLAUDE_CONFIG_DIR`, `home`), where every CLI process records
 * itself (`observed.json`, one record per process, all sessions') and appends `{pid, argv}` to
 * the invocation log (`fake-invocations.jsonl`; under the launcher only a process granted the
 * home may write it: `auth status` and the sessions' CLIs, not `--version`).
 */
export function installFake(dir, { script, home }) {
  const versions = join(dir, "claude", "versions");
  mkdirSync(versions, { recursive: true });
  const binary = join(versions, VERSION);
  copyFileSync(FAKE_CLAUDE, binary);
  const invocationLog = join(home, "fake-invocations.jsonl");
  writeFileSync(join(versions, "fake-claude.json"), JSON.stringify({ script: "script.json", observed: "@config/observed.json", version: VERSION, invocations: [invocationLog] }));
  const setScript = (s) => writeFileSync(join(versions, "script.json"), JSON.stringify(s));
  setScript(script);
  return {
    binary,
    setScript,
    invocationLog,
    /** Every CLI process started so far, by anyone: `{pid, argv}` in start order. */
    invocations: () =>
      existsSync(invocationLog)
        ? readFileSync(invocationLog, "utf8")
            .split("\n")
            .filter(Boolean)
            .map((l) => JSON.parse(l))
        : [],
    /** One record per CLI process of the session, in start order (`[]` before the first): its argv names the session's own settings. */
    records: (serverData, sessionId) => {
      const file = join(home, "observed.json");
      return existsSync(file) ? JSON.parse(readFileSync(file, "utf8")).filter((r) => r.argv.some((a) => namesSessionDir(a, serverData, sessionId))) : [];
    },
  };
}

/**
 * Whether the argv entry `arg` names a path inside the session's folder (`<serverData>/agents/<sessionId>/`,
 * or any `…/agents/<sessionId>/`, as where the server data reached the CLI by another spelling), with
 * `/` or `\` separators: a run of backslashes (a Windows path, JSON-escaped or not) reads as one `/`.
 */
export function namesSessionDir(arg, serverData, sessionId) {
  const slashed = (s) => s.replace(/\\+/g, "/");
  const a = slashed(arg);
  return a.includes(`${slashed(serverData).replace(/\/+$/, "")}/agents/${sessionId}/`) || a.includes(`/agents/${sessionId}/`);
}

/**
 * Kills what is left of the fake CLI processes `pids` (a server killed mid-call leaves its CLI and
 * the call's shell running): each one's process group, then the process. Only a process that still
 * runs `binary` is touched (not a pid recycled since, nor one a PID namespace numbered).
 */
export function reapFakes(pids, binary) {
  for (const pid of new Set(pids)) {
    if (!Number.isInteger(pid) || pid <= 1) continue;
    let out;
    try {
      out = execFileSync("ps", ["-o", "pgid=,command=", "-p", String(pid)], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"] }).trim();
    } catch {
      continue; // gone
    }
    const m = /^(\d+)\s+(.*)$/.exec(out);
    if (m === null || !m[2].includes(binary)) continue;
    for (const target of [-Number(m[1]), pid]) {
      try {
        process.kill(target, "SIGKILL");
      } catch {
        // already gone
      }
    }
    log(`reaped the fake CLI ${pid} (group ${m[1]})`);
  }
}

/** The user lines the fake received, as texts, over all its processes. */
export const userTexts = (records) =>
  records.flatMap((r) => (r.userLines ?? []).map((l) => (typeof l.content === "string" ? l.content : (l.content ?? []).map((p) => p?.text ?? "").join("\n"))));

/** Every file under `dir` as `path sha256` lines (folders as `path/`), sorted (`[]` when the folder is missing). */
export function listing(dir) {
  if (!existsSync(dir)) return [];
  const walk = (d) =>
    readdirSync(d).flatMap((name) => {
      const p = join(d, name);
      const st = lstatSync(p);
      if (st.isDirectory()) return [`${p}/`, ...walk(p)];
      return [st.isFile() ? `${p} ${createHash("sha256").update(readFileSync(p)).digest("hex")}` : `${p} (not a file)`];
    });
  return walk(dir).sort();
}

/** The session's approval cards with this status (`undefined`: all), oldest first. */
export async function cardsOf(server, sessionId, status) {
  const r = await rpc(server, "agent.approval.list", status === undefined ? {} : { status }, { confirm: false });
  return r.approvals.filter((a) => a.session === sessionId);
}

/** The text a card's subject names (`tool:Bash(...)` for a provider's permission prompt), whatever its kind. */
export const subjectText = (card) => JSON.stringify(card.subject ?? {});

/**
 * A person at the console: answers every open card of `sessionId` that `decide` takes with allow
 * (a card it returns false for stays open), as soon as it opens. `answered` lists the cards the
 * person answered, in order; `stop()` ends the loop (again: a no-op) and throws what failed it.
 */
export function attend(server, sessionId, decide = () => true) {
  const answered = [];
  const seen = new Set();
  let running = true;
  let failure;
  const loop = (async () => {
    while (running) {
      try {
        for (const card of await cardsOf(server, sessionId, "open")) {
          if (!running) return;
          if (seen.has(card.id) || !decide(card)) continue;
          seen.add(card.id);
          await rpc(server, "agent.approval.answer", { id: card.id, decision: "allow" });
          answered.push(card);
          log(`the person allowed card ${card.kind} ${subjectText(card).slice(0, 100)}`);
        }
      } catch (e) {
        failure = e;
        return;
      }
      await new Promise((r) => setTimeout(r, 40));
    }
  })();
  return {
    answered,
    stop: async () => {
      running = false;
      await loop;
      const f = failure;
      failure = undefined;
      if (f !== undefined) throw f;
    },
  };
}

/** Polls the async `f` until it answers something, up to `ms`. */
export async function until(what, f, ms) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await f();
    if (v) return v;
    if (Date.now() > end) throw new Error(`timed out waiting for ${what}`);
    await new Promise((r) => setTimeout(r, 40));
  }
}

/**
 * What the user's own `claude auth login` leaves in Claude Code's home (plan 7D Task 19; the
 * scenario's temporary `CLAUDE_CONFIG_DIR`, never the user's): `.credentials.json` and
 * `.claude.json` with the account's profile, which `auth status` names the account from. Written
 * by the scenario, never by finisherd (a repeat is the account switching).
 */
export function signIn(home, email) {
  mkdirSync(home, { recursive: true, mode: 0o700 });
  writeFileSync(join(home, ".credentials.json"), '{"claudeAiOauth":"e2e-only"}', { mode: 0o600 });
  writeFileSync(join(home, ".claude.json"), JSON.stringify({ oauthAccount: { emailAddress: email, organizationUuid: `org-of-${email}` } }), { mode: 0o600 });
}

/**
 * Every regular file under `roots` but the `skip`ped ones (a path, or a folder ending in `/`), as
 * leak-grep sources `{name, text}` (bytes read as latin1).
 */
export function filesForGrep(roots, skip) {
  const skipped = (p) => skip.some((s) => (s.endsWith("/") ? `${p}/`.startsWith(s) : p === s));
  const walk = (d) =>
    readdirSync(d).flatMap((name) => {
      const p = join(d, name);
      if (skipped(p)) return [];
      const st = lstatSync(p);
      if (st.isDirectory()) return walk(p);
      return st.isFile() ? [{ name: p, text: readFileSync(p, "latin1") }] : [];
    });
  return roots.filter((r) => existsSync(r)).flatMap(walk);
}
