// The "fork" scenario (P0 Task 4; fc §2.4 gate 1): a bundled plugin's tree copied under another
// id behaves exactly as the original, so no feature depends on who published a plugin. The fork is
// addressed by its qualified id (fc §2.3, last paragraph) and compared by behaviour: outputs, written
// records minus the plugin id, and profile findings. The provenance rows are asserted as the
// expected differences (a bundled tree is refused by `fin-plugin` as a reserved publisher's; the
// fork's install warns `thirdPartyCode` for code, and its journal entries are keyed hashes where the
// bundled plugin's carry its name). `speech.mjs` step 9 is the fork leg of `@finisher/speech`.
//   1. `@finisher/captions-basic` forked to `@e2e/captions-basic`: `fin-plugin validate` and
//      `fin-plugin test --profile content` pass on the fork (and refuse the bundled tree's
//      reserved publisher); the fork is published to a throwaway registry and installed (content:
//      no `thirdPartyCode`);
//   2. for each of `bold`, `clean`, `punch`: `fin style add --from` the bundled pack and the fork,
//      in two copies of one project, give style records equal but for `origin`'s plugin id; the
//      caption each style draws gives the same plan (`fin eval frame`) and, where a GPU and the
//      warmed font cache (`FIN_FONT_CACHE`) are there, the same frame (`fin look`: the same PNG
//      bytes), which shows eval reads nothing by publisher;
//   3. the SDK examples (`fork-examples.mjs`), skipped with `SKIP fork: examples need <platform>`
//      where they do not list this host;
//   4. `@finisher/formats` forked to `@e2e/formats` (`fork-formats.mjs`): `fin render --check` of each
//      template, and where a GPU and the font cache are there a render of `av1-web`, answer the same from
//      either pack, and a bare name still reaches the bundled pack's;
//   5. `@finisher/agents` forked to `@e2e/agents` (`fork-agents.mjs`): `--profile content` passes,
//      all `fin guide` topics and saved prompts match by content, and `fake-claude` sessions for
//      `--role @finisher/agents:editor` and `--role @e2e/agents:editor` get the same system prompt
//      hash and tool list (those sessions are skipped on Windows, `editorSessionsSkip`);
//   6. the journal names the bundled plugin and keys the fork, and holds no free text.
import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { FIN, FIN_PLUGIN, ROOT, assertEqual, fin, live, log, removeTmp, scenarioTmp, socketCall, startServer, stopServer, storedEntries, waitFor } from "./lib.mjs";
import { FAKE_CLAUDE, installFake, signIn } from "./claude-lib.mjs";
import { filesUnder, leaks } from "./diagnostics-lib.mjs";
import { EDITOR_PROMPT, FAKE_ACCOUNT, FAKE_CLAUDE_SCRIPT, FORK as AGENTS_FORK, agentsLeg, editorSessionsSkip } from "./fork-agents.mjs";
import { styleRecordsDiff } from "./fork-cases.mjs";
import { examplesLeg } from "./fork-examples.mjs";
import { FORK as FORMATS_FORK, formatsLeg } from "./fork-formats.mjs";
import { installFork, runProfile } from "./fork-lib.mjs";
import { TEST_NATIVE_DIR, testHooksFinNode } from "./fixture.mjs";
import { API, PLATFORM, examplesRunHere, startOrigin } from "./plugin-code-lib.mjs";
import { realCache, seedFonts } from "./reel-real.mjs";
import { untag } from "./ids.mjs";

const step = (n, text) => log(`step ${n}: ${text}`);
const need = (cond, what) => {
  if (!cond) throw new Error(what);
};
const BUNDLED = "@finisher/captions-basic";
const FORK = "@e2e/captions-basic";
const PACK_DIR = join(ROOT, "resources", "plugins", "bundled", "captions-basic");
const STYLES = ["bold", "clean", "punch"];
const SWITCHES = ["FIN_DIAGNOSTICS", "FIN_TRAINING", "DO_NOT_TRACK"];
const SIZE = "1080x1920";
/** The words each style's caption speaks, one block per style, two seconds apart. */
const WORDS = ["Forks", "behave", "alike"];

