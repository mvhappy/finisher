// The "file-commands" scenario (plan 8L Task 9, fc §3.11): file commands end to end on a real
// finisherd, `fin` and `fin-plugin`, with the TypeScript example (`@example/ts-tools`: an SRT
// importer and a WebVTT exporter) and the conformance fixture that breaks one rule per command
// (`@example/ts-file-bad`), both published into a local registry made with generated keys.
// Nothing touches the network.
//   1. a person installs and enables the plugins (third-party code accepted);
//   2. `fin plugin files` lists the import and the export with their types;
//   3. a person imports an SRT file as captions: the commit's author is the person and `via`
//      names the plugin and command; a dry run commits nothing;
//   4. the captions are exported as WebVTT into the shared exports folder, byte for byte the
//      expected file; a second export takes the next free name and replaces nothing;
//   5. refusals before the plugin runs: a file of another type (`FILE_TYPE_REFUSED`) and one over
//      2 GiB (`FILE_INPUT_TOO_LARGE`, a sparse file), neither committing anything;
//   6. refusals after it ran: an export whose output type is not declared (`FILE_OUTPUT_INVALID`)
//      places nothing, an import whose transaction fin-core refuses (`PLUGIN_TX_INVALID`) commits
//      nothing;
//   7. an `editor` session in `draft` mode imports an SRT it wrote in its workspace, committed as
//      the agent's (`via` the plugin), and cannot name a file outside its workspace
//      (`PATH_NOT_ALLOWED`);
//   8. a `plan` session is refused the import (`MODE_FORBIDS`), and nothing is committed.
import { existsSync, mkdirSync, readdirSync, readFileSync, truncateSync, writeFileSync, cpSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { getSession, waitSession } from "./agent-lib.mjs";
import { withAgentsOff } from "./cli-guard.mjs";
import { TEST_NATIVE_DIR, testHooksFinNode } from "./fixture.mjs";
import { FIN, ROOT, assertEqual, consoleCall, consoleRpc, fin, finRaw, live, log, removeTmp, scenarioTmp, socketCall, startServer, stopServer } from "./lib.mjs";
import { makeRegistry } from "./plugins-lib.mjs";
import { PLATFORM, EXAMPLES } from "./plugin-code-lib.mjs";
import { script, turns } from "./workspace-lib.mjs";

const step = (n, text) => log(`step ${n}: ${text}`);
const need = (cond, what) => {
  if (!cond) throw new Error(what);
};

const SRT = "1\n00:00:01,000 --> 00:00:02,000\nhello <i>world</i>\n\n2\n00:00:02,000 --> 00:00:03,000\nsecond & 1 < 2\n";
/** What `export-vtt` writes for `SRT`'s two cues (the source's formatting tags are gone; `&` and `<` are escaped). */
const VTT = "WEBVTT\n\n00:00:01.000 --> 00:00:02.000\nhello world\n\n00:00:02.000 --> 00:00:03.000\nsecond &amp; 1 &lt; 2\n";
const AGENT_SRT = "1\n00:00:04,000 --> 00:00:05,000\nfrom the agent\n";

/** Builds a plugin's `dist/` with its `build.mjs` and copies the package files under `work`. */
async function stage(src, work, name) {
  const mod = await import(pathToFileURL(join(src, "build.mjs")).href);
  if (typeof mod.build === "function") mod.build(); // the example exports `build`; a fixture builds when imported
  const dir = join(work, name);
  for (const f of ["finisher-plugin.json", "messages", "dist"]) cpSync(join(src, f), join(dir, f), { recursive: true });
  return { src: dir, id: JSON.parse(readFileSync(join(dir, "finisher-plugin.json"), "utf8")).id };
}

/** The error code of a failed `fin` run; throws when it succeeded. */
function failed(r, what) {
  if (r.status === 0 && r.json?.error === undefined) throw new Error(`${what}: expected a failure, got ${r.text}`);
  return r.json?.error?.code;
}

/** Every file under `dir`, relative, sorted (none when it is missing). */
function listing(dir, prefix = "") {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { withFileTypes: true })
    .flatMap((e) => (e.isDirectory() ? listing(join(dir, e.name), `${prefix}${e.name}/`) : [`${prefix}${e.name}`]))
    .sort();
}

