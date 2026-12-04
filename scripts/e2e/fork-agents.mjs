// The agents leg of the fork scenario (P0 Task 11; fc §2.4 gate 1): `@finisher/agents` copied to
// `@e2e/agents` behaves as the bundled pack does, so no role, saved prompt or skill topic depends
// on who published its pack. The fork is addressed by its qualified id; the comparison is of
// behaviour, never provenance (`fork-cases.mjs`). Over one project:
//   - `fin-plugin test --profile content` passes on `@e2e/agents` with no findings (and refuses
//     the bundled tree's reserved publisher, a §2.3 `publisherScopes` difference);
//   - `fin guide` lists every skill under both packs with equal titles and summaries, each topic's
//     body is non-empty and equal across packs for the requested slug, and a bare slug still
//     reaches `@finisher/agents` alone (§4.4 step 5);
//   - `agent.savedPrompt.list` serves `make-shorts` equally from either pack (template, parameters
//     and metadata; `packSource` asserted separately);
//   - with `fin-agent-fakes` (`fake-claude`), a session `--role @e2e/agents:editor` and one
//     `--role @finisher/agents:editor` each list their own pack's skills in `# Skill topics`,
//     hash to the same system prompt SHA-256 once those verified skill IDs are normalized, and
//     receive identical non-empty `--tools` and `--disallowedTools` lists. Not on Windows
//     (`editorSessionsSkip`), where the leg's other checks still run.
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { ROOT, assertEqual, consoleCall, fin, log, socketCall } from "./lib.mjs";
import { waitSession } from "./agent-lib.mjs";
import { consoleCli } from "./auth-lib.mjs";
import { agentLaunchDiff, agentSessionDiff, guideListEntryDiff, guideTopicDiff, savedPromptDiff } from "./fork-cases.mjs";
import { installFork, runProfile } from "./fork-lib.mjs";

export const BUNDLED = "@finisher/agents";
export const FORK = "@e2e/agents";
export const FAKE_ACCOUNT = "fork-agents@example.invalid";
export const EDITOR_PROMPT = "check the timeline";
const PACK_DIR = join(ROOT, "resources", "plugins", "bundled", "agents");

/** Minimal `fake-claude` script: one signed-in turn with no tool calls, so the session reaches `idle`. */
export const FAKE_CLAUDE_SCRIPT = {
  init: { apiKeySource: "/login managed key" },
  steps: [{ expect: "user", cumulativeUsage: { inputTokens: 10, outputTokens: 5 } }],
};

/**
 * Why the editor sessions (the only part of the leg that runs `fake-claude`) are skipped on
 * `platform`, or `undefined` where they run. Windows: no fake-claude session has run there (the
 * claude scenario and finisherd's Claude Code session suites skip it, and a session there needs Git
 * Bash besides), so the fork leg would be the first to depend on it.
 */
export const editorSessionsSkip = (platform = process.platform) =>
  platform === "win32" ? "SKIP fork agents sessions: fake-claude sessions are not run on Windows (as in the claude scenario); the profile, guide and saved-prompt checks ran" : undefined;

const need = (cond, what) => {
  if (!cond) throw new Error(what);
};
const sha256Text = (text) => createHash("sha256").update(text, "utf8").digest("hex");

