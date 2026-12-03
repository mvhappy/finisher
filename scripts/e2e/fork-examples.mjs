// The examples' leg of the "fork" scenario (`fork.mjs`; P0 Task 4, 8J Task 15, fc §2.4 gate 1):
// each SDK example (`@example/ts-tools`, `@example/rust-tools`, staged by `plugin-code-lib.mjs`)
// and the agent-content parity example (`@example/agent-content`, one role, one prompt, one skill)
// and their forks under `@e2e/…` give `fin-plugin test --profile command|content` the same
// findings, and every consumer (command execution, `agent.guide`, `agent.savedPrompt.list|run`,
// `agent.session.start`) behaves alike on two copies of one project, naming each its own plugin.
// All are packed with `fin-plugin pack`, published to throwaway registries (publishers `example`
// and `e2e`), installed through a plan and enabled by a person.
import { spawnSync } from "node:child_process";
import { copyFileSync } from "node:fs";
import { join } from "node:path";
import { FIN, FIN_PLUGIN, ROOT, assertEqual, consoleCall, fin, log, socketCall } from "./lib.mjs";
import { waitSession } from "./agent-lib.mjs";
import { finAsync } from "./auth-lib.mjs";
import { agentSessionDiff, commandResultsDiff, findingsDiff, guideTopicDiff, savedPromptDiff } from "./fork-cases.mjs";
import { installFork } from "./fork-lib.mjs";
import { makeRegistry } from "./plugins-lib.mjs";
import { API, EXAMPLES, TITLE, stageExamples } from "./plugin-code-lib.mjs";
import { writeFixture } from "./fixture.mjs";
import { untag } from "./ids.mjs";

const need = (cond, what) => {
  if (!cond) throw new Error(what);
};

/** `fin-plugin test <dir> --profile <profile>`: its exit status and JSON report (the failure's `details.report` when it failed). */
function runProfile(dir, profile) {
  const r = spawnSync(FIN_PLUGIN, ["test", dir, "--profile", profile], { cwd: ROOT, encoding: "utf8", timeout: 180_000 });
  const text = (r.status === 0 ? r.stdout : r.stderr).trim();
  let json;
  try {
    json = JSON.parse(text);
  } catch {}
  log(`fin-plugin test ${dir} --profile ${profile} (exit ${r.status}) → ${text.slice(0, 160)}`);
  return { status: r.status, report: r.status === 0 ? json : json?.details?.report };
}

/** The originals packed and published to a registry of publisher `example`, planned, installed and enabled by a person. */
async function installOriginal({ server, work, examples }) {
  const dir = join(work, "registry-examples");
  const registry = makeRegistry(work, "examples", dir, ["example"]);
  for (const p of examples) registry.publishDir(p.src, p.id);
  await consoleCall(server, "registry.add", { cfg: { id: "examples", path: dir }, root: { kind: "sha256", sha256: registry.rootSha256 } });
  const refreshed = (await socketCall(server, "registry.refresh", { id: "examples" }, "console")).results.map((r) => r.kind);
  assertEqual(refreshed, ["refreshed"], "the refresh of the examples' registry");
  for (const p of examples) {
    const plan = await socketCall(server, "plugin.plan", { id: p.id }, "console");
    const warnings = (plan.warnings ?? []).map((w) => w.code);
    if (p.kind === "content") {
      assertEqual(warnings.includes("thirdPartyCode"), false, `${p.id}'s plan does not warn thirdPartyCode`);
      const accept = Object.fromEntries(warnings.map((code) => [code, true]));
      const done = await consoleCall(server, "plugin.install", { planId: plan.planId, digest: plan.digest, accept });
      assertEqual(done.installed.kind, "content", `${p.id} installed as content`);
    } else {
      assertEqual(warnings.includes("thirdPartyCode"), true, `${p.id}'s plan warns thirdPartyCode`);
      const done = await consoleCall(server, "plugin.install", { planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } });
      assertEqual([done.installed.kind, done.installed.enabled], ["code", false], `${p.id} installed switched off`);
    }
    assertEqual((await consoleCall(server, "plugin.enable", { id: p.id })).installed.state, "active", `${p.id} enabled`);
  }
}

