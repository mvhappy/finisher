// The "workspace" scenario (7G plan Task 15): the agent workspace and the full `fin`, on a real
// `finisherd` with the test-hooks fin-node (fixture writers) and sessions of the scripted `fake`
// harness (a scripts file, `FIN_TEST_FAKE_SCRIPTS`) whose turns run `fin` from the session's
// workspace as the credential's agent. An `editor` session in `draft` mode:
//   1. `fin context` and `fin guide timeline-basics`; 2. a file it writes (`logo.svg`, the stand-in
//   for `workspace_write`) is placed into `assets/` by `fin asset add`; 3. `media/interview.mp4`
//   is linked in place, nothing copied; 4. `fin asset update` replaces the logo, `fin undo`
//   restores the first; 5. `fin apply` of six edits with `expect.rev`, then the same spec again:
//   `CONFLICT {reason: headMoved}`; 6. `fin batch` (a 4C edit and an insert, one commit);
//   7. `fin note`, shown by `fin context`; 8. `fin look`, a 2-minute `fin render`, and a 12-minute
//   one that asks (`default.render-long-draft`) and a person approves; 9. the drafts bin stream
//   (`workspace.watch`) registers `logo.svg` once the session is merged to main; 10. after the
//   session ends, a second session's `fin workspace gc` asks, a person approves the very list, the
//   first session's unregistered files go and `assets/` and the linked file stay; 11. the paper
//   edit by quote is skipped (built, Task 5, but no analyzer makes a transcript on a server yet:
//   8C Task 17's run half; `crates/fin/tests/cli_apply_paper.rs` covers it on a seeded cache);
//   12. D54: `fin schema --registry` rows carry `id`, `fin schema status --output` is a schema. Step 8's drawing (look, a waited render) needs a GPU adapter (`FIN_GPU=software` on
//   lavapipe): without one those assertions are skipped with a reason, unless `FIN_REQUIRE_GPU=1`;
//   what does not draw (the job's admission, the card, the approval) is asserted either way.
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, readdirSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { getSession, waitSession } from "./agent-lib.mjs";
import { withAgentsOff } from "./cli-guard.mjs";
import { TEST_NATIVE_DIR, writeFixture, writeFixtureOf } from "./fixture.mjs";
import { tagOf, tagged } from "./ids.mjs";
import { assertEqual, connectWs, consoleRpc, fin, finRaw, live, log, removeTmp, scenarioTmp, startServer, stopServer, FIN } from "./lib.mjs";
import { STEPS, edit, jsonl, script, sixEdits, specOf, svg, turns, wavBytes } from "./workspace-lib.mjs";

export { STEPS };

const step = (n) => log(`step ${n}: ${STEPS[n - 1]}`);
const need = (ok, what) => {
  if (!ok) throw new Error(what);
};
const sha = (path) => createHash("sha256").update(readFileSync(path)).digest("hex");
const listing = (dir) => (existsSync(dir) ? readdirSync(dir).sort() : []);
/** The first object in `value` (any depth) whose `id` is `id`. */
const byId = (value, id) => {
  if (value === null || typeof value !== "object") return undefined;
  if (value.id === id) return value;
  for (const v of Object.values(value)) {
    const found = byId(v, id);
    if (found) return found;
  }
  return undefined;
};

// The "workspace" scenario (scripts/e2e/workspace*.mjs) runs `fake` sessions whose turns run `fin` from
// the session's workspace (7G Task 15): `fin context` and `fin guide`, a written file placed into
// `assets/` and a project file linked in place, `fin asset update` and `fin undo`, `fin apply`
// with `expect.rev` (a second run is `headMoved`), `fin batch`, `fin note`, `fin look` and renders
// (a 12-minute one asks and a person approves), the drafts bin stream registering the placed
// logo once merged, and a second session's `fin workspace gc` (a person approves the list; the
// ended session's drafts go, `assets/` and the linked file stay); D54's registry ids and output
// schemas. The drawing steps need a GPU adapter (`FIN_GPU`) and are skipped without one unless
// `FIN_REQUIRE_GPU=1`; the paper edit step is skipped until an analyzer can make the transcript.
export const SCENARIO = { order: 230 };