// Builds the Rust example (for the examples' leg) and `fake-claude` (for the agents' leg).
export const SCENARIO = {
  order: 70,
  builds: [
    ["cargo", ["build", "--release", "-p", "example-rust-tools", "--bin", "rust-tools"]],
    ["cargo", ["build", "--release", "-p", "fin-agent-fakes", "--bin", "fake-claude"]],
  ],
  deadlineFactor: 4,
};

/** `fin-plugin validate <dir>`: exit status and JSON (the error's, on failure). */
function validate(dir) {
  const r = spawnSync(FIN_PLUGIN, ["validate", dir], { cwd: ROOT, encoding: "utf8", timeout: 60_000 });
  const text = (r.status === 0 ? r.stdout : r.stderr).trim();
  let json;
  try {
    json = JSON.parse(text);
  } catch {}
  log(`fin-plugin validate ${dir} (exit ${r.status}) → ${text.slice(0, 160)}`);
  return { status: r.status, json };
}

/** One project whose three caption tracks hold the words in each of the three styles copied from `plugin`'s pack. */
function captionsProject(sd, tmp, name, plugin) {
  const dir = join(tmp, name);
  const created = fin(sd, tmp, ["project", "create", dir, "--name", name]);
  const f = (args) => fin(sd, dir, args);
  const styles = {};
  for (const [i, style] of STYLES.entries()) {
    const track = f(["track", "add", "--kind", "caption"]).bindings.$track;
    const added = f(["style", "add", "--name", style, "--from", `${plugin}:${style}`]);
    assertEqual(added.resolved.pack.id, plugin, `the ${style} style's pack`);
    styles[style] = added.bindings.$style;
    const words = WORDS.map((text, k) => ({ text, start: String(2 * i + 0.4 * k), end: String(2 * i + 0.4 * (k + 1)) }));
    writeFileSync(join(dir, `words-${style}.json`), JSON.stringify(words));
    f(["caption", "import", "--track", track, "--words", `words-${style}.json`, "--style", styles[style]]);
  }
  return { dir, projectId: created.project.projectId, styles, f };
}

/** The project's style records by name (the snapshot's own copy of each style). */
async function styleRecords(server, project) {
  const snap = await socketCall(server, "snapshot.get", { projectId: project.projectId, branch: "main" });
  const styles = Object.values(snap.project.styles);
  return Object.fromEntries(STYLES.map((s) => [s, styles.find((x) => x.id === project.styles[s])]));
}

const sha256 = (path) => createHash("sha256").update(readFileSync(path)).digest("hex");

