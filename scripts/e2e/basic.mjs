// The "basic" scenario: fin -> finisherd -> WebSocket subscriber sees every committed rev.
import { join } from "node:path";
import { writeFixture } from "./fixture.mjs";
import { tagOf, tagged } from "./ids.mjs";
import { assertEqual, connectWs, fin, live, log, removeTmp, scenarioTmp, startServer, stopServer, waitFor } from "./lib.mjs";

/**
 * Checks that `seen` (the subscriber's revs, in arrival order) is exactly `committed`
 * (the revs `fin` reported, in commit order). Returns an error message or `undefined`.
 */
export function checkRevs(seen, committed) {
  const want = [...committed].sort((a, b) => a - b);
  for (let i = 1; i < want.length; i++) {
    if (want[i] !== want[i - 1] + 1) return `fin's revs are not contiguous: ${JSON.stringify(committed)}`;
  }
  if (JSON.stringify(seen) !== JSON.stringify(want)) {
    return `subscriber saw revs ${JSON.stringify(seen)}, expected ${JSON.stringify(want)} in order`;
  }
  return undefined;
}

export const SCENARIO = { order: 10 };

export async function run() {
  const started = Date.now();

  // realpath: macOS tmp is a symlink (/var → /private/var), and fin echoes resolved paths.
  const tmp = scenarioTmp("finisher-e2e-");
  live.tmp = tmp;
  const serverData = join(tmp, "server-data");
  let server;
  let ws;
  try {
    server = await startServer(serverData);
    const project = join(tmp, "мій фільм");
    const created = fin(serverData, tmp, ["project", "create", project, "--name", "E2E"]);
    const projectId = created.project.projectId;
    assertEqual(created.project.rev, 0, "new project rev");

    ws = await connectWs(server);
    const seen = [];
    // With the generation it read rev 0 at: a rewind or rebuild in between ends the stream.
    const { generation } = await ws.call("snapshot.get", { projectId, branch: "main" });
    const sub = ws.subscribe({ projectId, branch: "main", fromRev: 0, generation }, (tx) => seen.push(tx));
    let subExit;
    sub.done.then((exit) => (subExit = exit));

    await writeFixture(join(project, "кліп 1.mp4"));
    // Ids carry the device tag (spec 4 §4.9.1): learn it from the asset add, then name the rest.
    const added = fin(serverData, project, ["asset", "add", "кліп 1.mp4"]);
    const id = tagged(tagOf(added));
    const writes = [
      ["clip", "insert", "--track", "t1", "--at", "0", "--asset", id("a1"), "--dur", "4s"],
      ["clip", "insert", "--track", "t1", "--at", "end", "--asset", id("a1"), "--in", "4s", "--dur", "3s"],
      ["clip", "trim", id("c1"), "--end", "-1s"],
      ["clip", "delete", id("c1")],
    ];
    const committed = [added, ...writes.map((args) => fin(serverData, project, args))];
    const view = fin(serverData, project, ["view"]);
    assertEqual(
      view.lines,
      [
        '== tl1 "Timeline 1" 1080x1920 30fps 00:03.0  V1=t1 A1=t2',
        // Each insert also placed its linked audio clip (plan 4C Decision 21); the trim and the
        // delete of c1 acted on its link group (c1 + c2).
        `00:00.0–00:03.0  V1  ${id("c3")} clip ${id("a1")} [4.0s+3.0s]  ⟷ ${id("lk2")}`,
        `00:00.0–00:03.0  A1  ${id("c4")} clip ${id("a1")} [4.0s+3.0s]  ⟷ ${id("lk2")}`,
      ],
      "fin view lines",
    );

    const revs = committed.map((w) => w.rev);
    await waitFor(
      `${revs.length} revs on the subscriber`,
      () => {
        if (subExit) throw new Error(`subscription ended early: ${JSON.stringify(subExit)}`);
        return seen.length >= revs.length;
      },
      15_000,
      () => ` (saw ${JSON.stringify(seen.map((t) => t.rev))})`,
    );
    // Anything duplicated or late would arrive within a short grace period.
    await new Promise((r) => setTimeout(r, 300));
    const problem = checkRevs(
      seen.map((t) => t.rev),
      revs,
    );
    if (problem) throw new Error(problem);
    assertEqual(
      seen.map((t) => t.tx.txId),
      committed.map((w) => w.txId),
      "subscriber txIds",
    );

    const snapshot = await ws.call("snapshot.get", { projectId, branch: "main" });
    assertEqual(snapshot.rev, seen.at(-1).rev, "snapshot.get rev vs last CommittedTx.rev");

    ws.interrupt(sub.id);
    await sub.done;
    log(`subscriber saw revs ${JSON.stringify(seen.map((t) => t.rev))}; snapshot.get rev ${snapshot.rev}`);
    log(`PASS in ${((Date.now() - started) / 1000).toFixed(1)}s`);
  } finally {
    ws?.close();
    if (server) await stopServer(server);
    removeTmp(tmp);
  }
}

