// The "speech" scenario (plan 8C Task 22): `@finisher/speech` end to end over a real finisherd,
// `fin` and `fin-plugin`, on LibriSpeech clips fetched by hash (scripts/speech-fixtures.mjs) and
// the real models (`FIN_MODELS_DIR`, a verified store: scripts/e2e/speech-models.mjs).
//   0. the bundled packages assembled with this platform's `fin-analyze`
//      (scripts/bundle-native-plugins.mjs); the server's model store seeded from FIN_MODELS_DIR
//      by hard links, so its first fetch of each model only verifies it (`cached`);
//   1. a project with a speech clip c1; the owner enables `@finisher/speech` (off by default:
//      owner decision 2026-11-27; FIN_TEST_SPEECH_LANGUAGES=en until Task 25 records a pass) and,
//      through the console, chooses its models that serve those languages (8C Task 29: nothing is
//      fetched until chosen; with en, never whisper, which is checked after step 2);
//   2. `fin transcript show c1`: the models are made ready (MODELS_FETCHING first), the job runs,
//      the transcript prints (its words are the clip's reference text);
//   3. `fin caption import --from-transcript c1`; 4. `fin transcript cut c1 --quote …`;
//   5. `fin caption resync`; 6. the library stage transcribes a library file, which a project
//      asset of that file then reads with no new job; 7. `fin analysis marks`;
//   8. fc §2.4 gate 2's analysis leg: `@finisher/speech` disabled → ANALYZER_NOT_FOUND with the
//      fix to enable it; enabled again (no restart) → the transcript is a cache hit;
//   9. fc §2.4 gate 1, the fork: the bundled tree copied with its id rewritten to `@e2e/speech`
//      (and, while FIN_TEST_SPEECH_LANGUAGES widens only the bundled analyzer, the same languages
//      stated in its manifest), `fin-plugin pack`ed, published to a throwaway local registry,
//      installed through a plan (`thirdPartyCode`), enabled; its analyzer profile answers
//      `ANALYZER_NOT_RUN` (the harness has no model store; fin-plugin refuses the bundled tree's
//      reserved publisher, a §2.3 row, so only the fork's can be run); c1's transcript by
//      `--analyzer @e2e/speech:speech` and the fork's library-stage transcript each equal the
//      bundled one within A1; no model is fetched again;
//  10. the journal: `analysis.run` and `model.fetch` (`cached`) entries, the fork's analyzer
//      keyed, and no free text (the transcripts' own words, the quote, file names, model hosts,
//      paths, the fork's id).
// Without FIN_MODELS_DIR or the ONNX Runtime library it logs SKIP; FIN_REQUIRE_MODELS=1 makes any
// missing piece a failure.
import { spawn, spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { FIN, FIN_PLUGIN, ROOT, TARGET_DIR, WIN, assertEqual, consoleCall, consoleLibraryAdd, fin, finRaw, live, log, outputs, removeTmp, scenarioTmp, socketCall, startServer, stopServer, storedEntries, waitFor } from "./lib.mjs";
import { filesUnder, leaks } from "./diagnostics-lib.mjs";
import { makeRegistry } from "./plugins-lib.mjs";
import { TEST_NATIVE_DIR, testHooksFinNode } from "./fixture.mjs";
import { withAgentsOff } from "./cli-guard.mjs";
import { compareTranscripts, forkTree, lockStore, needlesOf, seedModels, speechReadiness, testLanguages, wordRecall } from "./speech-lib.mjs";
import { LOCK } from "./speech-models.mjs";
import { assemble, platformOf } from "../bundle-native-plugins.mjs";
import { fetchFixtures, readLists } from "../speech-fixtures.mjs";

const step = (n, text) => log(`step ${n}: ${text}`);
const need = (cond, what) => {
  if (!cond) throw new Error(what);
};
const REQUIRE = process.env.FIN_REQUIRE_MODELS === "1";
const SPEECH = "@finisher/speech";
const FORK = "@e2e/speech";
const STAGE = "analyze:finisher.speech:speech";
const FORK_STAGE = "analyze:e2e.speech:speech";
const CLIP = "ls-1089-134686-0000";
const LIB_CLIP = "ls-121-121726-0000";
const QUOTE = "turnips and carrots";
const SWITCHES = ["FIN_DIAGNOSTICS", "FIN_TRAINING", "DO_NOT_TRACK"];
const PLATFORM = platformOf();
const ANALYZE = join(TARGET_DIR, "release", WIN ? "fin-analyze.exe" : "fin-analyze");

// Builds fin-analyze (the bundled package's executable); the scenario seeds the real models.
export const SCENARIO = { order: 80, builds: process.env.FIN_MODELS_DIR ? [["cargo", ["build", "--release", "-p", "fin-analyze"]]] : [], deadlineFactor: 4 };

/** `fin` without the shared runner's 60 s cap: `fin transcript` waits up to its own 90 s bound. */
function finLong(sd, cwd, args, timeoutMs = 240_000) {
  const env = { ...process.env, FIN_SERVER_DATA: sd };
  delete env.FIN_SERVER;
  return new Promise((resolve) => {
    const child = spawn(FIN, args, { cwd, env, stdio: ["ignore", "pipe", "pipe"] });
    let text = "";
    let stderr = "";
    child.stdout.setEncoding("utf8").on("data", (d) => (text += d));
    child.stderr.setEncoding("utf8").on("data", (d) => (stderr += d));
    const timer = setTimeout(() => child.kill("SIGKILL"), timeoutMs);
    child.once("close", (status) => {
      clearTimeout(timer);
      let json;
      try {
        json = JSON.parse(text.trim());
      } catch {}
      outputs.push({ name: `fin ${args.join(" ")}`, text: `${text}\n${stderr}` });
      log(`fin ${args.join(" ")} (exit ${status}) → ${text.trim().slice(0, 160)}`);
      resolve({ status, json, text: text.trim(), stderr });
    });
  });
}

const codeOf = (r) => r.json?.error?.code;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Polls `fin models ls` until every model chosen for `plugin` (8C Task 29: only those are fetched) is `ready`; throws on `failed`. */
async function modelsReady(sd, cwd, plugin, ms = 300_000) {
  const deadline = Date.now() + ms;
  for (;;) {
    const models = fin(sd, cwd, ["models", "ls"]).models.filter((m) => m.plugins.includes(plugin) && (m.chosenBy ?? []).includes(plugin));
    const failed = models.find((m) => m.state === "failed");
    if (failed) throw new Error(`model ${failed.id} failed: ${JSON.stringify(failed.error)}`);
    if (models.length > 0 && models.every((m) => m.state === "ready")) return models;
    if (Date.now() > deadline) throw new Error(`models of ${plugin} not ready: ${JSON.stringify(models.map((m) => [m.id, m.state]))}`);
    await sleep(1000);
  }
}

/** `fin <args>` that starts or waits for an analysis, asked again while the models are made
 * ready (MODELS_FETCHING) or fin's own bound runs out (WAIT_TIMEOUT); answers its JSON. */
async function analysed(sd, cwd, args, plugin, { ms = 480_000, fetching } = {}) {
  const deadline = Date.now() + ms;
  for (;;) {
    const r = await finLong(sd, cwd, args);
    if (r.status === 0 && r.json?.state === "ready") return r.json;
    const code = codeOf(r);
    if (code === "MODELS_FETCHING") {
      fetching?.();
      await modelsReady(sd, cwd, plugin);
    } else if (code !== "WAIT_TIMEOUT" && !(r.status === 0 && r.json?.state === "making")) {
      throw new Error(`fin ${args.join(" ")}: exit ${r.status}: ${r.text} ${r.stderr}`);
    }
    if (Date.now() > deadline) throw new Error(`fin ${args.join(" ")} never became ready`);
    if (r.json?.state === "making") await sleep(2000);
  }
}

/** Every page of the transcript `ref` (`fin analysis get`), joined. */
function transcriptOf(sd, cwd, ref) {
  const page = fin(sd, cwd, ["analysis", "get", "--ref", ref]);
  need(page.nextCursor === undefined || page.nextCursor === null, `${ref} needs more than one page; the fixtures are short`);
  return page.transcript;
}

/** The library file's row of `stage` once it is `done`; throws when it is failed or skipped. */
async function stageDone(sd, cwd, lib, path, stage, ms = 300_000) {
  return waitFor(
    `${stage} on ${path}`,
    () => {
      const r = finRaw(sd, cwd, ["library", "show", lib, path]);
      if (codeOf(r) === "FILE_NOT_FOUND") return undefined; // the first scan has not listed it yet
      if (r.status !== 0) throw new Error(`fin library show ${lib} ${path}: ${r.text}`);
      const file = r.json.file;
      const row = r.json.stages.find((s) => s.stage === stage);
      if (row && ["failed", "skipped"].includes(row.state)) throw new Error(`${stage} ${row.state} on ${path}: ${row.code}`);
      return row?.state === "done" ? { file, row } : undefined;
    },
    ms,
    () => "",
    2000,
  );
}

/** `fin-plugin test <dir> --profile analyzer`: its exit status and JSON answer. */
function analyzerProfile(dir) {
  const r = spawnSync(FIN_PLUGIN, ["test", dir, "--profile", "analyzer"], { cwd: ROOT, encoding: "utf8", timeout: 120_000 });
  // A pass prints its report on stdout, a failure its error on stderr.
  const text = (r.status === 0 ? r.stdout : r.stderr).trim();
  let json;
  try {
    json = JSON.parse(text);
  } catch {}
  log(`fin-plugin test ${dir} --profile analyzer (exit ${r.status}) → ${text.slice(0, 160)}`);
  return { status: r.status, json };
}

/** Why the scenario cannot run here, or undefined. */
function blocker() {
  if (PLATFORM === undefined) return `no package platform for ${process.platform}-${process.arch}`;
  const ort = join(ROOT, "resources", "native", "onnxruntime", PLATFORM, "onnxruntime.json");
  const r = speechReadiness({ env: process.env, ortLib: existsSync(ort) ? ort : undefined });
  if (!r.ready) return r.missing;
  if (!existsSync(process.env.FIN_MODELS_DIR)) return `FIN_MODELS_DIR ${process.env.FIN_MODELS_DIR} does not exist`;
  return undefined;
}

export async function run() {
  const why = blocker();
  if (why !== undefined) {
    if (REQUIRE) throw new Error(`speech: FIN_REQUIRE_MODELS=1 but ${why}`);
    log(`SKIP speech: ${why}`);
    return;
  }
  const profile = (await testHooksFinNode()).sandboxStatus().plugin;
  if (profile.kind === "unavailable") {
    if (REQUIRE) throw new Error(`speech: the plugin profile is unavailable on this host (needs ${profile.need})`);
    log(`SKIP speech: the plugin profile is unavailable on this host (needs ${profile.need})`);
    return;
  }
  // The hook's languages: `en` unless set (until Task 25 records a pass, the bundled analyzer
  // offers none); set empty, the run uses no hook and the fork states no language of its own.
  const hookLanguages = testLanguages(process.env.FIN_TEST_SPEECH_LANGUAGES);
  const lists = readLists(ROOT);
  const cacheDir = process.env.FIN_SPEECH_FIXTURES || join(ROOT, ".cache", "speech-fixtures");
  let clips;
  try {
    clips = new Map((await fetchFixtures(lists, { cacheDir, only: [CLIP, LIB_CLIP] })).map((c) => [c.id, c.path]));
  } catch (e) {
    if (REQUIRE) throw e;
    log(`SKIP speech: the fixture clips could not be fetched (${e.message})`);
    return;
  }
  const reference = (id) => lists.fixtures.fixtures.find((f) => f.id === id).text;
  const started = Date.now();
  const saved = Object.fromEntries([...SWITCHES, "FIN_TEST_SPEECH_LANGUAGES"].map((k) => [k, process.env[k]]));
  for (const k of SWITCHES) delete process.env[k];
  if (hookLanguages === undefined) delete process.env.FIN_TEST_SPEECH_LANGUAGES;
  else process.env.FIN_TEST_SPEECH_LANGUAGES = hookLanguages.join(",");
  const tmp = scenarioTmp("finisher-e2e-speech-");
  live.tmp = tmp;
  const sd = join(tmp, "s");
  const work = join(tmp, "w");
  const film = join(tmp, "film");
  const voices = join(tmp, "voices");
  for (const d of [work, voices]) mkdirSync(d, { recursive: true });
  mkdirSync(sd, { recursive: true, mode: 0o700 });
  let server;
  let release;
  try {
    step(0, "the bundled packages assembled with fin-analyze; the model store seeded");
    const bundled = join(work, "bundled");
    assemble({ bundled: join(ROOT, "resources", "plugins", "bundled"), out: bundled, exec: ANALYZE, platform: PLATFORM });
    const lock = JSON.parse(readFileSync(LOCK, "utf8"));
    release = lockStore(process.env.FIN_MODELS_DIR);
    const seeded = seedModels(process.env.FIN_MODELS_DIR, join(sd, "plugins", "models"), lock, { allowCopy: !REQUIRE });
    log(`models ${seeded} from FIN_MODELS_DIR`);
    writeFileSync(join(sd, "settings.json"), `${JSON.stringify(withAgentsOff({ agents: { finPath: FIN }, fonts: { autoFetch: false } }))}\n`);
    server = await startServer(sd, { FIN_TEST_HOOKS: "1", FIN_NODE_BINARY_DIR: TEST_NATIVE_DIR, FIN_BUNDLED_PLUGINS_DIR: bundled });
    const asPerson = (tag, payload) => consoleCall(server, tag, payload);
    const console_ = (tag, payload) => socketCall(server, tag, payload, "console");
    const row = async (id) => (await console_("plugin.list", {})).plugins.find((p) => p.id === id);
    const analyzeJobs = async () => (await socketCall(server, "jobs.list", { kind: "plugin.analyze" })).jobs.length;
    // 8C Task 29: nothing is fetched until a person chooses it. The owner chooses, through the
    // console (human-only, with its challenge), the plugin's models that serve the run's languages.
    const serving = (m) => m.languages === undefined || (hookLanguages ?? []).some((l) => m.languages.some((r) => l === r || l.startsWith(`${r}-`)));
    const chooseFor = async (plugin) => {
      let mine = [];
      const end = Date.now() + 60_000;
      while (mine.length === 0 && Date.now() < end) {
        mine = (await console_("models.list", {})).models.filter((m) => m.plugins.includes(plugin));
        if (mine.length === 0) await new Promise((r) => setTimeout(r, 200));
      }
      need(mine.length > 0, `${plugin}'s models are listed once it is enabled`);
      const picked = mine.filter(serving);
      for (const m of picked) await asPerson("models.choose", { plugin, model: m.sha256, chosen: true });
      return picked.map((m) => m.id).sort();
    };

    step(1, "a project with a speech clip; the owner enables @finisher/speech (off by default)");
    fin(sd, tmp, ["project", "create", film, "--name", "Film"]);
    const f = (args) => fin(sd, film, args);
    copyFileSync(clips.get(CLIP), join(film, "voice.flac"));
    const audio = f(["track", "add", "--kind", "audio"]).bindings.$track;
    const captions = f(["track", "add", "--kind", "caption"]).bindings.$track;
    const a1 = f(["asset", "add", "voice.flac"]).bindings.$asset;
    const c1 = f(["clip", "insert", "--track", audio, "--asset", a1, "--at", "0", "--dur", "10s"]).bindings.$clip;
    const off = await row(SPEECH);
    assertEqual([off?.kind, off?.enabled], ["code", false], "the bundled speech package installed switched off");
    assertEqual((await asPerson("plugin.enable", { id: SPEECH })).installed.enabled, true, "speech enabled");
    const chosen = await chooseFor(SPEECH);
    log(`the owner chose ${chosen.join(", ")}`);
    const enOnly = hookLanguages !== undefined && hookLanguages.every((l) => l === "en" || l.startsWith("en-"));
    if (enOnly) assertEqual(chosen, ["parakeet-tdt-0.6b-v2", "silero-vad", "wav2vec2-base-960h"], "an en-only choice names no whisper");

    step(2, "fin transcript show c1: the models made ready, the job runs, the transcript prints");
    let fetching = 0;
    const shown = await analysed(sd, film, ["transcript", "show", c1], SPEECH, { fetching: () => fetching++ });
    log(`MODELS_FETCHING answered ${fetching} time(s) before the models were ready`);
    assertEqual([shown.analyzer, shown.language, shown.clip], [`${SPEECH}:speech`, "en", c1], "the transcript's header");
    need(shown.madeWith.asr === "parakeet-tdt-0.6b-v2" && shown.madeWith.aligner === "wav2vec2-base-960h", `madeWith ${JSON.stringify(shown.madeWith)}`);
    const t1 = transcriptOf(sd, film, shown.artifact);
    const recall = wordRecall(reference(CLIP), t1);
    need(recall >= 0.9, `c1's words recall ${recall} of its reference text: ${t1.words.map((w) => w.text).join(" ")}`);
    need(t1.words.every((w) => w.timing === "aligned"), "a word of c1 is not aligned");
    if (enOnly) {
      // en_only_never_fetches_whisper, end to end: unchosen, so never fetched (no row state).
      const w = (await console_("models.list", {})).models.find((m) => m.id === "whisper-large-v3-turbo");
      assertEqual([w?.chosen, w?.state], [false, undefined], "whisper neither chosen nor fetched");
    }

    step(3, "fin caption import --from-transcript c1");
    const imported = f(["caption", "import", "--track", captions, "--from-transcript", c1, "--style", "preset:bold"]);
    assertEqual([imported.kind, imported.resolved.fromTranscript.artifact], ["committed", shown.artifact], "the captions cite c1's transcript");
    const caps = imported.resolved.items.map((p) => imported.bindings[p]);
    need(caps.length > 0 && caps.every((c) => typeof c === "string"), `caption import: ${JSON.stringify(imported).slice(0, 300)}`);

    step(4, `fin transcript cut c1 --quote "${QUOTE}"`);
    const dry = f(["transcript", "cut", c1, "--quote", QUOTE, "--dry-run"]);
    need(dry.kind === "planned" && JSON.stringify(dry).toLowerCase().includes("turnips"), `the dry run echoes the quote: ${JSON.stringify(dry).slice(0, 300)}`);
    const cut = f(["transcript", "cut", c1, "--quote", QUOTE]);
    assertEqual(cut.kind, "committed", "the cut's commit");
    const after = (await analysed(sd, film, ["transcript", "show", c1], SPEECH)).lines.map((l) => l.text.toLowerCase()).join(" ");
    need(!after.includes("turnips") && after.includes("dinner"), `c1 after the cut shows: ${after}`);

    step(5, "fin caption resync");
    const resynced = f(["caption", "resync", ...caps]);
    // The captions cite c1's transcript, which is still the newest of its file: each resyncs as a noop.
    assertEqual([resynced.kind, resynced.resolved.captions.map((c) => [c.item, c.outcome, c.artifact])], ["noop", caps.map((c) => [c, "noop", shown.artifact])], "caption resync");

    step(6, "the library stage transcribes a library file; a project asset of it reads that transcript");
    copyFileSync(clips.get(LIB_CLIP), join(voices, "line.flac"));
    await consoleLibraryAdd(server, voices, { name: "Voices" });
    const done = await stageDone(sd, film, "Voices", "line.flac", STAGE);
    copyFileSync(join(voices, "line.flac"), join(film, "line.flac"));
    const a2 = f(["asset", "add", "line.flac"]).bindings.$asset;
    const jobsBefore = await analyzeJobs();
    need(jobsBefore > 0, "no plugin.analyze job listed: the no-new-job checks would hold vacuously");
    const libRun = await analysed(sd, film, ["analysis", "run", "--asset", a2], SPEECH);
    assertEqual([libRun.cached, libRun.fingerprint, await analyzeJobs()], [true, done.file.fp, jobsBefore], "the library file's transcript, made by its stage, served with no new job");
    const t2 = transcriptOf(sd, film, libRun.artifact);
    const libRecall = wordRecall(reference(LIB_CLIP), t2);
    need(libRecall >= 0.9, `the library file's words recall ${libRecall} of its reference text: ${t2.words.map((w) => w.text).join(" ")}`);

    step(7, "fin analysis marks");
    const marks = f(["analysis", "marks", shown.artifact, "--set", "words", "--from-ms", "0", "--to-ms", "60000"]);
    assertEqual((marks.marks ?? []).length, t1.words.length, "a mark per word of c1");

    step(8, "gate 2: disabled → ANALYZER_NOT_FOUND with the fix to enable it; enabled again → a cache hit");
    await asPerson("plugin.disable", { id: SPEECH });
    const refused = finRaw(sd, film, ["analysis", "run", "--clip", c1]);
    assertEqual(codeOf(refused), "ANALYZER_NOT_FOUND", "a run with the speech package disabled");
    need(/enable/.test(refused.json.error.fix ?? ""), `the fix names enabling: ${JSON.stringify(refused.json.error)}`);
    await asPerson("plugin.enable", { id: SPEECH });
    const jobsAt = await analyzeJobs();
    const again = await analysed(sd, film, ["analysis", "run", "--clip", c1], SPEECH);
    assertEqual([again.artifact, again.cached, await analyzeJobs()], [shown.artifact, true, jobsAt], "enabled again with no restart: c1's transcript is a cache hit");

    step(9, `gate 1: the fork ${FORK} from a throwaway registry, the same transcripts within A1`);
    const fork = join(work, "fork");
    const forked = forkTree(join(bundled, "speech"), fork, { from: SPEECH, to: FORK, languages: hookLanguages });
    log(`fork rewrote ${forked.changed.join(", ")}`);
    const regDir = join(work, "registry");
    const reg = makeRegistry(work, "speech", regDir, ["e2e"]);
    reg.publishDir(fork, FORK);
    await asPerson("registry.add", { cfg: { id: "speech", path: regDir }, root: { kind: "sha256", sha256: reg.rootSha256 } });
    assertEqual((await console_("registry.refresh", { id: "speech" })).results.map((r) => r.kind), ["refreshed"], "the refresh");
    const plan = await console_("plugin.plan", { id: FORK });
    need(plan.warnings.some((w) => w.code === "thirdPartyCode"), `the fork's plan warns thirdPartyCode: ${JSON.stringify(plan.warnings)}`);
    const installed = await asPerson("plugin.install", { planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } });
    assertEqual([installed.installed.kind, installed.installed.enabled], ["code", false], "the fork installed switched off");
    assertEqual((await asPerson("plugin.enable", { id: FORK })).installed.state, "active", "the fork enabled");
    // Its own choice (per plugin): the same files, so nothing downloads again.
    log(`the owner chose ${(await chooseFor(FORK)).join(", ")} for the fork`);
    // The analyzer profile: the fork's analyzer is not run (it declares models; the harness has
    // no model store), so this scenario is its effective conformance; the bundled tree itself is
    // refused by fin-plugin as a reserved publisher's (a §2.3 row, not a capability).
    const pf = analyzerProfile(fork);
    assertEqual([pf.status, pf.json?.code, pf.json?.details?.findings?.map((x) => [x.code, x.command])], [3, "PLUGIN_TEST_FAILED", [["ANALYZER_NOT_RUN", "speech"]]], "the fork's analyzer profile");
    const pb = analyzerProfile(join(bundled, "speech"));
    assertEqual(pb.json?.details?.problems?.map((x) => x.details?.reason), ["reservedPublisher"], "fin-plugin refuses the bundled tree's reserved publisher");
    const forkRun = await analysed(sd, film, ["analysis", "run", "--clip", c1, "--analyzer", `${FORK}:speech`], FORK);
    assertEqual([forkRun.analyzer, forkRun.cached], [`${FORK}:speech`, false], "the fork's own run");
    need(forkRun.artifact !== shown.artifact, "the fork's transcript is not the bundled artifact");
    const tf = transcriptOf(sd, film, forkRun.artifact);
    assertEqual(compareTranscripts(t1, tf), [], "c1's transcript by the fork equals the bundled one within A1");
    await stageDone(sd, film, "Voices", "line.flac", FORK_STAGE);
    const forkLib = await analysed(sd, film, ["analysis", "run", "--asset", a2, "--analyzer", `${FORK}:speech`], FORK);
    assertEqual(forkLib.cached, true, "the fork's library stage made the library file's transcript");
    assertEqual(compareTranscripts(t2, transcriptOf(sd, film, forkLib.artifact)), [], "the library file's transcript by the fork equals the bundled one within A1");

    step(10, "the journal: analysis.run, model.fetch (cached), the fork keyed, no free text");
    const entries = await storedEntries(server);
    const runs = entries.filter((e) => e.kind === "analysis.run");
    const fetches = entries.filter((e) => e.kind === "model.fetch");
    need(runs.length >= 4, `analysis.run entries: ${runs.length}`);
    // One per chosen model (8C Task 29: an unchosen one, whisper with en, is never fetched).
    assertEqual(fetches.map((e) => e.payload.outcome), chosen.map(() => "cached"), "one cached model.fetch per chosen model, none again for the fork");
    const named = runs.filter((e) => JSON.stringify(e.payload.analyzer).includes("finisher/speech/speech"));
    const keyed = runs.filter((e) => JSON.stringify(e.payload.analyzer).includes("hash"));
    need(named.length >= 2 && keyed.length >= 2 && named.length + keyed.length === runs.length, `analysis.run analyzers: ${JSON.stringify(runs.map((e) => e.payload.analyzer))}`);
    const hosts = [...new Set(lock.models.flatMap((m) => m.files.map((x) => new URL(x.url).host)))];
    const needles = [...needlesOf([t1, t2]), QUOTE, "voice.flac", "line.flac", "1089-134686", "121-121726", FORK, "e2e/speech", ...hosts, tmp, sd, work];
    need(existsSync(join(sd, "events")) && filesUnder(join(sd, "events")).length > 0, "the journal wrote no file: the grep would pass vacuously");
    const found = leaks(filesUnder(join(sd, "events")), needles);
    need(found.length === 0, `free text in the journal: ${JSON.stringify(found.slice(0, 3))}`);
    need(!needles.some((n) => JSON.stringify(entries).includes(n)), "free text in the stored entries");
    log(`speech: ok in ${((Date.now() - started) / 1000).toFixed(1)}s`);
  } finally {
    if (server) await stopServer(server);
    for (const [k, v] of Object.entries(saved)) if (v === undefined) delete process.env[k];
    else process.env[k] = v;
    removeTmp(tmp); // unlinks the server's links to the store's inodes, under the store's lock
    release?.();
  }
}
