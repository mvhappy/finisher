// The template commit gate through a whole server in this process (6D Task 24 review, S2):
// `main.ts`'s `serve` wires `media.commitGate` into the registry, so a client's `tx.commit` of an
// `asset.add lottieTemplate` whose file was never probed here runs `media.templateCheck` in a real
// test-hooks media worker before anything commits. The crash marker makes that worker abort:
// `TEMPLATE_INVALID {reason: crashed}`, exit 3, and the project stays at rev 0.
import { mkdirSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { probe as fileProbe } from "@finisher/fin-node";
import { afterEach, beforeEach, expect, test } from "vitest";
import { exitCodeOf } from "../src/console/exit-codes.ts";
import { AgentServer } from "./support/agent-server.ts";
import { lottieTemplate, writeDotLottie } from "./support/dotlottie.ts";
import { commit, ok, tx } from "./support/ndjson-client.ts";

let dir: string;
let server: AgentServer;

beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "template-gate-server-"));
  const serverData = join(dir, "server-data");
  mkdirSync(serverData, { recursive: true, mode: 0o700 });
  server = new AgentServer(serverData);
});

afterEach(async () => {
  await server.stop();
  rmSync(dir, { recursive: true, force: true });
});

test("server_gates_tx_commit: an unprobed crashing template is TEMPLATE_INVALID, exit 3, rev 0", async () => {
  await server.start();
  const local = await server.local();
  const projectDir = join(dir, "P");
  const projectId = ok<{ projectId: string }>(await local.call("project.create", { dir: projectDir, name: "P", rate: "30" })).projectId;
  const path = join(projectDir, "crash.lottie");
  writeDotLottie(path, lottieTemplate("fin-test:templateCheck:crash"));
  // Probed here, in the test's process: the server has no verdict for it.
  const probed = JSON.parse(await fileProbe(path)) as { fingerprint: string; duration: unknown; lottie: unknown };
  const op = { op: "asset.add", id: "$t", kind: "lottieTemplate", location: { root: { kind: "project" }, path: "crash.lottie" }, fingerprint: probed.fingerprint, duration: probed.duration, lottie: probed.lottie };
  const exit = await commit(local, projectId, tx("01T00000000000000000000001", 0, [op]));
  if (exit.ok) throw new Error(`committed: ${JSON.stringify(exit)}`);
  const { error } = exit;
  expect(error.code, JSON.stringify(exit)).toBe("TEMPLATE_INVALID");
  expect(error.details).toMatchObject({ reason: "crashed", asset: "$t" });
  expect(exitCodeOf(error.code)).toBe(3);
  const snap = ok<{ rev: number }>(await local.call("snapshot.get", { projectId, branch: "main" }));
  expect(snap.rev).toBe(0);
}, 120_000);
