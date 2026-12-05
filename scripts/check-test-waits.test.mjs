import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { CLIENT_ROOTS, countWaits, testLanguage } from "./check-test-waits.mjs";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";


test("a sleep, a deadline, an elapsed budget and vi.waitFor count in a TS test", () => {
  const text = [
    "await new Promise((r) => setTimeout(r, 20));",
    "await sleep(1_500);",
    "const end = Date.now() + 5_000;",
    "expect(performance.now() - t0).toBeLessThan(50);",
    "await vi.waitFor(() => expect(x).toBe(1));",
    "setTimeout(() => done(), 10);", // a callback timer, not a sleep
  ].join("\n");
  assert.equal(countWaits(text, "ts"), 5);
});

test("thread::sleep, an Instant deadline and elapsed() count in a Rust test", () => {
  const text = ["std::thread::sleep(Duration::from_millis(20));", "let end = Instant::now() + WAIT;", "assert!(t.elapsed() < Duration::from_secs(2));"].join("\n");
  assert.equal(countWaits(text, "rs"), 3);
});

test("comments and a marked wall-clock wait do not count", () => {
  const text = [
    "// await sleep(20) would race here",
    " * Date.now() + 5 in a doc comment",
    "await sleep(2_000); // wall-clock: the stall this test provokes",
    "// wall-clock: the timer under test",
    "const end = Date.now() + 100;",
  ].join("\n");
  assert.equal(countWaits(text, "ts"), 0);
});

test("only test files are read", () => {
  assert.equal(testLanguage("apps/finisherd/test/support/jobs.ts"), "ts");
  assert.equal(testLanguage("packages/preview/src/player.test.ts"), "ts");
  assert.equal(testLanguage("scripts/gates.test.mjs"), "ts");
  assert.equal(testLanguage("crates/fin-jobs/tests/support/mod.rs"), "rs");
  assert.equal(testLanguage("crates/fin-jobs/src/host.rs"), undefined);
  assert.equal(testLanguage("apps/finisherd/src/jobs/engine.ts"), undefined);
  assert.equal(testLanguage("apps/finisherd/test/support/hang-guard.ts"), undefined);
});

// A git checkout whose first commit holds `before`; `after` is then written to its working tree.
function repo(before, after = {}) {
  const root = fixtureRoot(before);
  const git = (...a) => spawnSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...a], { cwd: root, encoding: "utf8" });
  git("init", "-q");
  git("add", "-A");
  git("commit", "-q", "-m", "base");
  const base = git("rev-parse", "HEAD").stdout.trim();
  for (const [path, text] of Object.entries(after)) {
    mkdirSync(dirname(join(root, path)), { recursive: true });
    writeFileSync(join(root, path), text);
  }
  return { root, base, git };
}
const env = (base) => ({ ...Object.fromEntries(Object.entries(process.env).filter(([k]) => !k.startsWith("FIN_GATE_"))), FIN_GATE_BASE: base });
const gateAt = (r) => runGate("./check-test-waits.mjs", ["--root", r.root], { env: env(r.base) });

test("a new wait in a test file fails, naming the file and its count before the change", () => {
  const r = repo({ "README.md": "x\n" }, { "apps/a/test/x.test.ts": "await sleep(20);\n" });
  const g = gateAt(r);
  assert.equal(g.code, 1);
  assert.match(g.out, /apps\/a\/test\/x\.test\.ts: 1 wall-clock waits, 0 before this change/);
  assert.match(g.out, /wall-clock: <why>/);
});

test("a changed file may keep or lower its waits, not raise them; product files are not read", () => {
  const before = { "apps/a/test/x.test.ts": "await sleep(1);\nawait sleep(2);\n", "crates/c/tests/t.rs": "thread::sleep(D);\nthread::sleep(D);\n" };
  assert.equal(gateAt(repo(before, { "apps/a/test/x.test.ts": "await sleep(1);\nawait sleep(3);\n", "crates/c/tests/t.rs": "thread::sleep(D);\n" })).code, 0);
  assert.equal(gateAt(repo(before, { "apps/a/src/y.ts": "await sleep(1);\nawait sleep(1);\n" })).code, 0);
  const g = gateAt(repo(before, { "crates/c/tests/t.rs": "thread::sleep(D);\nthread::sleep(D);\nthread::sleep(D);\n" }));
  assert.equal(g.code, 1);
  assert.match(g.out, /crates\/c\/tests\/t\.rs: 3 wall-clock waits, 2 before this change/);
  assert.doesNotMatch(g.out, /x\.test\.ts/);
});