export async function run() {
  const started = Date.now();
  const saved = Object.fromEntries(SWITCHES.map((k) => [k, process.env[k]]));
  let tmp;
  let server;
  let origin;
  try {
    for (const k of SWITCHES) delete process.env[k];
    const runExamples = examplesRunHere();
    let examplesNote = runExamples ? undefined : `SKIP fork: examples need a platform the example plugins list (not ${PLATFORM})`;
    if (runExamples && (await testHooksFinNode()).sandboxStatus().plugin.kind === "unavailable") examplesNote = "SKIP fork: the examples need the plugin profile, unavailable on this host";
    // `fake-claude` (`fin-agent-fakes`) for the agents' leg, on its own temporary `CLAUDE_CONFIG_DIR`
    // (not on Windows, where the leg skips its sessions).
    const withSessions = editorSessionsSkip() === undefined;
    if (withSessions && !existsSync(FAKE_CLAUDE)) throw new Error(`fake-claude is not built (${FAKE_CLAUDE}): cargo build --release -p fin-agent-fakes --bin fake-claude`);
    tmp = scenarioTmp("finisher-e2e-fork-");
    live.tmp = tmp;
    const sd = join(tmp, "s");
    const work = join(tmp, "w");
    mkdirSync(work, { recursive: true });
    mkdirSync(sd, { recursive: true, mode: 0o700 });
    // The warmed font cache (the captions' frames), seeded into the server's own store, offline
    // (`FIN_FONTS_OFFLINE`); without it nothing is fetched.
    const cache = realCache();
    const claudeHome = join(tmp, "claude-home");
    const fakeClaude = withSessions ? installFake(join(tmp, "cli"), { script: FAKE_CLAUDE_SCRIPT, home: claudeHome }) : undefined;
    if (withSessions) signIn(claudeHome, FAKE_ACCOUNT);
    const claudeCode = withSessions ? { enabled: true, path: fakeClaude.binary, autoMode: false } : { enabled: false };
    writeFileSync(join(sd, "settings.json"), `${JSON.stringify({ agents: { finPath: FIN, claudeCode, codex: { enabled: false } }, fonts: { autoFetch: cache !== undefined } })}\n`);
    if (cache) log(`seeded ${seedFonts(cache, join(sd, "fonts"))} font cache files from ${cache}`);
    const resolveFile = join(tmp, "resolve.json");
    writeFileSync(resolveFile, JSON.stringify(["127.0.0.1"]));
    const env = { ...(cache ? { FIN_FONTS_OFFLINE: "1" } : {}), ...(withSessions ? { CLAUDE_CONFIG_DIR: claudeHome } : {}) };
    if (examplesNote === undefined) {
      origin = await startOrigin();
      server = await startServer(sd, { ...env, FIN_TEST_HOOKS: "1", FIN_NODE_BINARY_DIR: TEST_NATIVE_DIR, FIN_E2E_EGRESS: JSON.stringify({ host: API, port: origin.port, ca: origin.ca, resolveFile }) }, { entry: join(ROOT, "scripts", "e2e", "plugin-code-server.mjs") });
    } else {
      log(examplesNote);
      server = await startServer(sd, env);
    }

    step(1, `the fork ${FORK}: validated, content profile checked, published to a throwaway registry, installed (content: no thirdPartyCode)`);
    const made = await installFork({ server, work, src: PACK_DIR, from: BUNDLED, to: FORK });
    log(`fork rewrote ${made.changed.join(", ")}`);
    assertEqual((made.plan.warnings ?? []).map((w) => w.code), [], "the content fork's plan warns of nothing");
    assertEqual([made.installed.installed.kind, made.enabled.installed.state], ["content", "active"], "the fork installed and enabled");
    // Expected differences: `fin-plugin` refuses the bundled tree's reserved publisher (a §2.3 row), not the fork's.
    assertEqual(validate(made.fork).status, 0, "fin-plugin validate passes the fork");
    const refused = validate(PACK_DIR);
    assertEqual(refused.json?.details?.problems?.map((p) => p.details?.reason), ["reservedPublisher"], "fin-plugin refuses the bundled tree's reserved publisher");
    const contentProfile = runProfile(made.fork, "content");
    need(contentProfile.report !== undefined, `${FORK}: content profile gave no report`);
    assertEqual([contentProfile.status, contentProfile.report.ok, contentProfile.report.profile, contentProfile.report.findings], [0, true, "content", []], `${FORK} passes the content profile`);
    assertEqual(contentProfile.report.content.length, STYLES.length, `${FORK} content profile checked every caption style`);
    const rows = (await socketCall(server, "plugin.list", {}, "console")).plugins;
    assertEqual([rows.find((p) => p.id === BUNDLED)?.source, rows.find((p) => p.id === FORK)?.source], ["bundled", "registry"], "the two rows' sources");

    step(2, "fin style add --from each pack's bold, clean and punch: equal records but for origin; the same plan and frame");
    const [a, b] = [captionsProject(sd, tmp, "Bundled", BUNDLED), captionsProject(sd, tmp, "Forked", FORK)];
    const [ra, rb] = [await styleRecords(server, a), await styleRecords(server, b)];
    for (const s of STYLES) {
      need(ra[s] !== undefined && rb[s] !== undefined, `the ${s} style is missing from a project`);
      assertEqual(styleRecordsDiff(ra[s], rb[s], { from: BUNDLED, to: FORK }), [], `the ${s} style: ${FORK} against ${BUNDLED}`);
    }
    const at = STYLES.map((_, i) => `${2 * i + 0.3}s`);
    for (const t of at) {
      // Each project mints ids with its own device tag: equal once the tags are one placeholder.
      const [pa, pb] = [a, b].map((p) => untag(p.f(["eval", "frame", "--at", t]).plan));
      need(JSON.stringify(pa).includes("caption"), `no caption layer in the plan at ${t}: the comparison would hold vacuously`);
      assertEqual(pa, pb, `the plan at ${t}`);
    }
    const frames = await framesLeg({ sd, a, b, at, cache });

    if (examplesNote === undefined) {
      step(3, "the SDK examples and their forks: the same findings, answers and commits");
      const done = await examplesLeg({ server, sd, tmp, work });
      log(`examples ${done.examples.join(", ")} and forks ${done.forks.join(", ")}: ok`);
    } else {
      step(3, "the SDK examples");
      log(examplesNote);
    }

    step(4, "the formats pack and its fork: the same render checks and renders");
    await formatsLeg({ server, sd, work, project: a, render: frames.ran, skip: frames.skip });

    step(5, "the agents pack and its fork: content profile, guide topics, saved prompts, and editor launch parity");
    await agentsLeg({ server, sd, work, project: a, fakeClaude });

    step(6, "the journal: the bundled plugin named, the forks keyed, the same facts otherwise, no free text");
    const entries = await storedEntries(server);
    journalChecks(entries, { examples: examplesNote === undefined });
    const needles = [FORK, FORMATS_FORK, AGENTS_FORK, "e2e/captions-basic", "e2e/formats", "e2e/agents", "e2e/ts-tools", "e2e/rust-tools", "e2e/agent-content", FAKE_ACCOUNT, EDITOR_PROMPT, ...WORDS, tmp, sd, work];
    need(filesUnder(join(sd, "events")).length > 0, "the journal wrote no file: the grep would pass vacuously");
    const found = leaks(filesUnder(join(sd, "events")), needles);
    need(found.length === 0, `free text in the journal: ${JSON.stringify(found.slice(0, 3))}`);
    need(!needles.some((n) => JSON.stringify(entries).includes(n)), "free text in the stored entries");
    log(`PASS fork in ${((Date.now() - started) / 1000).toFixed(1)}s`);
  } finally {
    if (server) await stopServer(server);
    await origin?.close();
    for (const [k, v] of Object.entries(saved)) if (v === undefined) delete process.env[k];
    else process.env[k] = v;
    if (tmp) removeTmp(tmp);
  }
}