/** A project of the plugin-code scenario's shape: two clips on V1 (the second after a gap in the source), the audio track muted. */
async function film(sd, tmp, name, clip) {
  const dir = join(tmp, name);
  const created = fin(sd, tmp, ["project", "create", dir, "--name", name]);
  const f = (args) => fin(sd, dir, args);
  copyFileSync(clip, join(dir, "clip.mp4"));
  const asset = f(["asset", "add", "clip.mp4"]).bindings.$asset;
  f(["clip", "insert", "--track", "t1", "--at", "0", "--asset", asset, "--dur", "2s"]);
  // Unlinked: the Rust example assumes unlinked items (a group's delete takes its members).
  f(["clip", "insert", "--no-audio", "--track", "t1", "--at", "end", "--asset", asset, "--in", "2s", "--dur", "2s"]);
  f(["track", "set", "t2", "mute", "true"]);
  f(["marker", "add", "--at", "2s", "--dur", "2s", "--label", "silence"]);
  return { dir, projectId: created.project.projectId, f };
}

/**
 * Exercises the agent-content parity example (`@example/agent-content`) and its fork
 * (`@e2e/agent-content`) through all three consumers on two copies of one project:
 *   - skill: `agent.guide` list and topic read;
 *   - saved prompt: `agent.savedPrompt.list` and `agent.savedPrompt.run` (fake harness);
 *   - role: `agent.session.start` by qualified role id (fake harness).
 */
async function agentContentConsumers({ server, a, b, ids }) {
  const listedTopics = (await socketCall(server, "agent.guide", { projectId: a.projectId }, "console")).topics;
  for (const id of [ids.from, ids.to]) {
    need(listedTopics.some((t) => t.slug === `${id}:pacing-checks`), `agent.guide list missing ${id}:pacing-checks`);
  }
  const origTopic = (await socketCall(server, "agent.guide", { projectId: a.projectId, topic: `${ids.from}:pacing-checks` }, "console")).topic;
  const forkTopic = (await socketCall(server, "agent.guide", { projectId: b.projectId, topic: `${ids.to}:pacing-checks` }, "console")).topic;
  assertEqual(guideTopicDiff(origTopic, forkTopic, ids), [], `agent.guide topic: ${ids.to} against ${ids.from}`);

  const listedPrompts = (await socketCall(server, "agent.savedPrompt.list", { projectId: a.projectId }, "console")).prompts;
  const origPrompt = listedPrompts.find((p) => p.id === `${ids.from}:tighten-pacing`);
  const forkPrompt = listedPrompts.find((p) => p.id === `${ids.to}:tighten-pacing`);
  need(origPrompt !== undefined && forkPrompt !== undefined, `agent.savedPrompt.list missing ${ids.from} or ${ids.to}`);
  assertEqual(savedPromptDiff(origPrompt, forkPrompt, ids), [], `agent.savedPrompt.list: ${ids.to} against ${ids.from}`);

  const runPrompt = async (side, pack) => {
    const started = await consoleCall(server, "agent.savedPrompt.run", { projectId: side.projectId, name: `${pack}:tighten-pacing`, params: { section: "intro" }, harness: "fake" });
    const done = await waitSession(server, started.sessionInfo.id, ["idle", "interrupted", "ended"]);
    assertEqual(done.status, "idle", `${pack} savedPrompt.run session ${done.id} reached idle`);
    return done;
  };
  const [promptA, promptB] = [await runPrompt(a, ids.from), await runPrompt(b, ids.to)];
  assertEqual(agentSessionDiff(promptA, promptB, { ...ids, prompted: true }), [], `agent.savedPrompt.run: ${ids.to} against ${ids.from}`);

  const runRole = async (side, pack) => {
    const started = await consoleCall(server, "agent.session.start", { projectId: side.projectId, role: `${pack}:pacer`, mode: "draft", prompt: "check pacing", harness: "fake" });
    const done = await waitSession(server, started.sessionInfo.id, ["idle", "interrupted", "ended"]);
    assertEqual(done.status, "idle", `${pack} role session ${done.id} reached idle`);
    return done;
  };
  const [roleA, roleB] = [await runRole(a, ids.from), await runRole(b, ids.to)];
  assertEqual(agentSessionDiff(roleA, roleB, ids), [], `agent.session.start: ${ids.to} against ${ids.from}`);
}

