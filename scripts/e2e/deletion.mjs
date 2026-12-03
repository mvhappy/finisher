// The "deletion" scenario (P0 Task 5; fc §2.4 gate 2, "the deletion test"): the kernel with every
// bundled plugin switched off is a whole product, and each feature comes back when its plugin is
// enabled, with no restart.
//   1. a server; every `plugin.list` row with `source: bundled` disabled by the owner (a native
//      pack a dev build leaves out, `@finisher/speech` with no executable, is skipped with a line
//      saying so);
//   2. the server stopped and started again: it starts, every bundled row is still disabled;
//   3. a project; primitive-op edits commit (a clip insert, `fin item split`, a caption with a
//      `preset:` style, undo, redo); `fin view` prints the timeline, `fin look` renders a frame
//      (its hash against `deletion-golden/look.json`, where this machine class has an entry);
//      `fin style add --from @finisher/captions-basic:bold` is PLUGIN_DISABLED, the fix saying
//      to enable the plugin; `fin render --check` (no template, and `--template av1-web`) is
//      NAME_UNQUALIFIED naming `@finisher/formats` to enable (P0 Task 8: no kernel template);
//      `fin guide timeline-basics` and `agent.session.start` are NAME_UNQUALIFIED naming
//      `@finisher/agents` to enable (P0 Tasks 10–11: the host keeps no topic, role or prompt);
//   4. each feature returns, no restart: captions-basic enabled, the same `style add` succeeds
//      and the frame is the same; formats enabled, `fin render --check --template av1-web`
//      checks `@finisher/formats:av1-web` and, with a GPU adapter, a second of the clip renders
//      through it; agents enabled, `fin guide timeline-basics` serves `@finisher/agents:timeline-basics`
//      and `agent.session.start` starts an editor session on `@finisher/agents:editor`; speech's return
//      is `speech.mjs` step 8 (analysis refused while it is off, a cache hit once it is on again),
//      named here and not repeated;
//   5. the server's pid is the same from step 2's restart onward.
// Every bundled row needs a return leg in `deletion-lib.mjs` (`RETURN_LEGS`): a new bundled pack
// fails this scenario, naming the plugin, until it has one (P0 Decision 6). The look needs a GPU
// adapter (`FIN_GPU`); without one that frame is skipped, unless `FIN_REQUIRE_GPU=1`.
// `E2E_LOOK_BLESS=1` records the frame's hash (refused under CI).
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { FIN, ROOT, assertEqual, consoleCall, fin, finRaw, live, log, proveConnection, removeTmp, scenarioTmp, socketCall, startServer, stopServer } from "./lib.mjs";
import { waitSession } from "./agent-lib.mjs";
import { startModelServer } from "./agent-model.mjs";
import { withAgentsOff } from "./cli-guard.mjs";
import { tagOf, tagged } from "./ids.mjs";
import { blessing, filesDigest, machineClass, readPng, TIMELINE_SIZE } from "./look-lib.mjs";
import { FIXTURE_BUILDS } from "./scenarios.mjs";
import { RETURN_LEGS, assertReturnLegs, makeClip, planDisable, shippedIds } from "./deletion-lib.mjs";

const step = (n, text) => log(`step ${n}: ${text}`);
const need = (cond, what) => {
  if (!cond) throw new Error(what);
};
const CAPTIONS = "@finisher/captions-basic";
const FORMATS = "@finisher/formats";
const AGENTS = "@finisher/agents";
const MODEL = "e2e-deletion-model";
const GOLDEN = join(ROOT, "scripts", "e2e", "deletion-golden", "look.json");
const WORDS = [
  { text: "Morning", start: "0", end: "0.6" },
  { text: "light", start: "0.6", end: "1.2" },
];

// Builds the fixture writer: the clip the look draws is a real AV1 one (a black still has no pixels to hash).
export const SCENARIO = { order: 250, builds: FIXTURE_BUILDS, deadlineFactor: 2 };

/** The frame `fin look` draws at `at`, or `undefined` where there is no GPU adapter (a skip, unless FIN_REQUIRE_GPU=1). */
function lookFrame(sd, film, hasGpu, at) {
  if (!hasGpu) return undefined;
  const look = fin(sd, film, ["look", "--size", TIMELINE_SIZE, "--at", at]);
  assertEqual([look.kind, look.stills.length, [look.stills[0].width, look.stills[0].height]], ["drawn", 1, [1080, 1920]], "the frame fin look drew");
  const pic = readPng(look.stills[0].path);
  need(pic.rgba.some((b, i) => i % 4 !== 3 && b !== 0), "the frame fin look drew is empty: the clip is not on it");
  return { sha256: createHash("sha256").update(pic.rgba).digest("hex"), adapter: look.adapter, fixture: filesDigest([join(film, "a.mp4")]) };
}