/** The facts of a `plugin.lifecycle` or `plugin.command` entry besides who it names and how long it took. */
const factsOf = ({ plugin: _p, command: _c, source: _s, micros: _m, txId: _t, ...rest }) => rest;

/**
 * The expected provenance differences in the journal (diagnostics, fc §2.3): `@finisher/captions-basic`
 * is named from the closed table (`finisher/captions-basic`, source `bundled`); every fork, and the
 * examples they copy, are a keyed hash (source `registry`), never a name; and a fork's lifecycle and
 * command entries carry the same facts as its original's.
 */
function journalChecks(entries, { examples }) {
  const keyed = (ref) => Object.keys(ref ?? {}).join() === "hashed" && /^k1:[0-9a-f]{32}$/.test(ref.hashed);
  const lifecycle = entries.filter((e) => e.kind === "plugin.lifecycle").map((e) => e.payload);
  const bundled = lifecycle.filter((p) => p.plugin?.bundled === "finisher/captions-basic");
  need(bundled.length > 0 && bundled.every((p) => p.source === "bundled"), `the bundled pack's lifecycle entries: ${JSON.stringify(bundled)}`);
  const registry = lifecycle.filter((p) => p.source === "registry");
  need(registry.length > 0 && registry.every((p) => keyed(p.plugin)), `a registry plugin is not keyed: ${JSON.stringify(registry.map((p) => p.plugin))}`);
  need(entries.filter((e) => e.kind === "plugin.command").every((e) => keyed(e.payload.plugin)), "a plugin.command entry names its plugin");
  const forkOf = (action) => registry.find((p) => p.kind === "content" && p.action === action);
  for (const action of ["plan", "install"]) assertEqual(factsOf(forkOf(action)), factsOf(bundled.find((p) => p.action === action)), `the fork's ${action} entry against the bundled pack's`);
  if (!examples) return;
  // Installed in this order: the two examples, then their forks (`fork-examples.mjs`).
  const code = registry.filter((p) => p.kind === "code" && p.action === "install").map((p) => p.plugin.hashed);
  assertEqual(code.length, 4, "the examples' and forks' install entries");
  const commands = (hash) => entries.filter((e) => e.kind === "plugin.command" && e.payload.plugin.hashed === hash).map((e) => factsOf(e.payload));
  for (const i of [0, 1]) {
    need(commands(code[i]).length > 0, `no plugin.command entry for example ${i}`);
    assertEqual(commands(code[i + 2]), commands(code[i]), `the commands' facts of fork ${i} against example ${i}`);
  }
}

