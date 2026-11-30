// The examples' leg of the "fork" scenario (`fork.mjs`; P0 Task 4, fc §2.4 gate 1): each SDK
// example (`@example/ts-tools`, `@example/rust-tools`, staged by `plugin-code-lib.mjs`) and its
// fork under `@e2e/…` give `fin-plugin test --profile command` the same findings, and every command
// of the scenario "plugin-code" runs answers the same `data` and commits the same ops on two copies
// of one project, the commit's `via` naming each its own plugin. Both are installed from throwaway
// registries (publishers `example` and `e2e`) by a person, as third-party code.
import { spawnSync } from "node:child_process";
import { copyFileSync } from "node:fs";
import { join } from "node:path";
import { FIN, FIN_PLUGIN, ROOT, assertEqual, consoleCall, fin, log, socketCall } from "./lib.mjs";
import { finAsync } from "./auth-lib.mjs";
import { commandResultsDiff, findingsDiff } from "./fork-cases.mjs";
import { installFork } from "./fork-lib.mjs";
import { makeRegistry } from "./plugins-lib.mjs";
import { API, TITLE, stageExamples } from "./plugin-code-lib.mjs";
import { writeFixture } from "./fixture.mjs";
import { untag } from "./ids.mjs";

const need = (cond, what) => {
  if (!cond) throw new Error(what);
};

/** `fin-plugin test <dir> --profile command`: its exit status and JSON report (the failure's `details.report` when it failed). */
function commandProfile(dir) {
  const r = spawnSync(FIN_PLUGIN, ["test", dir, "--profile", "command"], { cwd: ROOT, encoding: "utf8", timeout: 180_000 });
  const text = (r.status === 0 ? r.stdout : r.stderr).trim();
  let json;
  try {
    json = JSON.parse(text);
  } catch {}
  log(`fin-plugin test ${dir} --profile command (exit ${r.status}) → ${text.slice(0, 160)}`);
  return { status: r.status, report: r.status === 0 ? json : json?.details?.report };
}

/** The original published to a registry of publisher `example`, planned, installed (third-party code accepted) and enabled by a person. */
async function installOriginal({ server, work, examples }) {
  const dir = join(work, "registry-examples");
  const registry = makeRegistry(work, "examples", dir, ["example"]);
  for (const p of examples) registry.publishDir(p.src, p.id);
  await consoleCall(server, "registry.add", { cfg: { id: "examples", path: dir }, root: { kind: "sha256", sha256: registry.rootSha256 } });
  const refreshed = (await socketCall(server, "registry.refresh", { id: "examples" }, "console")).results.map((r) => r.kind);
  assertEqual(refreshed, ["refreshed"], "the refresh of the examples' registry");
  for (const p of examples) {
    const plan = await socketCall(server, "plugin.plan", { id: p.id }, "console");
    assertEqual(plan.warnings.map((w) => w.code).includes("thirdPartyCode"), true, `${p.id}'s plan warns thirdPartyCode`);
    const done = await consoleCall(server, "plugin.install", { planId: plan.planId, digest: plan.digest, accept: { thirdPartyCode: true } });
    assertEqual([done.installed.kind, done.installed.enabled], ["code", false], `${p.id} installed switched off`);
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
 * Runs the leg: stages and installs the examples and their forks, compares the profiles' findings,
 * then runs each command on two copies of one project (the originals on `a`, the forks on `b`)
 * and compares answers and commits. `origin` is the loopback server `fetch-title` reaches.
 */
export async function examplesLeg({ server, sd, tmp, work }) {
  const staged = await stageExamples(work);
  const examples = [staged.ts, staged.rust];
  await installOriginal({ server, work, examples });
  const forks = [];
  for (const p of examples) {
    const to = `@e2e/${p.id.split("/")[1]}`;
    const made = await installFork({ server, work, src: p.src, from: p.id, to });
    need(made.plan.warnings.some((w) => w.code === "thirdPartyCode"), `${to}'s plan warns thirdPartyCode: ${JSON.stringify(made.plan.warnings)}`);
    assertEqual([made.installed.installed.kind, made.installed.installed.enabled], ["code", false], `${to} installed switched off`);
    assertEqual(made.enabled.installed.state, "active", `${to} enabled`);
    log(`fork ${to} rewrote ${made.changed.join(", ")}`);
    forks.push({ id: to, from: p.id, src: made.fork });
  }

  // `fin-plugin test --profile command`: the same findings, and no finding at all on the original.
  for (const [i, p] of examples.entries()) {
    const [orig, fork] = [commandProfile(p.src), commandProfile(forks[i].src)];
    need(orig.report !== undefined && fork.report !== undefined, `${p.id}: a profile run gave no report`);
    assertEqual(orig.report.findings, [], `${p.id}'s own command-profile findings`);
    assertEqual(findingsDiff(orig.report, fork.report, { from: p.id, to: forks[i].id }), [], `${forks[i].id}'s command profile against ${p.id}'s`);
    assertEqual([orig.status, fork.status], [0, 0], `${p.id} and its fork pass the command profile`);
  }

  // The commands, on two copies of one project: the originals on A, the forks on B.
  const clip = join(tmp, "fixture.mp4");
  await writeFixture(clip, 6);
  const [a, b] = [await film(sd, tmp, "FilmA", clip), await film(sd, tmp, "FilmB", clip)];
  const [ts, rust] = examples.map((p, i) => ({ from: p.id, to: forks[i].id }));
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
  return { forks: forks.map((x) => x.id), examples: examples.map((p) => p.id) };
}