/** The recorded hash of the frame on this machine class and adapter, checked or (E2E_LOOK_BLESS=1) written. */
function checkGolden(frame) {
  const key = { class: machineClass(), backend: frame.adapter?.backend, deviceType: frame.adapter?.deviceType, fixture: frame.fixture };
  const entries = existsSync(GOLDEN) ? JSON.parse(readFileSync(GOLDEN, "utf8")).entries : [];
  const same = (e) => e.class === key.class && e.backend === key.backend && e.deviceType === key.deviceType && e.fixture === key.fixture;
  if (blessing()) {
    mkdirSync(join(GOLDEN, ".."), { recursive: true });
    writeFileSync(GOLDEN, `${JSON.stringify({ note: "SHA-256 of the RGBA8 frame `fin look` draws in the e2e deletion scenario, per machine class, adapter and fixture clip (SHA-256 of the clip make_fixture wrote: its encoder may differ between machine classes). A machine with no entry compares nothing; E2E_LOOK_BLESS=1 records one.", entries: [...entries.filter((e) => !same(e)), { ...key, sha256: frame.sha256 }] }, null, 2)}\n`);
    log(`blessed the frame hash of ${key.class} ${key.backend} ${key.deviceType}`);
    return;
  }
  const entry = entries.find(same);
  if (entry === undefined) log(`no recorded frame hash for ${key.class} ${key.backend} ${key.deviceType}: the frame is checked against its later self only`);
  else assertEqual(frame.sha256, entry.sha256, "the frame's hash against its recorded one");
}

/** Calls `tag` as console with a challenge code and returns the refused FinError (throws if it succeeded). */
async function consoleFail(server, tag, payload) {
  const conn = await proveConnection(server, "console");
  try {
    const ch = await conn.call("console.challenge", {});
    if (ch._tag !== "Success") throw new Error(`console.challenge failed: ${JSON.stringify(ch)}`);
    const exit = await conn.call(tag, { ...payload, challenge: ch.value.code });
    if (exit._tag === "Success") throw new Error(`${tag} succeeded when a refusal was expected: ${JSON.stringify(exit.value)}`);
    const reasons = Array.isArray(exit.cause) ? exit.cause : (exit.cause?.reasons ?? []);
    const err = reasons.find((r) => r._tag === "Fail")?.error ?? exit.cause?.error;
    if (err === undefined) throw new Error(`${tag} failed without a FinError: ${JSON.stringify(exit)}`);
    return err;
  } finally {
    conn.close();
  }
}