/** The roles, prompts and skills declared by the pack's manifest, as local names. */
export function packDefinitions(dir = PACK_DIR) {
  const m = JSON.parse(readFileSync(join(dir, "finisher-plugin.json"), "utf8"));
  return {
    roles: (m.contributes.roles ?? []).map((p) => p.replace(/^roles\//, "").replace(/\.json$/, "")),
    prompts: (m.contributes.prompts ?? []).map((p) => p.replace(/^prompts\//, "").replace(/\.json$/, "")),
    skills: (m.contributes.skills ?? []).map((p) => p.replace(/^skills\//, "").replace(/\.md$/, "")),
  };
}

/**
 * Forks `@finisher/agents` to `@e2e/agents`, runs `--profile content`, installs and enables the
 * fork, compares every `fin guide` list entry and topic plus `make-shorts`, and starts one
 * `fake-claude` session per pack (`--role <pack>:editor`) to compare the system prompt and tools.
 * Without `fakeClaude` (where `editorSessionsSkip` names a reason) the sessions are skipped.
 */
export async function agentsLeg({ server, sd, work, project, fakeClaude }) {
  const made = await installFork({ server, work, src: PACK_DIR, from: BUNDLED, to: FORK });
  log(`fork rewrote ${made.changed.join(", ")}`);
  assertEqual((made.plan.warnings ?? []).map((w) => w.code), [], "the agents fork's plan warns of nothing");
  assertEqual([made.installed.installed.kind, made.enabled.installed.state], ["content", "active"], "the agents fork installed and enabled");
  const rows = (await socketCall(server, "plugin.list", {}, "console")).plugins;
  assertEqual([rows.find((p) => p.id === BUNDLED)?.source, rows.find((p) => p.id === FORK)?.source], ["bundled", "registry"], "the agents rows' sources");

  const defs = packDefinitions();
  const totalDefs = defs.roles.length + defs.prompts.length + defs.skills.length;
  const profile = runProfile(made.fork, "content");
  need(profile.report !== undefined, `${FORK}: content profile gave no report`);
  assertEqual([profile.status, profile.report.ok, profile.report.profile, profile.report.findings], [0, true, "content", []], `${FORK} passes the content profile`);
  assertEqual(profile.report.content.length, totalDefs, `${FORK} content profile checked every role, prompt and skill`);
  // Expected difference: `fin-plugin test --profile content` refuses the bundled tree's reserved publisher.
  const bundledProfile = runProfile(PACK_DIR, "content");
  need(bundledProfile.status !== 0 && (bundledProfile.report?.findings ?? []).some((f) => f.details?.reason === "reservedPublisher"), `content profile refuses ${BUNDLED}'s reserved publisher: ${JSON.stringify(bundledProfile)}`);

  const ids = { from: BUNDLED, to: FORK };
  // `fin guide` list entries (title + summary) and full topic replies equal across all 20 skills;
  // bare slug still reaches `@finisher/agents`.
  const listed = fin(sd, project.dir, ["guide"]).topics;
  need(defs.skills.length > 0, "the agents pack declares no skills");
  for (const slug of defs.skills) {
    const origEntry = listed.find((t) => t.slug === `${BUNDLED}:${slug}`);
    const forkEntry = listed.find((t) => t.slug === `${FORK}:${slug}`);
    need(origEntry !== undefined && forkEntry !== undefined, `fin guide list missing ${slug} from ${BUNDLED} or ${FORK}`);
    assertEqual(guideListEntryDiff(origEntry, forkEntry, { ...ids, slug }), [], `fin guide list ${slug}: ${FORK} against ${BUNDLED}`);
    const origTopic = fin(sd, project.dir, ["guide", `${BUNDLED}:${slug}`]).topic;
    const forkTopic = fin(sd, project.dir, ["guide", `${FORK}:${slug}`]).topic;
    assertEqual(guideTopicDiff(origTopic, forkTopic, { ...ids, slug }), [], `fin guide ${slug}: ${FORK} against ${BUNDLED}`);
  }
  assertEqual(fin(sd, project.dir, ["guide", "timeline-basics"]).topic.slug, `${BUNDLED}:timeline-basics`, "bare fin guide slug reaches the bundled pack alone");

  // Saved prompt parity (`make-shorts` required so an empty manifest never skips it).
  need(defs.prompts.includes("make-shorts"), `${BUNDLED} manifest must declare make-shorts`);
  const listedPrompts = (await socketCall(server, "agent.savedPrompt.list", { projectId: project.projectId }, "console")).prompts;
  for (const name of defs.prompts) {
    const origPrompt = listedPrompts.find((p) => p.id === `${BUNDLED}:${name}`);
    const forkPrompt = listedPrompts.find((p) => p.id === `${FORK}:${name}`);
    need(origPrompt !== undefined && forkPrompt !== undefined, `agent.savedPrompt.list missing ${name} from ${BUNDLED} or ${FORK}`);
    const declaredParams = (JSON.parse(readFileSync(join(PACK_DIR, "prompts", `${name}.json`), "utf8")).params ?? []).map((p) => p.name);
    need(declaredParams.length > 0, `${BUNDLED}:${name} declares no params`);
    assertEqual([origPrompt.packSource, forkPrompt.packSource], ["bundled", "registry"], `the ${name} saved prompt's packSource`);
    assertEqual(savedPromptDiff(origPrompt, forkPrompt, { ...ids, name, requireParameters: true, paramNames: declaredParams }), [], `agent.savedPrompt.list ${name}: ${FORK} against ${BUNDLED}`);
  }

  if (fakeClaude === undefined) {
    log(editorSessionsSkip() ?? "SKIP fork agents sessions: no fake-claude installed");
    log(`agents fork: ${defs.skills.length} guide topics and ${defs.prompts.length} saved prompts equal`);
    return;
  }
  // Sessions with `fin-agent-fakes` (`fake-claude`): each names its own pack's skills in `# Skill
  // topics`, hashes to the same system prompt SHA-256 after normalizing those verified IDs, and
  // gets identical non-empty `--tools` and `--disallowedTools`.
  const rawEditorSkills = JSON.parse(readFileSync(join(PACK_DIR, "roles", "editor.json"), "utf8")).prompt?.skills ?? [];
  need(rawEditorSkills.length > 0 && rawEditorSkills.every((s) => s.startsWith(`${BUNDLED}:`)), `${BUNDLED}:editor must qualify its own prompt.skills: ${JSON.stringify(rawEditorSkills)}`);
  const editorSkills = rawEditorSkills.map((s) => s.slice(BUNDLED.length + 1));
  const runEditor = async (pack) => {
    const started = consoleCli(sd, ["agent", "start", "--project", project.dir, "--harness", "claudeCode", "--role", `${pack}:editor`, "--mode", "draft", "--prompt", EDITOR_PROMPT, "--json"]);
    assertEqual(started.status, 0, `agent start --role ${pack}:editor (${started.stderr})`);
    const sessionId = JSON.parse(started.stdout).sessionInfo.id;
    const done = await waitSession(server, sessionId, ["idle", "interrupted", "ended"]);
    assertEqual(done.status, "idle", `${pack}:editor session ${sessionId} reached idle`);
    const records = fakeClaude.records(sd, sessionId);
    assertEqual(records.length, 1, `fake-claude process count for ${pack}:editor (${sessionId})`);
    const flags = records[0].flags ?? {};
    const promptFile = flags["--append-system-prompt-file"];
    need(typeof promptFile === "string" && promptFile.length > 0, `${pack}:editor launch missing --append-system-prompt-file`);
    const systemPrompt = readFileSync(promptFile, "utf8");
    need(systemPrompt.includes("You are Finisher's editor"), `${pack}:editor system prompt missing role text`);
    const tools = (flags["--tools"] ?? "").split(",").filter(Boolean);
    const disallowedTools = (flags["--disallowedTools"] ?? "").split(",").filter(Boolean);
    await consoleCall(server, "agent.session.end", { sessionId });
    return { session: done, launch: { systemPrompt, tools, disallowedTools } };
  };
  const [orig, fork] = [await runEditor(BUNDLED), await runEditor(FORK)];
  assertEqual(agentSessionDiff(orig.session, fork.session, ids), [], `agent.session.start editor: ${FORK} against ${BUNDLED}`);
  assertEqual(agentLaunchDiff(orig.launch, fork.launch, { ...ids, skills: editorSkills }), [], `fake-claude launch for editor: ${FORK} against ${BUNDLED}`);
  log(`agents fork: ${defs.skills.length} guide topics equal; editor system prompt ${sha256Text(orig.launch.systemPrompt).slice(0, 12)}…, ${orig.launch.tools.length} tools and ${orig.launch.disallowedTools.length} disallowed tools equal`);
}
