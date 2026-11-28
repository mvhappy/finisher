// The run driver (plan 7H Task 7) against a real `finisherd` with a real `control.db`: the fake
// harness and the local preset against the loopback fake model server, on tiny synthetic tasks
// (`drive.fixtures.ts`). No test leaves loopback.
import { copyFileSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, symlinkSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import { basename, join, sep } from "node:path";
import { pathToFileURL } from "node:url";
import { afterAll, describe, expect, it } from "vitest";
import { readAttempts } from "./attempts.ts";
import { main } from "./cli.ts";
import { CAPTION, FIN, FIN_EVAL, FORMAT, BAD_SETUP, NEEDS_FIXTURE, REPO, loaded, makeRoot, sessionCount } from "./drive.fixtures.ts";
import { type DriveOptions, drive, EVAL_TAG_SUPPORTED, type Harness } from "./drive.ts";
import type { EvalTask } from "./generated/eval-types.ts";
import { type FakeScriptJson, fakeHarness, finCallSteps } from "./harness/fake.ts";
import { localHarness } from "./harness/local.ts";
import { readResults } from "./results.ts";
import { EVAL_SERVER_ENV, consoleCall, runDirOf, startServer, stopServer } from "./server.ts";
import { runFin } from "./setup.ts";
import { catalogFiles, fontPath, readCatalog } from "../../../scripts/fixture-fonts.mjs";

const roots: string[] = [];
afterAll(() => {
  for (const r of roots) {
    // A server a failed (timed-out) run left: it outlives its runner by design. Stop it by its pid.
    for (const f of findServerFiles(r)) {
      try {
        process.kill((JSON.parse(readFileSync(f, "utf8")) as { pid: number }).pid, "SIGKILL");
      } catch {
        // gone
      }
    }
    rmSync(r, { recursive: true, force: true });
  }
});

function findServerFiles(dir: string): string[] {
  if (!existsSync(dir)) return [];
  return readdirSync(dir, { recursive: true, encoding: "utf8" })
    .filter((p) => p.endsWith(`server${sep}server.json`))
    .map((p) => join(dir, p));
}

let n = 0;
/** A run of `tasks` on `harnesses` in a checkout of its own; answers the run folder and its results. */
async function runOf(tasks: readonly EvalTask[], harnesses: readonly Harness[], extra: Partial<DriveOptions> = {}, prep?: (cache: string) => void) {
  const { root, cache, tasksDir } = makeRoot(tasks);
  roots.push(root);
  prep?.(cache);
  const runId = `t${++n}`;
  const runDir = runDirOf(root, "2026-11-19", runId);
  const lines: string[] = [];
  const r = await drive({ root, runId, runDir, tasks: loaded(tasksDir, tasks), harnesses, fin: FIN, finEval: FIN_EVAL, env: { FIN_MEDIA_FIXTURES: cache }, log: (l) => lines.push(l), ...extra });
  return { root, runDir, results: r.results, lines };
}

const json = (file: string) => JSON.parse(readFileSync(file, "utf8")) as Record<string, unknown>;
const keyDir = (runDir: string, key: string) => join(runDir, "keys", key.replaceAll(":", "-"));

interface ModelServer {
  baseUrl: string;
  close(): Promise<void>;
}

describe("a run on the fake harness and the local preset", () => {
  it("oracle_run_passes: both variants pass, alternating per task, with setup.json's labels and txIds", async () => {
    const { startModelServer } = (await import(pathToFileURL(join(REPO, "scripts/e2e/agent-model.mjs")).href)) as { startModelServer(o: unknown): Promise<ModelServer> };
    // The model answers with the task's oracle, a `fin` call per tool message, then text.
    const models = await startModelServer({
      model: "eval-model",
      respond: ({ prompt, toolMessages }: { prompt: string; toolMessages: number }) => {
        const steps = prompt.includes(FORMAT.brief) ? FORMAT.oracle : [];
        return toolMessages < steps.length ? { tool: "fin", args: { argv: steps[toolMessages] } } : { text: "Done." };
      },
    });
    try {
      const second: EvalTask = { ...FORMAT, id: "tiny-format-two" };
      const { runDir, results } = await runOf([FORMAT, second], [fakeHarness(), localHarness({ endpoint: models.baseUrl, model: "eval-model" })]);
      expect(results.map((r) => [r.key, r.variant, r.score.status, r.score.success])).toEqual([
        ["fake:tiny-format:1", "fake:oracle", "ok", true],
        ["local:tiny-format:1", "builtin:eval-model", "ok", true],
        ["fake:tiny-format-two:1", "fake:oracle", "ok", true],
        ["local:tiny-format-two:1", "builtin:eval-model", "ok", true],
      ]);
      expect(results[1]!.record?.session).toMatchObject({ harness: "builtin", provider: "local" });
      expect(results[0]!.score.process.toolCalls).toBe(1);
      const setup = json(join(keyDir(runDir, "fake:tiny-format:1"), "setup.json")) as { labels: Record<string, string>; txIds: string[] };
      expect(setup.txIds).toHaveLength(1);
      expect(setup.labels).toEqual({ base: setup.txIds[0] });
      // The fake opened one session per key: one boot foresaw both.
      expect(sessionCount(runDir)).toBe(4);
      expect(readAttempts(join(runDir, "attempts.jsonl")).map((l) => l.type)).toEqual(Array(4).fill(["project", "setup", "started", "scored"]).flat());
    } finally {
      await models.close();
    }
  }, 180_000);

  it("null_run_fails: the null solution fails the required check", async () => {
    const { results } = await runOf([FORMAT], [fakeHarness({ solution: "null" })]);
    expect(results).toHaveLength(1);
    const r = results[0]!;
    expect([r.key, r.variant, r.score.status, r.score.success]).toEqual(["fake-null:tiny-format:1", "fake:null", "ok", false]);
    expect(r.score.checks.find((c) => c.id === "format")).toMatchObject({ required: true, pass: false });
  }, 120_000);

  it("approval_card_is_denied_and_counted", async () => {
    const usage = { type: "usage", input: 10, output: 5, cacheRead: 0, cacheWrite: 0, reasoning: 0 };
    const asks: FakeScriptJson = {
      name: "asks",
      turns: [
        [
          // A shell command over the 1 MiB a command may hold without asking (`tool.oversized`): a card on every machine, confined or not.
          { emit: [usage, { type: "request", id: "r1", kind: "approval", tool: "Bash", input: { command: `echo ${"x".repeat(1_100_000)}` } }] },
          { awaitAnswer: "r1" },
          ...finCallSteps(FIN, FORMAT.oracle[0]!, "o1"),
        ],
      ],
    };
    const { results } = await runOf([FORMAT], [fakeHarness({ scripts: { [FORMAT.id]: asks } })]);
    const r = results[0]!;
    expect(r.score.status).toBe("ok");
    expect(r.record?.approvals).toEqual([{ kind: "provider", status: "answered", decision: "deny", by: "console" }]);
    expect(r.score.process.approvalsAsked).toBe(1);
  }, 120_000);

  it("setup_failure_is_infra_and_retried_once", async () => {
    const { runDir, results } = await runOf([BAD_SETUP], [fakeHarness()]);
    expect(results.map((r) => [r.key, r.score.status, r.score.process.stopReason])).toEqual([
      ["fake:tiny-bad-setup:1", "infra", "SETUP_FAILED"],
      ["fake:tiny-bad-setup:2", "infra", "SETUP_FAILED"],
    ]);
    expect(sessionCount(runDir)).toBe(0);
  }, 120_000);

  it("missing_fixture_is_skipped", async () => {
    const { runDir, results } = await runOf([NEEDS_FIXTURE, FORMAT], [fakeHarness()]);
    expect(results.map((r) => [r.key, r.score.status, r.reason])).toEqual([
      ["fake:tiny-fixture:1", "skipped", "fixture absent"],
      ["fake:tiny-format:1", "ok", undefined],
    ]);
    expect(results[0]!.record).toBeNull();
    expect(readAttempts(join(runDir, "attempts.jsonl")).filter((l) => l.key === "fake:tiny-fixture:1").map((l) => l.type)).toEqual(["scored"]);
  }, 120_000);

  it("layouts_unmeasured_without_fonts: every caption block is unmeasured and noOverflow fails closed", async () => {
    const { runDir, results } = await runOf([CAPTION], [fakeHarness()]);
    const r = results[0]!;
    expect([r.score.status, r.score.success]).toEqual(["ok", false]);
    const layouts = json(join(keyDir(runDir, "fake:tiny-caption:1"), "layouts.json")) as { blocks: Record<string, { layout: unknown; unmeasured?: { reason: string } }> };
    const blocks = Object.values(layouts.blocks);
    expect(blocks.length).toBeGreaterThan(0);
    // `eval.frame`'s own reason: the style's font is not in the eval server's cache.
    for (const b of blocks) expect(b).toEqual({ layout: null, unmeasured: { reason: "fontMissing", keys: [expect.any(String)] } });
    expect(r.score.checks.find((c) => c.id === "fits")).toMatchObject({ pass: false, reason: expect.stringMatching(/unmeasured/i) });
  }, 120_000);

  it("missing_font_is_skipped: a task font whose file is not in the fixture cache skips the task", async () => {
    const { results } = await runOf([{ ...CAPTION, fonts: ["inter"] }, FORMAT], [fakeHarness()]);
    expect(results.map((r) => [r.key, r.score.status, r.reason])).toEqual([
      ["fake:tiny-caption:1", "skipped", "font inter"],
      ["fake:tiny-format:1", "ok", undefined],
    ]);
  }, 120_000);

  // The real Inter file, from a fixture cache (`pnpm eval fixtures font inter`) or the fonts tests' warm cache.
  const inter = catalogFiles(readCatalog(), "inter")[0]!.sha256;
  const interFile = [process.env.FIN_MEDIA_FIXTURES && fontPath(process.env.FIN_MEDIA_FIXTURES, inter), process.env.FIN_FONT_CACHE && join(process.env.FIN_FONT_CACHE, inter)].find((p): p is string => !!p && existsSync(p));
  if (interFile === undefined) {
    if (process.env.FIN_REQUIRE_FONTS === "1") throw new Error("FIN_REQUIRE_FONTS=1: Inter is in neither FIN_MEDIA_FIXTURES/fonts nor FIN_FONT_CACHE");
    process.stderr.write("notice: skipping layouts_measured_with_task_fonts: Inter is in neither FIN_MEDIA_FIXTURES/fonts nor FIN_FONT_CACHE (pnpm eval fixtures font inter)\n");
  }
  it.runIf(interFile !== undefined)("layouts_measured_with_task_fonts: the task's fonts seeded into the server's cache, every block is measured and noOverflow passes", async () => {
    const seed = (cache: string) => {
      mkdirSync(join(cache, "fonts"), { recursive: true });
      copyFileSync(interFile!, fontPath(cache, inter));
    };
    const { runDir, results } = await runOf([{ ...CAPTION, fonts: ["inter"] }], [fakeHarness()], {}, seed);
    const r = results[0]!;
    const layouts = json(join(keyDir(runDir, "fake:tiny-caption:1"), "layouts.json")) as { blocks: Record<string, { layout: { overflow: boolean } | null }> };
    const blocks = Object.values(layouts.blocks);
    expect(blocks.length).toBeGreaterThan(0);
    for (const b of blocks) expect(b.layout).toMatchObject({ overflow: false });
    expect([r.score.status, r.score.success]).toEqual(["ok", true]);
  }, 120_000);

  it("a task naming t3_<tag> runs on the key's tag: setup, oracle, prompt and score from the resolved task", async () => {
    const tagged: EvalTask = {
      ...FORMAT,
      id: "tiny-tagged",
      catches: "a track renamed by its tagged id",
      brief: "Rename the track t3_<tag> to Voice.",
      setup: [["track", "add", "--kind", "audio"], ["track", "set", "t3_<tag>", "name", "Music"]],
      // Unresolved, `fin-eval` finds no track `t3_<tag>` and the check fails.
      checks: [{ id: "empty", required: true, pred: { type: "itemCount", kind: "clip", track: "t3_<tag>", op: "eq", n: 0 } }],
      oracle: [["track", "set", "t3_<tag>", "name", "Voice"]],
    };
    const { runDir, results } = await runOf([tagged, FORMAT], [fakeHarness()]);
    expect(results.map((r) => [r.task, r.score.status, r.score.success])).toEqual([
      ["tiny-tagged", "ok", true],
      ["tiny-format", "ok", true],
    ]);
    const dir = keyDir(runDir, "fake:tiny-tagged:1");
    const resolved = json(join(dir, "task.json")) as unknown as EvalTask;
    const tag = /^Rename the track t3_([a-z0-9]+) to Voice\.$/.exec(resolved.brief)![1]!;
    expect(JSON.stringify(resolved)).not.toContain("<tag>");
    expect(resolved.oracle).toEqual([["track", "set", `t3_${tag}`, "name", "Voice"]]);
    // The oracle renamed the key's t3 (the fake's script was booted again once its tag was known).
    const track = JSON.stringify(json(join(dir, "snapshot.json")));
    expect(track).toMatch(new RegExp(`"id":"t3_${tag}"[^}]*"name":"Voice"|"name":"Voice"[^}]*"id":"t3_${tag}"`));
    // A task without <tag> gets a copy as it is.
    expect(json(join(keyDir(runDir, "fake:tiny-format:1"), "task.json"))).toEqual(FORMAT);
  }, 180_000);

  it("every eval session is tagged: trigger eval and {runId, taskId, variant} on the server's own record (Task 6)", async () => {
    expect(EVAL_TAG_SUPPORTED).toBe(true);
    const second: EvalTask = { ...FORMAT, id: "tiny-format-two" };
    const { runDir, results } = await runOf([FORMAT, second], [fakeHarness()], { finBlake3: "0123456789abcdef" });
    expect(results.map((r) => [r.key, r.variant, r.score.status])).toEqual([
      ["fake:tiny-format:1", "fake:oracle+fin=0123456789ab", "ok"],
      ["fake:tiny-format-two:1", "fake:oracle+fin=0123456789ab", "ok"],
    ]);
    const db = new DatabaseSync(join(runDir, "server", "control.db"), { readOnly: true });
    try {
      const rows = db.prepare("SELECT title, trigger, eval FROM sessions ORDER BY title").all() as Array<{ title: string; trigger: string; eval: string }>;
      expect(rows.map((r) => [r.title, r.trigger, JSON.parse(r.eval)])).toEqual([
        ["eval tiny-format", "eval", { runId: basename(runDir), taskId: "tiny-format", variant: "fake:oracle+fin=0123456789ab" }],
        ["eval tiny-format-two", "eval", { runId: basename(runDir), taskId: "tiny-format-two", variant: "fake:oracle+fin=0123456789ab" }],
      ]);
    } finally {
      db.close();
    }
  }, 180_000);
});

describe("the run folder and the server", () => {
  it("run_folder_only_under_archive", async () => {
    const { root, cache, tasksDir } = makeRoot([FORMAT]);
    roots.push(root);
    const opts = (runDir: string): DriveOptions => ({ root, runId: "x", runDir, tasks: loaded(tasksDir, [FORMAT]), harnesses: [fakeHarness()], fin: FIN, finEval: FIN_EVAL, env: { FIN_MEDIA_FIXTURES: cache } });
    mkdirSync(join(root, "outside"));
    symlinkSync(join(root, "outside"), join(root, "archive", "link"), process.platform === "win32" ? "junction" : "dir");
    for (const dir of [join(root, "runs", "x"), join(root, "archive", "..", "runs", "x"), join(root, "archive", "link", "x"), join(root, "archive"), root]) {
      await expect(drive(opts(dir)), dir).rejects.toMatchObject({ code: "EVAL_RUN_DIR" });
    }
    expect(existsSync(join(root, "runs"))).toBe(false);
    expect(existsSync(join(root, "outside", "x"))).toBe(false);
    const errs: string[] = [];
    const code = await main(["run", "--cli", "fake", "--root", root, "--tasks", tasksDir, "--run-id", "../x"], { log: () => {}, error: (s) => errs.push(s) });
    expect(code).toBe(2);
    expect(errs.join("\n")).toContain("not a plain name");
  });

  it("training_and_diagnostics_off: the server's settings, its environment and its answers", async () => {
    const { root } = makeRoot([]);
    roots.push(root);
    const dataDir = join(runDirOf(root, "2026-11-19", "srv"), "server");
    const server = await startServer({ dataDir, settings: { finPath: FIN }, env: {} });
    try {
      expect(json(join(dataDir, "settings.json"))).toMatchObject({ privacy: { diagnostics: "off", training: "off" }, fonts: { autoFetch: false }, agents: { finPath: FIN, claudeCode: { enabled: false }, codex: { enabled: false } } });
      expect(EVAL_SERVER_ENV).toMatchObject({ FIN_DIAGNOSTICS: "off", FIN_TRAINING: "off", FIN_FONTS_OFFLINE: "1" });
      expect(JSON.parse(readFileSync(join(dataDir, "finisherd.json"), "utf8")).diagnostics).toEqual({ enabled: false });
      const shown = runFin(FIN, server, root, ["diagnostics", "show"]);
      expect(shown.status, shown.stderr).toBe(0);
      expect(JSON.stringify((shown.json as { consent?: unknown }).consent)).not.toMatch(/"(diagnostics|training)":"on"/);
      const providers = await consoleCall<{ openrouter: { keySet: boolean } }>(server, "agent.providers", {}, false);
      expect(providers.openrouter.keySet).toBe(false);
    } finally {
      await stopServer(server);
    }
  }, 120_000);

  it("fin_build_variant_recorded: --fin runs the candidate and records its BLAKE3", async () => {
    const { root, cache, tasksDir } = makeRoot([FORMAT]);
    roots.push(root);
    // Windows runs only a file named `.exe` as a program.
    const name = process.platform === "win32" ? "fin-candidate.exe" : "fin-candidate";
    const candidate = join(root, name);
    copyFileSync(FIN, candidate);
    const prev = process.env.FIN_MEDIA_FIXTURES;
    process.env.FIN_MEDIA_FIXTURES = cache;
    const errs: string[] = [];
    let code: number;
    try {
      code = await main(["run", "--cli", "fake", "--fin", candidate, "--root", root, "--tasks", tasksDir, "--run-id", "fb", "--yes"], { log: () => {}, error: (s) => errs.push(s) });
    } finally {
      if (prev === undefined) delete process.env.FIN_MEDIA_FIXTURES;
      else process.env.FIN_MEDIA_FIXTURES = prev;
    }
    expect(code, errs.join("\n")).toBe(0);
    const { blake3Hex } = (await import(pathToFileURL(join(REPO, "packages/fin-node/index.js")).href)) as { blake3Hex(d: Uint8Array): string };
    const hash = blake3Hex(readFileSync(candidate));
    const runDir = runDirOf(root, new Intl.DateTimeFormat("en-CA", { timeZone: "Europe/Berlin" }).format(new Date()), "fb");
    expect(json(join(runDir, "run.json")).fin).toEqual({ path: name, blake3: hash }); // relative to the checkout
    expect((json(join(runDir, "server", "settings.json")).agents as { finPath: string }).finPath).toBe(candidate);
    const results = readResults(join(runDir, "runs.jsonl"));
    expect(results.map((r) => [r.variant, r.score.success])).toEqual([[`fake:oracle+fin=${hash.slice(0, 12)}`, true]]);
  }, 120_000);
});