/**
 * Runs the leg: stages and installs the examples and their forks, compares the profiles' findings,
 * then exercises each example's consumers on two copies of one project (the originals on `a`, the
 * forks on `b`) and compares answers, commits and agent-content outputs.
 */
export async function examplesLeg({ server, sd, tmp, work }) {
  const staged = await stageExamples(work);
  const codeExamples = [
    { ...staged.ts, kind: "code" },
    { ...staged.rust, kind: "code" },
  ];
  const contentExample = { src: join(EXAMPLES, "agent-content"), id: "@example/agent-content", kind: "content" };
  const allExamples = [...codeExamples, contentExample];
  await installOriginal({ server, work, examples: allExamples });

  const codeForks = [];
  for (const p of codeExamples) {
    const to = `@e2e/${p.id.split("/")[1]}`;
    const made = await installFork({ server, work, src: p.src, from: p.id, to });
    need(made.plan.warnings.some((w) => w.code === "thirdPartyCode"), `${to}'s plan warns thirdPartyCode: ${JSON.stringify(made.plan.warnings)}`);
    assertEqual([made.installed.installed.kind, made.installed.installed.enabled], ["code", false], `${to} installed switched off`);
    assertEqual(made.enabled.installed.state, "active", `${to} enabled`);
    log(`fork ${to} rewrote ${made.changed.join(", ")}`);
    codeForks.push({ id: to, from: p.id, src: made.fork });
  }

  const contentForkTo = "@e2e/agent-content";
  const contentMade = await installFork({ server, work, src: contentExample.src, from: contentExample.id, to: contentForkTo });
  assertEqual((contentMade.plan.warnings ?? []).some((w) => w.code === "thirdPartyCode"), false, `${contentForkTo}'s plan does not warn thirdPartyCode`);
  assertEqual([contentMade.installed.installed.kind, contentMade.enabled.installed.state], ["content", "active"], `${contentForkTo} installed and enabled`);
  log(`fork ${contentForkTo} rewrote ${contentMade.changed.join(", ")}`);
  const contentFork = { id: contentForkTo, from: contentExample.id, src: contentMade.fork };

  // `fin-plugin test --profile command|content`: the same findings, and no finding at all on the originals.
  for (const [i, p] of codeExamples.entries()) {
    const [orig, fork] = [runProfile(p.src, "command"), runProfile(codeForks[i].src, "command")];
    need(orig.report !== undefined && fork.report !== undefined, `${p.id}: a profile run gave no report`);
    assertEqual(orig.report.findings, [], `${p.id}'s own command-profile findings`);
    assertEqual(findingsDiff(orig.report, fork.report, { from: p.id, to: codeForks[i].id }), [], `${codeForks[i].id}'s command profile against ${p.id}'s`);
    assertEqual([orig.status, fork.status], [0, 0], `${p.id} and its fork pass the command profile`);
  }
  const contentIds = { from: contentExample.id, to: contentFork.id };
  const [origContent, forkContent] = [runProfile(contentExample.src, "content"), runProfile(contentFork.src, "content")];
  need(origContent.report !== undefined && forkContent.report !== undefined, `${contentExample.id}: a content profile run gave no report`);
  assertEqual(origContent.report.findings, [], `${contentExample.id}'s own content-profile findings`);
  assertEqual(findingsDiff(origContent.report, forkContent.report, contentIds), [], `${contentFork.id}'s content profile against ${contentExample.id}'s`);
  assertEqual([origContent.status, forkContent.status], [0, 0], `${contentExample.id} and its fork pass the content profile`);

  // The commands and agent-content consumers, on two copies of one project: the originals on A, the forks on B.
  const clip = join(tmp, "fixture.mp4");
  await writeFixture(clip, 6);
  const [a, b] = [await film(sd, tmp, "FilmA", clip), await film(sd, tmp, "FilmB", clip)];
  const [ts, rust] = codeExamples.map((p, i) => ({ from: p.id, to: codeForks[i].id }));
  const commit = async (side, plugin, args) => {
    const r = side.f([plugin, ...args]);
    const tx = r.txId === undefined ? undefined : (await socketCall(server, "tx.get", { projectId: side.projectId, txId: r.txId })).record.tx;
    // Each project mints ids with its own device tag: equal once the tags are one placeholder.
    return untag({ outcome: r.outcome, data: r.data, dryRun: r.dryRun, ops: r.ops, tx: tx === undefined ? undefined : { author: tx.author, via: tx.via, ops: tx.ops } });
  };
  const same = async (what, ids, pick) => {
    const [x, y] = [await pick(a, ids.from), await pick(b, ids.to)];
    assertEqual(commandResultsDiff(x, y, ids), [], `${what}: ${ids.to} against ${ids.from}`);
    return [x, y];
  };
  const [dryA] = await same("ts trim-silence --dry-run", ts, (side, id) => commit(side, id, ["trim-silence", "--dry-run"]));
  assertEqual([dryA.outcome, dryA.dryRun, dryA.ops.map((o) => o.op)], ["data", true, ["item.delete"]], "the dry run's answer");
  const [rustA, rustB] = await same("rust trim-silence --mode lift", rust, (side, id) => commit(side, id, ["trim-silence", "--label", "silence", "--mode", "lift"]));
  assertEqual([rustA.outcome, rustA.tx.ops.length, rustB.tx.via.plugin.startsWith(`${rust.to}@`)], ["accepted", 1, true], "the Rust commit");
  const [tsA, tsB] = await same("ts trim-silence", ts, (side, id) => commit(side, id, ["trim-silence"]));
  assertEqual([tsA.outcome, tsB.tx.via.plugin.startsWith(`${ts.to}@`)], ["accepted", true], "the TS commit");
  assertEqual(untag(a.f(["view"]).lines), untag(b.f(["view"]).lines), "the two timelines after the commands");
  // `fetch-title` through the broker: asynchronously (the origin is served by this process).
  const fetchTitle = async (side, plugin, args) => {
    const r = await finAsync(FIN, sd, side.dir, [plugin, "fetch-title", ...args]);
    need(r.status === 0, `fin ${plugin} fetch-title: ${r.text} ${r.stderr}`);
    return { outcome: r.json.outcome, data: r.json.data };
  };
  await same("ts fetch-title", ts, (side, id) => fetchTitle(side, id, ["--url", `https://${API}/`]));
  const [rustPage] = await same("rust fetch-title", rust, (side, id) => fetchTitle(side, id, ["--path", "/"]));
  need(JSON.stringify(rustPage.data).includes(TITLE), `the Rust example's title: ${JSON.stringify(rustPage.data)}`);

  // Agent-content parity example: skill (`agent.guide`), saved prompt (`agent.savedPrompt.list|run`) and role (`agent.session.start`).
  await agentContentConsumers({ server, a, b, ids: contentIds });
  return { forks: [...codeForks.map((x) => x.id), contentFork.id], examples: allExamples.map((p) => p.id) };
}