// Builds nothing beyond the shared builds: the examples' bundles are made here (`build.mjs`).
export const SCENARIO = { order: 70 };

export async function run() {
  const manifest = JSON.parse(readFileSync(join(EXAMPLES, "ts-tools", "finisher-plugin.json"), "utf8"));
  if (!manifest.platforms.includes(PLATFORM)) {
    log(`SKIP file-commands: the example plugin does not list ${PLATFORM}`);
    return;
  }
  const profile = (await testHooksFinNode()).sandboxStatus().plugin;
  if (profile.kind === "unavailable") {
    log(`SKIP file-commands: the plugin profile is unavailable on this host (needs ${profile.need})`);
    return;
  }
  const started = Date.now();
  const tmp = scenarioTmp("finisher-e2e-fcmd-");
  live.tmp = tmp;
  const sd = join(tmp, "s");
  const work = join(tmp, "w");
  const film = join(tmp, "film");
  const e2eDir = join(film, ".e2e");
  const cmdFile = join(e2eDir, "steps.json");
  const outName = "results.json";
  mkdirSync(work, { recursive: true });
  mkdirSync(sd, { recursive: true, mode: 0o700 });
  writeFileSync(join(sd, "settings.json"), `${JSON.stringify(withAgentsOff({ agents: { finPath: FIN }, fonts: { autoFetch: false } }))}\n`);
  const scripts = join(tmp, "fake-scripts.json");
  writeFileSync(scripts, JSON.stringify(script(cmdFile, outName)));
  let server;
  try {
    const ts = await stage(join(EXAMPLES, "ts-tools"), work, "ts-tools");
    const bad = await stage(join(ROOT, "crates", "fin-plugin-test", "tests", "fixtures", "ts-file-bad"), work, "ts-file-bad");
    server = await startServer(sd, { FIN_TEST_HOOKS: "1", FIN_NODE_BINARY_DIR: TEST_NATIVE_DIR, FIN_TEST_FAKE_SCRIPTS: scripts });
    const console_ = (tag, payload) => socketCall(server, tag, payload, "console");
    const asPerson = (tag, payload) => consoleCall(server, tag, payload);
    const filmId = fin(sd, tmp, ["project", "create", film, "--name", "Film"]).project.projectId;
    mkdirSync(e2eDir, { recursive: true });
    const f = (args) => fin(sd, film, args);
    const raw = (args) => finRaw(sd, film, args);
    const head = async () => (await socketCall(server, "snapshot.get", { projectId: filmId, branch: "main" })).rev;
    const name = (plugin, command) => `plugin:${plugin.id}/${command}`;
    const exportsDir = join(film, "workspace", "shared", "exports");

    step(1, "a person installs the plugins from a local registry and enables them");
    const regDir = join(work, "registry");
    const reg = makeRegistry(work, "code", regDir, ["example"]);
    for (const p of [ts, bad]) reg.publishDir(p.src, p.id);
    await asPerson("registry.add", { cfg: { id: "code", path: regDir }, root: { kind: "sha256", sha256: reg.rootSha256 } });
    assertEqual((await console_("registry.refresh", { id: "code" })).results.map((r) => r.kind), ["refreshed"], "the refresh");
    for (const p of [ts, bad]) {
      const plan = await console_("plugin.plan", { id: p.id });
      const done = await asPerson("plugin.install", { planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } });
      assertEqual([done.installed.kind, done.installed.enabled], ["code", false], `${p.id} installed switched off`);
      const on = await asPerson("plugin.enable", { id: p.id });
      assertEqual([on.installed.enabled, on.installed.state], [true, "active"], `${p.id} enabled`);
    }

    step(2, "fin plugin files lists the import and the export with their types");
    const listed = f(["plugin", "files", ts.id]).commands;
    assertEqual(
      listed.map((c) => [c.name, c.direction, c.accepts ?? [], c.produces ?? []]),
      [
        [name(ts, "export-vtt"), "export", [], ["text/vtt"]],
        [name(ts, "import-srt"), "import", ["application/x-subrip"], []],
      ],
      "the example's file commands",
    );

    step(3, "an SRT file is imported as captions: committed by the person, via the plugin; a dry run commits nothing");
    writeFileSync(join(film, "subs.srt"), SRT);
    const before = await head();
    const dry = f(["plugin", "file", name(ts, "import-srt"), "--from", "subs.srt", "--dry-run"]);
    assertEqual([dry.direction, dry.result.dryRun, dry.result.ops.map((o) => o.op)], ["import", true, ["track.add", "item.insert", "item.insert"]], "the dry run plans a caption track and two captions");
    assertEqual(await head(), before, "a dry run commits nothing");
    const imported = f(["plugin", "file", name(ts, "import-srt"), "--from", "subs.srt"]);
    assertEqual([imported.direction, imported.result.outcome], ["import", "accepted"], "the import");
    const tx = await socketCall(server, "tx.get", { projectId: filmId, txId: imported.result.txId });
    assertEqual([tx.record.tx.author, tx.record.tx.via, tx.record.tx.ops.map((o) => o.op)], ["local:local", { plugin: `${ts.id}@0.1.0`, command: "import-srt" }, ["track.add", "item.insert", "item.insert"]], "the commit's author, via and ops");
    const afterImport = await head();
    need(afterImport > before, "the import committed a revision");

    step(4, "the captions are exported as WebVTT, byte for byte; a second export replaces nothing");
    const exported = f(["plugin", "file", name(ts, "export-vtt")]);
    assertEqual([exported.direction, exported.files.length, exported.files[0].name, exported.files[0].mediaType], ["export", 1, "captions.vtt", "text/vtt"], "the export's answer");
    const placed = exported.files[0].placed.path;
    need(placed.startsWith("workspace/shared/exports/") && placed.endsWith("/captions.vtt"), `the placed path: ${placed}`);
    assertEqual(readFileSync(join(film, placed), "utf8"), VTT, "the exported WebVTT is the captions of the SRT");
    const again = f(["plugin", "file", name(ts, "export-vtt")]);
    need(again.files[0].placed.path !== placed && again.files[0].placed.path.endsWith("captions-1.vtt"), `the second export's name: ${JSON.stringify(again.files[0].placed)}`);
    assertEqual(readFileSync(join(film, placed), "utf8"), VTT, "the first export is untouched");
    assertEqual(await head(), afterImport, "an export commits nothing");

    step(5, "refusals before the plugin runs commit nothing: another type, and a file over 2 GiB");
    writeFileSync(join(film, "notes.txt"), "not subtitles\n");
    const wrongType = raw(["plugin", "file", name(ts, "import-srt"), "--from", "notes.txt"]);
    assertEqual(failed(wrongType, "a .txt import"), "FILE_TYPE_REFUSED", "an import of another type");
    assertEqual(wrongType.json.error.details.accepts, ["application/x-subrip"], "the refusal names the accepted types");
    if (process.platform !== "win32") {
      // A sparse file one byte over the limit: no disk is used and nothing is read.
      writeFileSync(join(film, "huge.srt"), "");
      truncateSync(join(film, "huge.srt"), 2 ** 31 + 1);
      assertEqual(failed(raw(["plugin", "file", name(ts, "import-srt"), "--from", "huge.srt"]), "a 2 GiB + 1 import"), "FILE_INPUT_TOO_LARGE", "an import over the limit");
    }
    assertEqual(await head(), afterImport, "the refusals committed nothing");

    step(6, "refusals after it ran leave nothing behind: an undeclared output type, a transaction fin-core refuses");
    const placedBefore = listing(exportsDir);
    assertEqual(failed(raw(["plugin", "file", name(bad, "undeclared-type")]), "an export of an undeclared type"), "FILE_OUTPUT_INVALID", "the undeclared output");
    assertEqual(failed(raw(["plugin", "file", name(bad, "unlisted-file")]), "an export that left a file out of its answer"), "FILE_OUTPUT_INVALID", "the unlisted file");
    assertEqual(listing(exportsDir), placedBefore, "nothing of a refused export is placed");
    assertEqual(failed(raw(["plugin", "file", name(bad, "bad-tx"), "--from", "subs.srt"]), "an import with a bad transaction"), "PLUGIN_TX_INVALID", "the refused transaction");
    assertEqual(await head(), afterImport, "nothing partial is committed");

    step(7, "an agent in draft mode imports an SRT from its own workspace; a file outside it is refused");
    const runner = turns({ server, cmdFile, outName });
    const session = (mode) => {
      writeFileSync(cmdFile, JSON.stringify([]));
      return consoleRpc(server, "agent.session.start", { projectId: filmId, harness: "fake", role: "editor", mode, prompt: "go" });
    };
    const draft = (await session("draft")).sessionInfo.id;
    await runner.finish(draft);
    mkdirSync(join(film, "workspace", draft), { recursive: true });
    // The example declares an origin, so an agent's run of it asks first (`default.plugin-egress`):
    // the turn repeats the import once a person has answered the card.
    const importAgain = { argv: ["plugin", "file", name(ts, "import-srt"), "--from", `workspace/${draft}/agent.srt`] };
    const gateFile = join(e2eDir, "gate-import");
    await runner.begin(draft, [
      { write: { path: "agent.srt", text: AGENT_SRT } },
      importAgain,
      { wait: gateFile },
      importAgain,
      { argv: ["plugin", "file", name(ts, "import-srt"), "--from", "subs.srt"] },
    ]);
    await waitSession(server, draft, ["waitingApproval"], 60_000);
    const cards = (await consoleRpc(server, "agent.approval.list", {}, { confirm: false })).approvals.filter((c) => c.session === draft && c.status === "open");
    assertEqual(cards.length, 1, "one open card for the agent's import");
    assertEqual(cards[0].subject?.command, name(ts, "import-srt"), "the card names the command");
    await consoleRpc(server, "agent.approval.answer", { id: cards[0].id, decision: "allow", remember: "session" });
    writeFileSync(gateFile, "go");
    const [wrote, asked, , agentImport, outside] = await runner.finish(draft);
    assertEqual([asked.code, asked.json?.error?.code], [8, "APPROVAL_PENDING"], "the agent's first import asks");
    need(wrote.code === 0, "the workspace write");
    need(agentImport.code === 0 && agentImport.json?.result?.outcome !== undefined, `the agent's import: exit ${agentImport.code}: ${agentImport.stdout}${agentImport.stderr}`);
    const branch = (await getSession(server, draft)).rootBranch;
    const agentTx = await socketCall(server, "tx.get", { projectId: filmId, txId: agentImport.json.result.txId });
    need(agentTx.record.tx.author.startsWith("agent:"), `the agent's commit author: ${agentTx.record.tx.author}`);
    assertEqual(agentTx.record.tx.via, { plugin: `${ts.id}@0.1.0`, command: "import-srt" }, "the agent's commit via");
    assertEqual(outside.json?.error?.code, "PATH_NOT_ALLOWED", `a file outside the agent's workspace: ${outside.stdout}${outside.stderr}`);
    need(typeof branch === "string" && branch !== "main", "the agent works on its own branch");
    assertEqual(await head(), afterImport, "the agent's commit is on its branch, not main");

    step(8, "a plan session is refused the import: MODE_FORBIDS, nothing committed");
    const plan = (await session("plan")).sessionInfo.id;
    await runner.finish(plan);
    mkdirSync(join(film, "workspace", plan), { recursive: true });
    const [wrotePlan, refused] = await runner.run(plan, [
      { write: { path: "plan.srt", text: AGENT_SRT } },
      { argv: ["plugin", "file", name(ts, "import-srt"), "--from", `workspace/${plan}/plan.srt`] },
    ]);
    need(wrotePlan.code === 0, "the plan session's workspace write");
    assertEqual(refused.json?.error?.code, "MODE_FORBIDS", `a plan session's import: ${refused.stdout}${refused.stderr}`);
    assertEqual(refused.json.error.details.mode, "plan", "the refusal names the mode");
    const planned = (await console_("jobs.list", { kind: "plugin.file" })).jobs.filter((j) => j.owner?.id === plan);
    assertEqual(planned, [], "no job was made for the plan session");
    assertEqual(await head(), afterImport, "nothing was committed");
    log(`file-commands: ok in ${((Date.now() - started) / 1000).toFixed(1)}s`);
  } finally {
    if (server) await stopServer(server);
    removeTmp(tmp);
  }
}
