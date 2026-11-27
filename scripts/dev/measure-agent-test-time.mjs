#!/usr/bin/env node
// Dev-only: measures how long agent sessions spent on test and build commands, from Claude Code
// transcripts. Pairs each Bash tool_use with its tool_result (foreground) or with the
// <task-notification> naming the same tool-use id (background), classifies the command and
// prints totals per category. Times include waiting on a loaded machine.
//
// Usage: node scripts/dev/measure-agent-test-time.mjs [--hours 24] [--json] <transcript dirs or files...>
// Example: node scripts/dev/measure-agent-test-time.mjs ~/.claude*/projects/*finisher*
import { readdirSync, readFileSync, statSync } from "node:fs";
import { join } from "node:path";

const args = process.argv.slice(2);
let hours = 24;
let json = false;
const roots = [];
for (let i = 0; i < args.length; i++) {
  if (args[i] === "--hours") hours = Number(args[++i]);
  else if (args[i] === "--json") json = true;
  else roots.push(args[i]);
}
if (roots.length === 0) {
  console.error("usage: measure-agent-test-time.mjs [--hours N] [--json] <dirs|files...>");
  process.exit(2);
}
const since = Date.now() - hours * 3600e3;

function files(p) {
  const s = statSync(p);
  if (s.isFile()) return p.endsWith(".jsonl") ? [p] : [];
  return readdirSync(p).flatMap((n) => files(join(p, n)));
}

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
function classify(cmd) {
  for (const seg of cmd.split(/&&|\|\||;|\||\n/)) {
    const s = seg.trim().replace(PREFIX, "");
    if (!RUNNERS.test(s)) continue;
    for (const [re, name] of RULES) if (re.test(s)) return name(s);
  }
  return null;
}

const runs = [];
let activeMs = 0;
for (const root of roots) {
  for (const f of files(root)) {
    const pending = new Map(); // tool_use id -> {t, cmd, bg}
    let lastT = null;
    for (const line of readFileSync(f, "utf8").split("\n")) {
      if (!line.startsWith("{")) continue;
      let d;
      try { d = JSON.parse(line); } catch { continue; }
      if (!d.timestamp || !d.message) continue;
      const t = Date.parse(d.timestamp);
      if (t < since) continue;
      if (lastT !== null && t - lastT < 15 * 60e3) activeMs += t - lastT;
      lastT = t;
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
          let id = null;
          let viaNotify = false;
          if (c.type === "tool_result") id = c.tool_use_id;
          const text = typeof c.text === "string" ? c.text : "";
          const m = text.match(/<task-notification>[\s\S]*?<tool-use-id>(\S+?)<\/tool-use-id>/);
          if (m) { id = m[1]; viaNotify = true; }
          const p = id && pending.get(id);
          if (!p) continue;
          if (p.bg && !viaNotify) continue; // the immediate "started in background" result
          pending.delete(id);
          const cat = classify(p.cmd);
          if (cat) runs.push({ cat, ms: t - p.t, bg: p.bg, file: f, cmd: p.cmd.slice(0, 300) });
        }
      }
    }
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
if (json) {
  console.log(JSON.stringify({ hours, activeH: activeMs / 3600e3, rows: Object.fromEntries(rows), runs }, null, 1));
} else {
  const h = (ms) => (ms / 3600e3).toFixed(2);
  const m = (ms) => (ms / 60e3).toFixed(1);
  const total = runs.reduce((s, r) => s + r.ms, 0);
  console.log(`window ${hours} h, active agent time ~${h(activeMs)} h, test/build ${h(total)} h in ${runs.length} runs`);
  console.log("category".padEnd(44), "runs  total_h  fg_h   bg_h   avg_min  max_min");
  for (const [k, e] of rows) {
    console.log(k.slice(0, 44).padEnd(44), String(e.n).padStart(4), h(e.ms).padStart(8), h(e.fg).padStart(6), h(e.bg).padStart(6), m(e.ms / e.n).padStart(8), m(e.max).padStart(8));
  }
}