test("waits the base already has never fail a change that does not add any", () => {
  // The target gained a wait after the branch point: it is in the base, so the branch's range has none.
  const r = repo({ "apps/a/test/x.test.ts": "await sleep(1);\n" });
  r.git("checkout", "-q", "-b", "target");
  writeFileSync(join(r.root, "apps/a/test/x.test.ts"), "await sleep(1);\nawait sleep(2);\n");
  r.git("commit", "-q", "-am", "target adds a wait");
  r.git("checkout", "-q", "-b", "branch", r.base);
  writeFileSync(join(r.root, "apps/a/test/y.test.ts"), "expect(1).toBe(1);\n");
  assert.equal(gateAt({ ...r, base: "target" }).code, 0, "the branch, not merged with the target");
  r.git("add", "-A");
  r.git("commit", "-q", "-m", "branch");
  const target = r.git("rev-parse", "target").stdout.trim();
  r.git("merge", "-q", "--no-edit", "target");
  assert.equal(gateAt({ ...r, base: target }).code, 0, "the merged tree, as land checks it");
});

test("a base that is not a commit fails with a reason", () => {
  const r = repo({ "README.md": "x\n" });
  const bad = runGate("./check-test-waits.mjs", ["--root", r.root], { env: env("no-such-ref") });
  assert.equal(bad.code, 1);
  assert.match(bad.out, /FIN_GATE_BASE=no-such-ref does not name a commit/);
});

test("waits added before the gate existed are not counted against a base older than the gate (#228)", () => {
  // An old base (no gate yet); a landing adds a wait; then the gate lands; then a change adds none.
  const r = repo({ "packages/a/test/x.test.ts": "it('x', () => {});\n" });
  writeFileSync(join(r.root, "packages/a/test/x.test.ts"), "await sleep(20);\n");
  r.git("commit", "-q", "-am", "a landing before the gate adds a wait");
  mkdirSync(join(r.root, "scripts"), { recursive: true });
  writeFileSync(join(r.root, "scripts/check-test-waits.mjs"), "// the gate\n");
  r.git("add", "-A");
  r.git("commit", "-q", "-m", "the gate lands");
  const old = gateAt(r);
  assert.equal(old.code, 0, old.out);
  // A wait added after the gate still fails against that old base.
  writeFileSync(join(r.root, "packages/a/test/x.test.ts"), "await sleep(20);\nawait sleep(30);\n");
  const now = gateAt(r);
  assert.equal(now.code, 1, now.out);
  assert.match(now.out, /x\.test\.ts: 2 wall-clock waits, 1 before this change/);
});

test("a .tsx test of the client and desktop packages is read; their product .tsx is not", () => {
  assert.equal(testLanguage("apps/client/src/Editor.test.tsx"), "tsx");
  assert.equal(testLanguage("packages/client-core/test/support/clock.tsx"), "tsx");
  assert.equal(testLanguage("apps/desktop/src/main/window.tsx"), undefined);
  const r = repo({ "apps/desktop/src/window.test.tsx": "expect(1).toBe(1);\n" }, {
    "apps/desktop/src/window.test.tsx": "await new Promise((r) => setTimeout(r, 20));\n",
    "apps/client/src/Editor.test.tsx": "await vi.waitFor(() => expect(screen.getByRole('button')).toBeDefined());\n",
    "packages/client-core/src/Session.tsx": "await sleep(20);\n",
  });
  const g = gateAt(r);
  assert.equal(g.code, 1);
  assert.match(g.out, /apps\/desktop\/src\/window\.test\.tsx: 1 wall-clock waits, 0 before this change/);
  assert.match(g.out, /apps\/client\/src\/Editor\.test\.tsx: 1 wall-clock waits, 0 before this change/);
  assert.doesNotMatch(g.out, /Session\.tsx/);
});