export async function run() {
  const started = Date.now();
  const tmp = scenarioTmp("finisher-e2e-deletion-");
  live.tmp = tmp;
  const sd = join(tmp, "s");
  const film = join(tmp, "film");
  mkdirSync(sd, { recursive: true, mode: 0o700 });
  writeFileSync(join(sd, "settings.json"), `${JSON.stringify(withAgentsOff({ agents: { finPath: FIN }, fonts: { autoFetch: false } }))}\n`);
  let server;
  let models;
  try {
    models = await startModelServer({ model: MODEL, respond: () => ({ text: "Done." }) });
    step(1, "every bundled plugin disabled by the owner");
    server = await startServer(sd);
    const list = async () => socketCall(server, "plugin.list", {}, "console");
    const shipped = shippedIds(join(ROOT, "resources", "plugins", "bundled"));
    assertReturnLegs(shipped.map((id) => ({ id })), RETURN_LEGS); // a pack the tree ships without a leg fails before anything runs
    const plan = planDisable(await list(), shipped);
    assertReturnLegs(plan.rows, RETURN_LEGS);
    for (const s of plan.skipped) log(s.line);
    need(plan.rows.some((r) => r.id === CAPTIONS), `${CAPTIONS} is not a bundled row: ${JSON.stringify(plan.rows.map((r) => r.id))}`);
    for (const id of plan.disable) assertEqual((await consoleCall(server, "plugin.disable", { id })).installed.enabled, false, `${id} disabled`);
    const bundledIds = plan.rows.map((r) => r.id);
    const rowsAfter = async () => planDisable(await list(), shipped).rows.filter((r) => bundledIds.includes(r.id));
    const check = async (what) => {
      const rows = await rowsAfter();
      assertEqual(rows.map((r) => r.id), bundledIds, `${what}: the bundled rows`);
      assertEqual(rows.map((r) => [r.enabled, r.state]), bundledIds.map(() => [false, "disabled"]), `${what}: every bundled row disabled`);
    };
    await check("after the owner's switches");

    step(2, "the server stopped and started again: it starts, every bundled row is still disabled");
    await stopServer(server);
    server = await startServer(sd);
    const pid = server.info.pid;
    await check("after the restart");
    await consoleCall(server, "agent.local.set", { endpoint: models.baseUrl });
    log(`finisherd pid ${pid} from here on`);

    step(3, "the kernel alone: a project, primitive edits, view, look, and the disabled pack's refusal");
    const projectId = fin(sd, tmp, ["project", "create", film, "--name", "Deletion"]).project.projectId;
    const f = (args) => fin(sd, film, args);
    const clipFile = join(film, "a.mp4");
    makeClip(clipFile);
    const asset = f(["asset", "add", "a.mp4"]);
    const id = tagged(tagOf(asset));
    const caption = f(["track", "add", "--kind", "caption"]).bindings.$track;
    const clip = f(["clip", "insert", "--track", "t1", "--at", "0", "--asset", id("a1"), "--dur", "3s"]).bindings.$clip;
    const split = f(["item", "split", clip, "--at", "1s"]);
    assertEqual(split.kind, "committed", "fin item split");
    writeFileSync(join(film, "words.json"), JSON.stringify(WORDS));
    const imported = f(["caption", "import", "--track", caption, "--words", "words.json", "--style", "preset:bold"]);
    assertEqual(imported.kind, "committed", "a caption with a preset: style");
    const captionIds = imported.resolved.items.map((p) => imported.bindings[p]);
    const shown = () => f(["view"]).lines.join("\n");
    need(captionIds.length > 0 && captionIds.every((c) => shown().includes(c)), `fin view lacks the captions ${captionIds}: ${shown()}`);
    assertEqual(f(["undo"]).undone.length, 1, "undo the caption import");
    need(captionIds.every((c) => !shown().includes(c)), "the undone captions are still on fin view");
    assertEqual(f(["redo"]).redone.length, 1, "redo the caption import");
    need(captionIds.every((c) => shown().includes(c)), "the redone captions are not back on fin view");
    need(shown().includes(clip) && shown().startsWith("== tl1"), `fin view prints the timeline: ${shown()}`);
    const hasGpu = fin(sd, tmp, ["media", "caps"]).gpu != null;
    if (!hasGpu) {
      if (process.env.FIN_REQUIRE_GPU === "1") throw new Error("FIN_REQUIRE_GPU=1 but the media worker opened no GPU adapter");
      log("SKIP the look: no GPU adapter (set FIN_GPU, or FIN_REQUIRE_GPU=1 to fail)");
    }
    const before = lookFrame(sd, film, hasGpu, "0.5s");
    if (before !== undefined) checkGolden(before);
    const refused = finRaw(sd, film, ["style", "add", "--name", "Bold", "--from", `${CAPTIONS}:bold`]);
    assertEqual(refused.json?.error?.code, "PLUGIN_DISABLED", "a style from the disabled captions-basic");
    need(/enable/.test(refused.json.error.fix ?? ""), `the fix names enabling the plugin: ${JSON.stringify(refused.json.error)}`);
    for (const [args, details] of [
      [[], { kind: "formatTemplate", reason: "noDefault" }],
      [["--template", "av1-web"], { kind: "formatTemplate", name: "av1-web" }],
    ]) {
      const e = finRaw(sd, film, ["render", "--check", ...args]).json?.error;
      assertEqual([e?.code, ...Object.keys(details).map((k) => e?.details?.[k])], ["NAME_UNQUALIFIED", ...Object.values(details)], `fin render --check ${args.join(" ")} with formats disabled`);
      need((e.fix ?? "").includes(`enable ${FORMATS}`), `the fix names enabling ${FORMATS}: ${JSON.stringify(e)}`);
    }
    const guideOff = finRaw(sd, film, ["guide", "timeline-basics"]).json?.error;
    assertEqual([guideOff?.code, guideOff?.details?.kind, guideOff?.details?.name], ["NAME_UNQUALIFIED", "skill", "timeline-basics"], "fin guide timeline-basics with agents disabled");
    need((guideOff.fix ?? "").includes(`enable ${AGENTS}`), `the fix names enabling ${AGENTS}: ${JSON.stringify(guideOff)}`);
    const sessionReq = { projectId, provider: "local", model: MODEL, mode: "draft", prompt: "check" };
    const sessionOff = await consoleFail(server, "agent.session.start", sessionReq);
    assertEqual([sessionOff.code, sessionOff.details?.kind, sessionOff.details?.name], ["NAME_UNQUALIFIED", "role", "editor"], "agent.session.start with agents disabled");
    need((sessionOff.fix ?? "").includes(`enable ${AGENTS}`), `the fix names enabling ${AGENTS}: ${JSON.stringify(sessionOff)}`);

    step(4, "each feature returns with no restart");
    log(`${CAPTIONS}: ${RETURN_LEGS[CAPTIONS].text}`);
    assertEqual((await consoleCall(server, "plugin.enable", { id: CAPTIONS })).installed.enabled, true, "captions-basic enabled");
    assertEqual(f(["style", "add", "--name", "Bold", "--from", `${CAPTIONS}:bold`]).resolved.pack.id, CAPTIONS, "the style from the enabled pack");
    const after = lookFrame(sd, film, hasGpu, "0.5s");
    if (before !== undefined) assertEqual(after.sha256, before.sha256, "the frame with captions-basic on is the one drawn with it off");
    log(`${FORMATS}: ${RETURN_LEGS[FORMATS].text}`);
    assertEqual((await consoleCall(server, "plugin.enable", { id: FORMATS })).installed.enabled, true, "formats enabled");
    // A second of the clip clear of the captions (no font cache is needed to measure them).
    const checked = f(["render", "--check", "--template", "av1-web", "--from", "1.5s", "--to", "2.5s"]);
    assertEqual(checked.kind, "checked", "fin render --check --template av1-web with formats on");
    if (before === undefined) log("SKIP the render: no GPU adapter (the check ran)");
    else {
      const done = f(["render", "--template", "av1-web", "--from", "1.5s", "--to", "2.5s", "--out", "formats-back.mp4", "--json"]);
      assertEqual([done.kind, done.templateRef.name === `${FORMATS}:av1-web`], ["report", true], "fin render with formats on");
    }
    log(`${AGENTS}: ${RETURN_LEGS[AGENTS].text}`);
    assertEqual((await consoleCall(server, "plugin.enable", { id: AGENTS })).installed.enabled, true, "agents enabled");
    assertEqual(f(["guide", "timeline-basics"]).topic.slug, `${AGENTS}:timeline-basics`, "fin guide timeline-basics with agents on");
    const sessionStarted = await consoleCall(server, "agent.session.start", sessionReq);
    const sessionDone = await waitSession(server, sessionStarted.sessionInfo.id, ["idle", "interrupted", "ended"]);
    assertEqual([sessionDone.status, sessionDone.role, sessionDone.roleId], ["idle", "editor", `${AGENTS}:editor`], "agent.session.start with agents on (no restart)");
    need(models.requests().length > 0, "the returned agent session made no model request");
    for (const r of plan.rows.filter((r) => r.id !== CAPTIONS && r.id !== FORMATS && r.id !== AGENTS)) {
      const leg = RETURN_LEGS[r.id];
      log(`${r.id}: its return is the ${leg.scenario} scenario${leg.step === undefined ? "" : `'s step ${leg.step}`} (${leg.scenario}.mjs), not repeated here`);
    }
    for (const s of plan.skipped) log(`${s.id}: its return leg is ${RETURN_LEGS[s.id].scenario}.mjs step ${RETURN_LEGS[s.id].step ?? "-"}; omitted here, so not run`);

    step(5, "the server's pid is the same throughout");
    const info = JSON.parse(readFileSync(join(sd, "finisherd.json"), "utf8"));
    assertEqual([info.pid, server.info.pid, server.child.exitCode, server.child.signalCode], [pid, pid, null, null], "the server that started after the restart served every step");
    log(`deletion: ok in ${((Date.now() - started) / 1000).toFixed(1)}s`);
  } finally {
    if (server) await stopServer(server);
    await models?.close();
    removeTmp(tmp);
  }
}
