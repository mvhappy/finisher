import { test } from "node:test";
import assert from "node:assert/strict";
import { fileURLToPath } from "node:url";
import { fixtureRoot, runGate } from "./gate-helpers.mjs";

const gate = (root) => runGate("./check-worker-spawn.mjs", ["--root", root]);
const repo = fileURLToPath(new URL("..", import.meta.url));

const FORBIDDEN = {
  command: "use std::process::Command;\nfn f() { let _ = Command::new(\"sh\"); }\n",
  braced: "use std::process::{Child, Command};\n",
  fork: "fn f() { unsafe { libc::fork() }; }\n",
  vfork: "fn f() { unsafe { libc::vfork() }; }\n",
  posixSpawn: "fn f() { unsafe { libc::posix_spawnp(a, b, c, d, e, g) }; }\n",
  exec: "fn f() { unsafe { libc::execve(p, a, e) }; }\n",
  commandExtExec: "fn f(c: &mut C) { let _ = c.exec(); }\n",
  createProcess: "fn f() { unsafe { CreateProcessW(a, b) }; }\n",
  shellExecute: "fn f() { unsafe { ShellExecuteW(a, b) }; }\n",
  clone: "fn f() { unsafe { libc::clone(cb, stack, flags, arg) }; }\n",
  syscall: "fn f() { unsafe { libc::syscall(libc::SYS_clone3, a, b) }; }\n",
};

for (const [name, text] of Object.entries(FORBIDDEN)) {
  test(`flags ${name} in fin-workers and fin-jobs`, () => {
    for (const crate of ["fin-workers", "fin-jobs"]) {
      const r = gate(fixtureRoot({ [`crates/${crate}/src/worker/x.rs`]: text }));
      assert.equal(r.code, 1, r.out);
      assert.match(r.out, new RegExp(`WORKER_SPAWN crates/${crate}/src/worker/x\\.rs:\\d+: `));
    }
  });
}

test("ignores test_family/, watchdog.rs and other crates", () => {
  const r = gate(
    fixtureRoot({
      "crates/fin-workers/src/test_family/kinds.rs": FORBIDDEN.fork,
      "crates/fin-workers/src/watchdog.rs": FORBIDDEN.command,
      "crates/fin-jobhost/src/unix/linux_spawn.rs": FORBIDDEN.command,
    }),
  );
  assert.equal(r.code, 0, r.out);
});

test("skips a TEST_ONLY module only while its crate root declares it under #[cfg(test)] (#364)", () => {
  const alone = "crates/fin-workers/src/test_alone.rs";
  const root = "crates/fin-workers/src/main.rs";
  const run = (rootText) => gate(fixtureRoot({ [alone]: FORBIDDEN.command, [root]: rootText }));
  assert.equal(run("mod media;\n#[cfg(test)]\nmod test_alone;\n").code, 0);
  assert.equal(run("#[cfg(test)]\npub(crate) mod test_alone;\n").code, 0);
  for (const rootText of [
    "mod test_alone;\n",
    "// #[cfg(test)]\nmod test_alone;\n",
    '#[cfg(feature = "x")]\nmod test_alone;\n',
    "#[cfg(test)]\nmod test_alone;\n#[cfg(not(test))]\nmod test_alone;\n",
    "",
  ]) {
    const r = run(rootText);
    assert.equal(r.code, 1, `${JSON.stringify(rootText)}: ${r.out}`);
    assert.match(r.out, /WORKER_SPAWN crates\/fin-workers\/src\/test_alone\.rs:\d+: std::process::Command/);
  }
  // A file naming it in a literal could compile it under another module name: no skip.
  for (const alias of ['#[path = "test_alone.rs"]\nmod other;\n', 'include!("../test_alone.rs");\n', '#[cfg_attr(unix, path = "test_alone.rs")]\nmod other;\n']) {
    const r = gate(fixtureRoot({ [alone]: FORBIDDEN.command, [root]: "#[cfg(test)]\nmod test_alone;\n", "crates/fin-workers/src/media/mod.rs": alias }));
    assert.equal(r.code, 1, `${alias}: ${r.out}`);
    assert.match(r.out, /WORKER_SPAWN crates\/fin-workers\/src\/test_alone\.rs:/);
  }
  // A comment naming it changes nothing.
  assert.equal(gate(fixtureRoot({ [alone]: FORBIDDEN.command, [root]: "#[cfg(test)]\nmod test_alone;\n", "crates/fin-workers/src/a.rs": '// see "test_alone.rs"\n' })).code, 0);
  // Any other file of that name is checked as usual.
  const other = gate(fixtureRoot({ "crates/fin-jobs/src/test_alone.rs": FORBIDDEN.command, "crates/fin-jobs/src/lib.rs": "#[cfg(test)]\nmod test_alone;\n" }));
  assert.equal(other.code, 1, other.out);
});

test("ignores comments, strings and clone() that is not clone(2)", () => {
  const r = gate(
    fixtureRoot({
      "crates/fin-jobs/src/lib.rs": [
        "// std::process::Command is not used here; nor is fork()",
        "/* execve( */ /* nested /* posix_spawn */ still */",
        'const S: &str = "Command::new(\\"x\\")"; const R: &str = r#"fork()"#;',
        "fn f(a: Arc<u8>) { let b = a.clone(); let c = Arc::clone(&a); }",
        "impl Clone for X { fn clone(&self) -> Self { *self } }",
        "fn execute(x: u8) {} fn g() { execute(1); }",
      ].join("\n"),
    }),
  );
  assert.equal(r.code, 0, r.out);
});

test("byte and C raw strings end where they end (a backslash escapes nothing in them)", () => {
  for (const prefix of ["br", "cr", "r"]) {
    const src = `fn f() { let a = ${prefix}"\\"; let _ = Command::new("sh"); let b = ""; }\n`;
    const r = gate(fixtureRoot({ "crates/fin-jobs/src/a.rs": src }));
    assert.equal(r.code, 1, `${prefix}: ${r.out}`);
    assert.match(r.out, /WORKER_SPAWN crates\/fin-jobs\/src\/a\.rs:1: std::process::Command/, prefix);
  }
  const ok = 'const A: &[u8] = br#"fork() \" Command::new"#; const C: &CStr = cr"execve(";\nfn g(rb: u8, cr: u8) -> u8 { rb + cr }\n';
  assert.equal(gate(fixtureRoot({ "crates/fin-jobs/src/a.rs": ok })).code, 0);
});

test("reports the line", () => {
  const r = gate(fixtureRoot({ "crates/fin-jobs/src/a.rs": "// one\n\nfn f() { unsafe { libc::fork() }; }\n" }));
  assert.match(r.out, /WORKER_SPAWN crates\/fin-jobs\/src\/a\.rs:3: fork/);
});

test("passes on the real tree", () => {
  const r = gate(repo);
  assert.equal(r.code, 0, r.out);
});
