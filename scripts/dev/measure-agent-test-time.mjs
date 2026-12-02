#!/usr/bin/env node
// Dev-only: measures how long agent sessions spent on test and build commands, from their
// transcripts, and prints totals per category. Times are wall time and include waiting on a
// loaded machine.
// - Claude Code (`~/.claude*/projects/...`): each Bash tool_use paired with its tool_result
//   (foreground) or with the <task-notification> naming the same tool-use id (background).
// - Codex (`~/.codex*/sessions/...`): each shell call paired with its output by call_id, for
//   sessions whose working directory matches `--cwd`. A command still running when its call
//   yields is followed through its `write_stdin` polls to the exit code and counts as background
//   (bg_h): it outlived its call, which on Codex is most runs longer than its ~1 s yield.
// T3 child threads run as such sessions, or as Claude projects of their own worktree.
//
// Usage: node scripts/dev/measure-agent-test-time.mjs [--hours 24] [--json] [--cwd <regex>] [--split <ISO time>] <dirs or files...>
// --split prints each category's run count and p50/p75 minutes before and after that time.
// Example: node scripts/dev/measure-agent-test-time.mjs --cwd finisher ~/.claude*/projects/*finisher* ~/.codex*/sessions
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

// Ordered: the first matching rule names the category.
const RULES = [
  [/scripts\/land-check\.sh/, () => "land-check"],
  [/gates\.mjs|pnpm (run )?gates\b/, () => "gates"],
  [/cargo clippy/, () => "cargo clippy"],
  [/cargo nextest|cargo test/, (c) => {
    const pkgs = [...new Set([...c.matchAll(/-p\s+([\w-]+)/g)].map((m) => m[1]))];
    if (/--workspace/.test(c)) return "cargo test --workspace";
    return pkgs.length ? `cargo test -p ${pkgs.join(",")}` : "cargo test (other)";
  }],
  [/cargo (build|check)/, (c) => (/--release/.test(c) ? "cargo build --release" : `cargo ${/cargo check/.test(c) ? "check" : "build"}`)],
  [/vitest|pnpm (-C|--filter|--dir)\s+\S+\s+(run\s+)?test|pnpm (run )?test/, (c) => {
    const f = c.match(/([\w./-]+\.(?:test|spec)\.[mc]?[jt]sx?)/);
    const app = c.match(/(apps|packages)\/[\w-]+/);
    return f ? `vitest ${f[1].split("/").slice(-1)[0]}` : `vitest ${app ? app[0] : "(suite)"}`;
  }],
  [/build-addon|fin-node.*build|napi build/, () => "addon build"],
  [/tsc\b|typecheck/, () => "typecheck"],
];

// Only segments that run a tool count: `grep gates.mjs` or `cat x.test.ts` must not.
const RUNNERS = /^(node|pnpm|npx|cargo|bash|sh|scripts\/|\.\/scripts\/|vitest)/;
const PREFIX = /^(?:\w+=\S*\s+|rtk\s+|nice(?:\s+-n\s*-?\d+)?\s+|timeout\s+\S+\s+|fnox exec --\s+|time\s+|env\s+|export\s+[^;&|]*?(?=$))+/;

/** The category of a shell command line, or null when it runs no test or build. */
export function classify(cmd) {
  for (const seg of cmd.split(/&&|\|\||;|\||\n/)) {
    const s = seg.trim().replace(PREFIX, "");
    if (!RUNNERS.test(s)) continue;
    for (const [re, name] of RULES) if (re.test(s)) return name(s);
  }
  return null;
}

/**
 * The command strings a Codex call ran: a `function_call`'s `cmd`/`command` argument (a string or
 * an argv list), or the `cmd:` string literals of a code-mode `custom_tool_call` script.
 */