test("Testing Library's waitFor, findBy*, findAllBy* and waitForElementToBeRemoved count in a .tsx test; getBy* and queryBy* do not", () => {
  const text = [
    "await waitFor(() => expect(screen.getByRole('status')).toBeDefined());",
    "const save = await screen.findByRole('button', { name: 'Save' });",
    "const rows = await within(list).findAllByRole('row');",
    "await waitForElementToBeRemoved(() => screen.queryByText('Loading'));",
    "await vi.waitFor(() => expect(x).toBe(1));", // counted once, as vi's
    "expect(screen.queryByRole('alert')).toBeNull();",
    "const found = findByName(rows, 'a');", // the test's own helper, not one of Testing Library's queries
    "await sleep(20);",
  ].join("\n");
  assert.equal(countWaits(text, "tsx"), 6);
  // A `.ts` test's own `waitFor` helper is not Testing Library's.
  assert.equal(countWaits(text, "ts"), 2);
  assert.equal(countWaits("// wall-clock: the retry this test provokes\nawait screen.findByRole('alert');\n", "tsx"), 0);
});

test("every findBy* and findAllBy* query of Testing Library counts in a .tsx test; its getBy* and queryAllBy* twins do not", () => {
  for (const by of ["Role", "LabelText", "PlaceholderText", "Text", "DisplayValue", "AltText", "Title", "TestId"]) {
    assert.equal(countWaits(`const one = await screen.findBy${by}(x);`, "tsx"), 1, `findBy${by}`);
    assert.equal(countWaits(`const all = await within(list).findAllBy${by}(x);`, "tsx"), 1, `findAllBy${by}`);
    assert.equal(countWaits(`screen.getBy${by}(x); screen.queryAllBy${by}(x);`, "tsx"), 0, `getBy${by}`);
  }
});

test("a .ts helper under a client package's test/support is read as a component test's: its Testing Library waits count", () => {
  assert.equal(testLanguage("packages/ui/test/support/render.ts"), "tsx");
  assert.equal(testLanguage("apps/client/test/support/pages/editor.ts"), "tsx");
  // A server helper's own `waitFor` waits on an event, and a client `.ts` test has no page to query.
  assert.equal(testLanguage("apps/finisherd/test/support/jobs.ts"), "ts");
  assert.equal(testLanguage("packages/ui/src/lib/cn.test.ts"), "ts");
  const g = gateAt(repo({ "README.md": "x\n" }, {
    "packages/client-core/test/support/screen.ts": "export const ready = () => screen.findByRole('main');\nexport const settled = () => waitFor(() => screen.getByRole('main'));\n",
    "apps/finisherd/test/support/wait.ts": "await waitFor(w, 'exited');\n",
  }));
  assert.equal(g.code, 1);
  assert.match(g.out, /packages\/client-core\/test\/support\/screen\.ts: 2 wall-clock waits, 0 before this change/);
  assert.doesNotMatch(g.out, /wait\.ts/);
  assert.match(g.out, /docs\/engineering\/testing-client\.md/);
});

test("the client packages this gate knows are the client projects'", () => {
  const config = readFileSync(new URL("../client.vitest.config.ts", import.meta.url), "utf8");
  assert.deepEqual(CLIENT_ROOTS, JSON.parse(/export const CLIENT_ROOTS = (\[[^\]]*\]);/.exec(config)[1]));
});

test("a Testing Library wait added to a component test fails, and the hint names the client rule", () => {
  const before = { "packages/ui/src/components/Menu.test.tsx": "expect(screen.getByRole('menu')).toBeDefined();\n" };
  const g = gateAt(repo(before, {
    "packages/ui/src/components/Menu.test.tsx": "expect(await screen.findByRole('menu')).toBeDefined();\n",
    "apps/client/test/support/render.tsx": "await waitFor(() => screen.getByRole('main'));\n",
    "apps/finisherd/test/session.test.ts": "await waitFor(w, 'exited');\n",
  }));
  assert.equal(g.code, 1);
  assert.match(g.out, /packages\/ui\/src\/components\/Menu\.test\.tsx: 1 wall-clock waits, 0 before this change/);
  assert.match(g.out, /apps\/client\/test\/support\/render\.tsx: 1 wall-clock waits, 0 before this change/);
  assert.doesNotMatch(g.out, /session\.test\.ts/);
  assert.match(g.out, /docs\/engineering\/testing-client\.md/);
  // A change with no component test in it is not sent to the client rule.
  assert.doesNotMatch(gateAt(repo(before, { "apps/a/test/x.test.ts": "await sleep(20);\n" })).out, /testing-client/);
});