export async function run() {
  const started = Date.now();
  const tmp = scenarioTmp("finisher-e2e-workspace-");
  live.tmp = tmp;
  const sd = join(tmp, "server");
  const project = join(tmp, "film");
  // What a session's child reads sits in the project, its results in the session's TMPDIR
  // (`workspace-lib.mjs` RUNNER: the Linux agent profile allows nothing else, #850).
  const e2eDir = join(project, ".e2e");
  const cmdFile = join(e2eDir, "steps.json");
  const outName = "results.json";
  let server;
  let ws;
  try {
    mkdirSync(sd, { recursive: true, mode: 0o700 });
    writeFileSync(join(sd, "settings.json"), `${JSON.stringify(withAgentsOff({ agents: { finPath: FIN }, fonts: { autoFetch: false } }))}\n`);
    const scripts = join(tmp, "fake-scripts.json");
    writeFileSync(scripts, JSON.stringify(script(cmdFile, outName)));
    server = await startServer(sd, { FIN_TEST_HOOKS: "1", FIN_NODE_BINARY_DIR: TEST_NATIVE_DIR, FIN_TEST_FAKE_SCRIPTS: scripts });
    const person = (args, cwd = project) => fin(sd, cwd, args);
    const personRaw = (args, cwd = project) => finRaw(sd, cwd, args);

    // The project: a still twice on t1 (c1, c2: images are not drawn in an export yet, so the renders
    // start after them), twelve minutes of tone on t2 from 20 s, and a second
    // media file the agent will link; nothing else is catalogued yet.
    const projectId = person(["project", "create", project, "--name", "Film"], tmp).project.projectId;
    person(["timeline", "set", "tl1", "resolution", "160x90"]); // renders stay tiny
    mkdirSync(e2eDir, { recursive: true });
    mkdirSync(join(project, "media"), { recursive: true });
    await writeFixtureOf("png", join(project, "media", "base.png")); // a still: every host decodes it (the MP4 fixtures are H.264)
    await writeFixture(join(project, "media", "interview.mp4"));
    writeFileSync(join(project, "media", "tone.wav"), wavBytes(12 * 60));
    const base = person(["asset", "add", "media/base.png"]).bindings.$asset;
    const id = tagged(tagOf(base));
    const insert = (at, asset, track, dur) => person(["image", "insert", "--track", track, "--at", at, "--asset", asset, "--dur", dur]).bindings.$image;
    const insertAudio = (asset) => person(["clip", "insert", "--track", "t2", "--at", "20s", "--asset", asset, "--dur", "720s"]);
    const c1 = insert("0", base, "t1", "4s");
    const c2 = insert("end", base, "t1", "4s");
    const tone = person(["asset", "add", "media/tone.wav"]).bindings.$asset;
    insertAudio(tone);
    const interview = join(project, "media", "interview.mp4");
    const interviewSha = sha(interview);
    ws = await connectWs(server);

    const runner = turns({ server, cmdFile, outName });
    const gate = (name) => join(e2eDir, `gate-${name}`);
    const start = (steps) => {
      writeFileSync(cmdFile, JSON.stringify(steps));
      return consoleRpc(server, "agent.session.start", { projectId, harness: "fake", role: "editor", mode: "draft", prompt: "go" });
    };
    const ok = (r, what) => {
      need(r.code === 0 && r.json !== undefined, `${what}: exit ${r.code}: ${r.stdout}${r.stderr}`);
      return r.json;
    };
    const refused = (r, code, exit, what) => {
      need(r.code === exit && r.json?.error?.code === code, `${what}: expected ${code} (exit ${exit}), got exit ${r.code}: ${r.stdout}${r.stderr}`);
      return r.json.error;
    };

    step(1);
    const started1 = await start([{ argv: ["context"] }, { argv: ["guide", "timeline-basics"] }]);
    const sessionId = started1.sessionInfo.id;
    const [context, guide] = await runner.finish(sessionId);
    const ctx = ok(context, "fin context");
    assertEqual([ctx.project?.name, typeof ctx.branch === "string" || typeof ctx.branch?.name === "string"], ["Film", true], `fin context: ${context.stdout.slice(0, 400)}`);
    need(guide.code === 0 && /timeline/i.test(guide.stdout) && guide.stdout.length > 500, `fin guide timeline-basics: exit ${guide.code}: ${guide.stdout.slice(0, 300)}${guide.stderr}`);
    const branch = (await getSession(server, sessionId)).rootBranch;
    const workspace = join(project, "workspace", sessionId);
    const logo1 = svg("#c00");
    const logo2 = svg("#08c");

    step(2);
    const [wrote, added] = await runner.run(sessionId, [{ write: { path: "logo.svg", text: logo1 } }, { argv: ["asset", "add", "logo.svg"] }]);
    need(wrote.code === 0, "the workspace write");
    const addedJson = ok(added, "fin asset add logo.svg");
    const logo = addedJson.bindings?.$asset;
    need(typeof logo === "string", `no asset binding: ${added.stdout}`);
    const placed1 = addedJson.resolved?.placed?.path ?? addedJson.resolved?.path;
    need(/^assets\/logo-[0-9a-f]{16}\.svg$/.test(placed1), `the placed path: ${added.stdout}`);
    assertEqual(addedJson.resolved?.placed?.copied, true, "the file was copied into assets/");
    assertEqual(readFileSync(join(project, placed1), "utf8"), logo1, "the placed file is the written one");
    assertEqual(readFileSync(join(workspace, "logo.svg"), "utf8"), logo1, "the workspace original is kept");
    const assetsAfterPlace = listing(join(project, "assets"));
    assertEqual(assetsAfterPlace.length, 1, "assets/ holds the placed file alone");

    step(3);
    const [linked] = await runner.run(sessionId, [{ argv: ["asset", "add", "../../media/interview.mp4"] }]);
    const linkedJson = ok(linked, "fin asset add media/interview.mp4");
    need(linkedJson.resolved?.placed === null || linkedJson.resolved?.placed === undefined, `a project file is linked, not placed: ${linked.stdout}`);
    // The host's own path: `\` on Windows.
    need(String(linkedJson.resolved?.path).replaceAll("\\", "/").endsWith("media/interview.mp4"), `the linked path: ${linked.stdout}`);
    assertEqual(listing(join(project, "assets")), assetsAfterPlace, "nothing was copied into assets/");
    assertEqual(sha(interview), interviewSha, "the linked file is untouched");

    step(4);
    const [wrote2, updated, afterUpdate, undone, afterUndo] = await runner.run(sessionId, [
      { write: { path: "logo-v2.svg", text: logo2 } },
      { argv: ["asset", "update", logo, "logo-v2.svg"] },
      { argv: ["asset", "ls"] },
      { argv: ["undo"] },
      { argv: ["asset", "ls"] },
    ]);
    need(wrote2.code === 0, "the second workspace write");
    const upd = ok(updated, "fin asset update");
    const placed2 = upd.resolved?.path;
    need(/^assets\/logo-v2-[0-9a-f]{16}\.svg$/.test(placed2) && placed2 !== placed1, `the replacement's path: ${updated.stdout}`);
    assertEqual(byId(ok(afterUpdate, "fin asset ls"), logo)?.path, placed2, "the asset now names the replacement");
    ok(undone, "fin undo");
    assertEqual(byId(ok(afterUndo, "fin asset ls"), logo)?.path, placed1, "undo restored the first logo");
    need(existsSync(join(project, placed2)), "the replacement's file stays in assets/ (the history names it)");

    step(5);
    const status = (await runner.run(sessionId, [{ argv: ["status"] }]))[0];
    const written = ok(status, "fin status").rev;
    need(Number.isInteger(written), `the head rev: ${status.stdout}`);
    const spec = specOf(sixEdits({ c1, c2 }), written);
    const specStep = [{ write: { path: "spec.json", text: JSON.stringify(spec) } }, { argv: ["apply", "spec.json"] }];
    const [, applied, again] = await runner.run(sessionId, [...specStep, { argv: ["apply", "spec.json"] }]);
    const landed = ok(applied, "fin apply");
    assertEqual([landed.rev, landed.steps?.length], [written + 1, 6], `fin apply: ${applied.stdout.slice(0, 400)}`);
    const moved = refused(again, "CONFLICT", 4, "the same spec again");
    assertEqual([moved.details?.reason, moved.details?.expected, moved.details?.head], ["headMoved", written, written + 1], "headMoved details");

    step(6);
    const batchLines = [edit("param.set", { target: c1, path: "opacity", value: 0.8 }), edit("image.insert", { track: "t1", at: "end", asset: base, dur: "2s" })];
    const [batched, afterBatch] = await runner.run(sessionId, [{ argv: ["batch"], stdin: jsonl(batchLines) }, { argv: ["status"] }]);
    const b = ok(batched, "fin batch");
    assertEqual([b.rev, ok(afterBatch, "fin status").rev], [written + 2, written + 2], `one commit for both lines: ${batched.stdout.slice(0, 300)}`);
    assertEqual([b.steps?.length, typeof b.bindings?.$image1 === "string" || Object.keys(b.bindings ?? {}).length > 0], [2, true], `both lines resolved: ${batched.stdout.slice(0, 300)}`);

    step(7);
    const [noted, ctxAfter] = await runner.run(sessionId, [{ argv: ["note", "the intro is the weak spot"] }, { argv: ["context"] }]);
    const n = ok(noted, "fin note");
    assertEqual(n.path, `workspace/${sessionId}/notes/0001.md`, "the note's file");
    assertEqual(readFileSync(join(project, n.path), "utf8"), "the intro is the weak spot", "the note's text");
    const c = ok(ctxAfter, "fin context");
    assertEqual([c.notesTotal, c.notes?.[0]?.text], [1, "the intro is the weak spot"], "fin context shows the note");

    step(8);
    const caps = person(["media", "caps"], tmp);
    const gpu = Boolean(caps.gpu);
    const cardsOf = (id = sessionId) => cardsFor(server, id);
    const drawn = [{ argv: ["look", "--at", "1s", "--size", "160x90"] }, { argv: ["render", "--from", "20", "--to", "140", ...(gpu ? [] : ["--no-wait"])] }];
    // Its own file: with a GPU the waited 2-minute render has written the default one already
    // (`EXPORT_DESTINATION {reason: exists}`).
    const longRender = { argv: ["render", "--from", "20", "--to", "740", "--out", "workspace/shared/exports/long.mp4", "--no-wait"] };
    // One turn: the long render asks, the turn waits for the person's answer, then repeats it.
    await runner.begin(sessionId, [...drawn, longRender, { wait: gate("render") }, longRender]);
    await waitSession(server, sessionId, ["waitingApproval"], 150_000); // a waited render comes first (under the scenario deadline)
    const [pending, ...more] = (await cardsOf()).filter((c) => c.status === "open");
    assertEqual([more.length, pending.subject?.rule, pending.subject?.command], [0, "default.render-long-draft", "render"], "one open card: the long render's rule");
    assertEqual((await cardsOf()).length, 1, "the 2-minute render asked nothing");
    await consoleRpc(server, "agent.approval.answer", { id: pending.id, decision: "allow" });
    writeFileSync(gate("render"), "go");
    const [look, short, long1, , admitted] = await runner.finish(sessionId);
    assertEqual([long1.code, long1.json?.error?.code, long1.json?.error?.details?.approval], [8, "APPROVAL_PENDING", pending.id], "the 12-minute render asked");
    if (gpu) {
      const shot = ok(look, "fin look");
      // The frame's file is a host path (`\` on Windows, #719).
      need((shot.stills ?? []).some((f) => String(f.path).replaceAll("\\", "/").includes("workspace/shared/look/")), `the frame lands in shared/look: ${look.stdout.slice(0, 300)}`);
      ok(short, "the 2-minute render");
      need(readdirSync(join(project, "workspace", "shared", "exports")).some((f) => f.endsWith(".mp4") && f !== "long.mp4"), "the 2-minute render's file is in shared/exports");
    } else {
      need(process.env.FIN_REQUIRE_GPU !== "1", "FIN_REQUIRE_GPU=1 but the media worker opened no GPU adapter");
      log("SKIP step 8's drawing: no GPU adapter (set FIN_GPU, or FIN_REQUIRE_GPU=1 to fail); the admission and the card are asserted");
      assertEqual([look.code, look.json?.error?.code], [5, "GPU_UNAVAILABLE"], `fin look without an adapter: ${look.stdout}`);
      // `--no-wait` answers the job by its id (#571 item 4): `fin job show` has its view.
      const job = ok(short, "the 2-minute render's admission (--no-wait)").job;
      need(typeof job === "string", `the render's job id: ${short.stdout.slice(0, 300)}`);
      const view = person(["job", "show", job], tmp);
      assertEqual([view.kind, view.owner?.kind], ["media.render", "agent"], `the render is the agent's job: ${JSON.stringify(view).slice(0, 300)}`);
    }
    const longJob = ok(admitted, "the approved 12-minute render").job;
    need(typeof longJob === "string", `the approved render is admitted as a job: ${admitted.stdout.slice(0, 300)}`);
    assertEqual(person(["job", "show", longJob], tmp).kind, "media.render", "the approved render's job");
    personRaw(["job", "cancel", longJob], tmp); // not wanted past its admission (it may have ended already: either answer is fine)

    step(9);
    const seen = [];
    const watch = ws.stream("workspace.watch", { projectId }, (e) => seen.push(e));
    await waitSeen(seen, (e) => e.type === "snapshot", "the drafts snapshot");
    const logoPath = `workspace/${sessionId}/logo.svg`;
    const inSnapshot = seen[0].files.find((f) => f.path === logoPath);
    need(inSnapshot !== undefined && !inSnapshot.registered, `logo.svg is an unregistered draft before the merge: ${JSON.stringify(seen[0]).slice(0, 400)}`);
    const merged = person(["merge", branch]);
    need(merged.merge !== undefined, `the person's merge: ${JSON.stringify(merged).slice(0, 300)}`);
    const registered = await waitSeen(seen, (e) => e.type === "registered" && e.file.path === logoPath, "logo.svg registered on main");
    assertEqual(registered.file.registered, true, "the registered file");
    ws.interrupt(watch.id);

    step(10);
    const first = (await runner.run(sessionId, [{ argv: ["workspace", "ls", "--unregistered"] }]))[0];
    const drafts = ok(first, "fin workspace ls --unregistered");
    const draftPaths = JSON.stringify(drafts);
    need(draftPaths.includes(`workspace/${sessionId}/notes/0001.md`), `the note is an unregistered draft: ${draftPaths.slice(0, 400)}`);
    await consoleRpc(server, "agent.session.end", { sessionId });
    const assetsBefore = listing(join(project, "assets"));
    // A person's gc only lists (the fix names the list); an agent's deletion asks first.
    const listed = person(["workspace", "gc"]);
    const hash = listed.hash ?? listed.list?.hash;
    need(typeof hash === "string" && /^sha256:/.test(hash), `a person's gc lists first: ${JSON.stringify(listed).slice(0, 400)}`);
    need((listed.paths ?? listed.list?.paths ?? []).every((p) => p.startsWith("workspace/") || p.startsWith(".finisher/")), `only workspace files are candidates: ${JSON.stringify(listed).slice(0, 600)}`);
    need(JSON.stringify(listed).includes(`workspace/${sessionId}/notes/0001.md`), "the ended session's note is a candidate");
    // The second session's one turn: gc asks, the turn waits for the answer, then deletes the approved list.
    const second = (await start([{ argv: ["workspace", "gc"] }, { wait: gate("gc") }, { argv: ["workspace", "gc", "--list", hash] }])).sessionInfo.id;
    await waitSession(server, second, ["waitingApproval"]);
    const [gcPending, ...gcMore] = (await cardsOf(second)).filter((c) => c.status === "open");
    assertEqual([gcMore.length, gcPending.subject?.rule, gcPending.subject?.command], [0, "builtin.workspace-gc", "workspace.gc"], "the gc card");
    assertEqual(gcPending.subject?.args?.list?.hash, hash, "the card's list is the one a person listed");
    await consoleRpc(server, "agent.approval.answer", { id: gcPending.id, decision: "allow" });
    writeFileSync(gate("gc"), "go");
    const [asked, , deleted] = await runner.finish(second);
    assertEqual([asked.code, asked.json?.error?.code, asked.json?.error?.details?.approval], [8, "APPROVAL_PENDING", gcPending.id], `the agent's workspace gc asked: ${asked.stdout.slice(0, 500)}${asked.stderr}`);
    const done = ok(deleted, "fin workspace gc --list");
    need(done.deletedFiles?.includes(`workspace/${sessionId}/notes/0001.md`), `the note was deleted: ${deleted.stdout.slice(0, 400)}`);
    need(!existsSync(join(project, `workspace/${sessionId}/notes/0001.md`)), "the note is gone from disk");
    assertEqual([...done.deletedFiles].sort(), [...listed.deletedFiles].sort(), "exactly the list a person approved was deleted");
    // `ls` calls a file registered only when a placement of its bytes is used at the head of main or
    // the caller's branch; gc keeps whatever any commit ever named. After step 4's undo, logo-v2.svg is
    // an unregistered draft for `ls` and still kept by gc (the history names its placement).
    const own = `workspace/${sessionId}/`;
    const draftFiles = (drafts.files ?? []).map((f) => f.path).filter((p) => p.startsWith(own));
    need(done.deletedFiles.every((p) => draftFiles.includes(p)), `gc deleted only drafts: ${JSON.stringify({ deletedFiles: done.deletedFiles, draftFiles })}`);
    assertEqual(draftFiles.filter((p) => !done.deletedFiles.includes(p)), [`${own}logo-v2.svg`], "the one draft gc keeps is the file a commit named (undone, still in history)");
    assertEqual(listing(workspace).filter((n) => n !== "notes").sort(), ["logo-v2.svg", "logo.svg"], "nothing else is left in the first session's workspace");
    need(existsSync(join(workspace, "logo.svg")), "the registered draft stays: only unregistered files are collected");
    assertEqual(listing(join(project, "assets")), assetsBefore, "assets/ keeps the placed files");
    assertEqual(sha(interview), interviewSha, "the linked project file is untouched");
    need(!done.deletedFiles.some((p) => !p.startsWith("workspace/") && !p.startsWith(".finisher/")), `gc deleted only workspace files: ${JSON.stringify(done.deletedFiles)}`);

    step(11);
    log("SKIP paper edit by quote: no analyzer makes a transcript on this server yet (8C Task 17 run half); cli_apply_paper.rs covers it on a seeded cache");

    step(12);
    const registry = person(["schema", "--registry"], tmp);
    const rows = registry.commands ?? [];
    need(rows.length > 0 && rows.every((r) => typeof r.id === "string" && r.id.length > 0), `schema --registry rows carry id: ${JSON.stringify(rows.find((r) => typeof r.id !== "string"))}`);
    const out = person(["schema", "status", "--output"], tmp);
    need(typeof out === "object" && (out.$schema !== undefined || out.type !== undefined || out.properties !== undefined), `schema status --output is a schema: ${JSON.stringify(out).slice(0, 300)}`);
    log(`PASS workspace in ${((Date.now() - started) / 1000).toFixed(1)}s`);
  } finally {
    // A child still holding its turn (`wait`) is released, so a failure never leaves one spinning.
    for (const name of ["render", "gc"]) {
      try {
        writeFileSync(join(e2eDir, `gate-${name}`), "stop");
      } catch {
        // The temp dir is gone or never made.
      }
    }
    try {
      ws?.close?.();
      if (server) await stopServer(server);
    } finally {
      removeTmp(tmp);
    }
  }
}

/** The session's approval cards (every status), oldest first. */
async function cardsFor(server, sessionId) {
  return (await consoleRpc(server, "agent.approval.list", {}, { confirm: false })).approvals.filter((a) => a.session === sessionId);
}

/** Waits for the first event of `seen` that `pred` accepts. */
async function waitSeen(seen, pred, what, timeoutMs = 20_000) {
  const deadline = Date.now() + timeoutMs;
  for (;;) {
    const hit = seen.find(pred);
    if (hit) return hit;
    if (Date.now() > deadline) throw new Error(`timed out waiting for ${what}: ${JSON.stringify(seen).slice(0, 600)}`);
    await new Promise((r) => setTimeout(r, 50));
  }
}