export function codexCommands(payload) {
  if (payload.type === "function_call") {
    let a;
    try { a = JSON.parse(payload.arguments ?? "{}"); } catch { return []; }
    const c = a.cmd ?? a.command;
    return [Array.isArray(c) ? c.join(" ") : c].filter((x) => typeof x === "string");
  }
  if (payload.type === "custom_tool_call" && typeof payload.input === "string") {
    return [...payload.input.matchAll(/\bcmd:\s*(?:`([^`]*)`|"((?:[^"\\]|\\.)*)"|'([^']*)')/g)].map((m) => m[1] ?? m[2] ?? m[3]);
  }
  return [];
}

/** The session ids a Codex call polls with `write_stdin`. */
export function codexPolls(payload) {
  if (payload.type === "function_call") {
    if (payload.name !== "write_stdin") return [];
    try { return [JSON.parse(payload.arguments ?? "{}").session_id].filter(Number.isInteger); } catch { return []; }
  }
  if (payload.type === "custom_tool_call" && typeof payload.input === "string") {
    return [...payload.input.matchAll(/write_stdin\(\s*\{[^}]*?session_id\s*:\s*(\d+)/g)].map((m) => Number(m[1]));
  }
  return [];
}

/** The JSON result objects in a Codex call's output (a string, or a list of text items). */
export function codexResults(output) {
  const texts = typeof output === "string" ? [output] : Array.isArray(output) ? output.map((o) => o?.text ?? "") : [];
  const out = [];
  for (const text of texts) {
    try {
      const v = JSON.parse(text);
      if (v && typeof v === "object") out.push(v);
    } catch {
      // The plain-text form: "Process running with session ID N" / "Process exited with code N".
      const run = text.match(/Process running with session ID (\d+)/);
      const exit = text.match(/Process exited with code (-?\d+)/);
      if (run) out.push({ session_id: Number(run[1]) });
      else if (exit) out.push({ exit_code: Number(exit[1]) });
    }
  }
  return out;
}

/**
 * Test and build runs in one transcript's parsed records (Claude or Codex, told apart by Codex's
 * `session_meta`), and its active time (gaps over 15 min between records count as idle).
 */
export function measureTranscript(lines, { since = 0, cwdFilter = null } = {}) {
  const runs = [];
  let activeMs = 0;
  let lastT = null;
  const active = (t) => {
    if (t < since) return false;
    if (lastT !== null && t - lastT < 15 * 60e3) activeMs += t - lastT;
    lastT = t;
    return true;
  };
  const record = (cmd, start, end, bg) => {
    const cat = classify(cmd);
    if (cat) runs.push({ cat, start: new Date(start).toISOString(), ms: end - start, bg, cmd: cmd.slice(0, 300) });
  };
  const pending = new Map();
  const meta = lines.find((d) => d.type === "session_meta");
  if (meta) {
    if (cwdFilter && !cwdFilter.test(meta.payload?.cwd ?? "")) return { runs, activeMs };
    // A command still running when its call yields returns a `session_id`; later `write_stdin`
    // polls of that session end it when one returns an `exit_code`.
    const sessions = new Map();
    for (const d of lines) {
      if (!d.timestamp || d.type !== "response_item") continue;
      const t = Date.parse(d.timestamp);
      if (!active(t)) continue;
      const p = d.payload ?? {};
      if (p.type === "function_call" || p.type === "custom_tool_call") {
        const cmds = codexCommands(p);
        const polls = codexPolls(p);
        if (cmds.length || polls.length) pending.set(p.call_id, { t, cmd: cmds.join(" ; "), polls });
      } else if (p.type === "function_call_output" || p.type === "custom_tool_call_output") {
        const q = pending.get(p.call_id);
        if (!q) continue;
        pending.delete(p.call_id);
        const results = codexResults(p.output);
        const exited = results.some((r) => "exit_code" in r && !("session_id" in r));
        for (const sid of q.polls) {
          const s = sessions.get(sid);
          if (s && exited) {
            sessions.delete(sid);
            record(s.cmd, s.t, t, true);
          }
        }
        if (!q.cmd) continue;
        const running = results.find((r) => "session_id" in r && !("exit_code" in r));
        if (running) sessions.set(running.session_id, { t: q.t, cmd: q.cmd });
        else record(q.cmd, q.t, t, false);
      }
    }
    return { runs, activeMs };
  }
  for (const d of lines) {
    if (!d.timestamp || !d.message) continue;
    const t = Date.parse(d.timestamp);
    if (!active(t)) continue;
    const content = d.message.content;
    if (d.type === "assistant" && Array.isArray(content)) {
      for (const c of content) {
        if (c.type === "tool_use" && c.name === "Bash" && c.input?.command) {
          pending.set(c.id, { t, cmd: c.input.command, bg: !!c.input.run_in_background });
        }
      }
    } else if (d.type === "user") {
      const items = typeof content === "string" ? [{ type: "text", text: content }] : content ?? [];
      for (const c of items) {
        let id = c.type === "tool_result" ? c.tool_use_id : null;
        const text = typeof c.text === "string" ? c.text : "";
        const m = text.match(/<task-notification>[\s\S]*?<tool-use-id>(\S+?)<\/tool-use-id>/);
        if (m) id = m[1];
        const p = id && pending.get(id);
        if (!p || (p.bg && !m)) continue; // a background run's immediate "started" result
        pending.delete(id);
        record(p.cmd, p.t, t, p.bg);
      }
    }
  }
  return { runs, activeMs };
}

function files(p) {
  const s = statSync(p);
  if (s.isFile()) return p.endsWith(".jsonl") ? [p] : [];
  return readdirSync(p).flatMap((n) => files(join(p, n)));
}

function parseLines(f) {
  const out = [];
  for (const line of readFileSync(f, "utf8").split("\n")) {
    if (!line.startsWith("{")) continue;
    try { out.push(JSON.parse(line)); } catch { /* a torn last line */ }
  }
  return out;
}

function main(args) {
  let hours = 24;
  let json = false;
  let cwdFilter = null;
  let split = null;
  const roots = [];
  for (let i = 0; i < args.length; i++) {
    if (args[i] === "--hours") hours = Number(args[++i]);
    else if (args[i] === "--json") json = true;
    else if (args[i] === "--cwd") cwdFilter = new RegExp(args[++i]);
    else if (args[i] === "--split") split = Date.parse(args[++i]);
    else roots.push(args[i]);
  }
  if (roots.length === 0) {
    console.error("usage: measure-agent-test-time.mjs [--hours N] [--json] [--cwd <regex>] [--split <ISO time>] <dirs|files...>");
    process.exit(2);
  }
  const since = Date.now() - hours * 3600e3;
  const runs = [];
  let activeMs = 0;
  for (const root of roots) {
    for (const f of files(root)) {
      const r = measureTranscript(parseLines(f), { since, cwdFilter });
      runs.push(...r.runs.map((x) => ({ ...x, file: f })));
      activeMs += r.activeMs;
    }
  }
  const by = new Map();
  for (const r of runs) {
    const e = by.get(r.cat) ?? { n: 0, ms: 0, fg: 0, bg: 0, max: 0 };
    e.n++; e.ms += r.ms; e.max = Math.max(e.max, r.ms);
    if (r.bg) e.bg += r.ms; else e.fg += r.ms;
    by.set(r.cat, e);
  }
  const rows = [...by.entries()].sort((a, b) => b[1].ms - a[1].ms);
  if (split !== null) {
    printSplit(runs, split);
    return;
  }
  if (json) {
    console.log(JSON.stringify({ hours, activeH: activeMs / 3600e3, rows: Object.fromEntries(rows), runs }, null, 1));
    return;
  }
  const h = (ms) => (ms / 3600e3).toFixed(2);
  const m = (ms) => (ms / 60e3).toFixed(1);
  const total = runs.reduce((s, r) => s + r.ms, 0);
  console.log(`window ${hours} h, active agent time ~${h(activeMs)} h, test/build ${h(total)} h in ${runs.length} runs`);
  console.log("category".padEnd(44), "runs  total_h  fg_h   bg_h   avg_min  max_min");
  for (const [k, e] of rows) {
    console.log(k.slice(0, 44).padEnd(44), String(e.n).padStart(4), h(e.ms).padStart(8), h(e.fg).padStart(6), h(e.bg).padStart(6), m(e.ms / e.n).padStart(8), m(e.max).padStart(8));
  }
}

/** Run count and p50/p75 minutes per category, before and after `at` (epoch ms). */
export function splitRows(runs, at) {
  const by = new Map();
  for (const r of runs) {
    const e = by.get(r.cat) ?? { before: [], after: [] };
    (Date.parse(r.start) < at ? e.before : e.after).push(r.ms);
    by.set(r.cat, e);
  }
  const q = (a, p) => {
    if (a.length === 0) return null;
    const s = [...a].sort((x, y) => x - y);
    return s[Math.min(s.length - 1, Math.floor(p * s.length))] / 60e3;
  };
  return [...by.entries()]
    .map(([cat, e]) => ({
      cat,
      before: { n: e.before.length, p50: q(e.before, 0.5), p75: q(e.before, 0.75) },
      after: { n: e.after.length, p50: q(e.after, 0.5), p75: q(e.after, 0.75) },
    }))
    .sort((a, b) => b.before.n + b.after.n - (a.before.n + a.after.n));
}

function printSplit(runs, at) {
  const f = (v) => (v === null ? "-" : v.toFixed(1)).padStart(6);
  console.log(`split at ${new Date(at).toISOString()}`);
  console.log("category".padEnd(44), " n_bef   p50   p75 |  n_aft   p50   p75  (min)");
  for (const r of splitRows(runs, at)) {
    const b = r.before;
    const a = r.after;
    console.log(r.cat.slice(0, 44).padEnd(44), String(b.n).padStart(6), f(b.p50), f(b.p75), "|", String(a.n).padStart(6), f(a.p50), f(a.p75));
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) main(process.argv.slice(2));