/**
 * The same frame from each pack's styles: `fin look` at one time inside each style's block gives
 * the same PNG bytes, and nothing is skipped. It needs a GPU adapter and
 * the warmed font cache; without either the leg logs a SKIP (a failure under `FIN_REQUIRE_GPU=1` or
 * `FIN_REQUIRE_FONTS=1`).
 */
async function framesLeg({ sd, a, b, at, cache }) {
  const caps = fin(sd, a.dir, ["media", "caps"]);
  if (!caps.gpu) {
    if (process.env.FIN_REQUIRE_GPU === "1") throw new Error("FIN_REQUIRE_GPU=1 but the media worker opened no GPU adapter");
    log("SKIP fork frames: no GPU adapter (set FIN_GPU, or FIN_REQUIRE_GPU=1 to fail)");
    return { ran: false, skip: "SKIP fork formats render: no GPU adapter (the checks ran)" };
  }
  if (!cache) {
    log("SKIP fork frames: no warmed font cache (FIN_FONT_CACHE)");
    return { ran: false, skip: "SKIP fork formats render: no warmed font cache (the checks ran)" };
  }
  const inter = (st) => st.files.find((x) => x.keys.includes("Inter|700|normal"))?.cache.kind;
  await waitFor("Inter Bold cached", () => inter(a.f(["fonts", "status"])) === "cached" || undefined, 15_000, () => `: ${inter(a.f(["fonts", "status"]))}`, 200);
  const [la, lb] = [a, b].map((p) => p.f(["look", "--size", SIZE, "--at", at.join(","), "--originals"]));
  for (const l of [la, lb]) assertEqual(l.skipped, [], "skipped with the font cached");
  // (The plans themselves were compared above, tags aside; a plan digest holds the tags, which differ by project.)
  for (const [i, s] of la.stills.entries()) assertEqual(sha256(lb.stills[i].path), sha256(s.path), `the frame at ${at[i]}`);
  need(new Set(la.stills.map((s) => sha256(s.path))).size === at.length, "the three styles drew the same picture: the comparison would hold vacuously");
  return { ran: true };
}
