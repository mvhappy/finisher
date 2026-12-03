// The one fork helper (P0 Task 3): `forkTree` copies a bundled plugin's tree under another id,
// `installFork` publishes the copy to a throwaway registry and installs and enables it.
import assert from "node:assert/strict";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fakeClaudePath, namesSessionDir } from "./claude-lib.mjs";
import { editorSessionsSkip } from "./fork-agents.mjs";
import { forkTree, installFork } from "./fork-lib.mjs";

const FROM = "@finisher/captions-basic";
const TO = "@e2e/captions-basic";

/** A package tree like a bundled one: manifest, messages, a style file, a lock and an executable. */
function packageTree(dir, { exec = Buffer.from([0x7f, 0x45, 0x4c, 0x46, 0x00, 0xff, 0x40, 0x66]) } = {}) {
  mkdirSync(join(dir, "styles"), { recursive: true });
  mkdirSync(join(dir, "messages"), { recursive: true });
  mkdirSync(join(dir, "bin", "linux-x64"), { recursive: true });
  const manifest = {
    id: FROM,
    version: "1.0.0",
    kind: "content",
    publisher: { name: "Finisher" },
    contributes: { captionStyles: [{ name: "bold", file: "styles/bold.json" }] },
    analyzers: [{ appliesTo: { languages: [] } }],
  };
  writeFileSync(join(dir, "finisher-plugin.json"), `${JSON.stringify(manifest, null, 2)}\n`);
  writeFileSync(join(dir, "messages", "en.json"), '{"name": "Captions"}\n');
  writeFileSync(join(dir, "styles", "bold.json"), '{"name": "bold", "origin": "finisher/captions-basic", "note": "see @finisher/captions-basic"}\n');
  writeFileSync(join(dir, "models.lock.json"), '{"models": []}\n');
  const bin = join(dir, "bin", "linux-x64", "tool");
  writeFileSync(bin, exec);
  chmodSync(bin, 0o755);
  return manifest;
}

const filesOf = (dir, at = "") =>
  readdirSync(join(dir, at), { withFileTypes: true }).flatMap((e) => (e.isDirectory() ? filesOf(dir, join(at, e.name)) : [join(at, e.name)])).sort();

const sandbox = (fn) => async () => {
  const tmp = mkdtempSync(join(tmpdir(), "fork-lib-"));
  try {
    await fn(tmp);
  } finally {
    rmSync(tmp, { recursive: true, force: true });
  }
};

test(
  "rewrites_both_spellings_everywhere",
  sandbox((tmp) => {
    const src = join(tmp, "src");
    const original = packageTree(src);
    const dest = join(tmp, "fork");
    const out = forkTree(src, dest, { from: FROM, to: TO });
    assert.deepEqual(filesOf(dest), filesOf(src), "the same files");
    for (const f of filesOf(dest)) {
      const text = readFileSync(join(dest, f), "latin1");
      assert.ok(!text.includes(FROM) && !text.includes(FROM.slice(1)), `${f} still names the source id`);
    }
    const m = JSON.parse(readFileSync(join(dest, "finisher-plugin.json"), "utf8"));
    assert.equal(m.id, TO);
    assert.deepEqual({ ...m, id: original.id }, original, "nothing but the id changed");
    // Both spellings, in a nested file: `@pub/name` and `pub/name`.
    assert.equal(readFileSync(join(dest, "styles", "bold.json"), "utf8"), '{"name": "bold", "origin": "e2e/captions-basic", "note": "see @e2e/captions-basic"}\n');
    assert.deepEqual(out.changed, ["finisher-plugin.json", "styles/bold.json"]);
    // Files that do not name the id are byte for byte the original's.
    for (const f of ["models.lock.json", "messages/en.json"]) assert.deepEqual(readFileSync(join(dest, f)), readFileSync(join(src, f)), f);
    assert.throws(() => forkTree(src, join(tmp, "x"), { from: FROM, to: "e2e" }), /plugin id/);
    assert.throws(() => forkTree(src, join(tmp, "y"), { from: "finisher/speech", to: TO }), /plugin id/);
  }),
);

test(
  "leaves_bare_role_skills_untouched",
  sandbox((tmp) => {
    // Gate 1 (fc §2.4): forkTree is a pure plugin-id rewrite; qualified self-references rewrite,
    // bare names stay bare so a bundled pack relying on short-name aliases fails the fork test.
    const src = join(tmp, "src");
    mkdirSync(join(src, "roles"), { recursive: true });
    mkdirSync(join(src, "skills"), { recursive: true });
    writeFileSync(
      join(src, "finisher-plugin.json"),
      `${JSON.stringify({ id: "@finisher/agents", version: "1.0.0", kind: "content", contributes: { roles: ["roles/editor.json"], skills: ["skills/timeline-basics.md", "skills/trim-and-ripple.md"] } }, null, 2)}\n`,
    );
    writeFileSync(
      join(src, "roles", "editor.json"),
      `${JSON.stringify({ name: "editor", prompt: { text: "Edit.", skills: ["@finisher/agents:timeline-basics", "trim-and-ripple", "@other/pack:extra"] } }, null, 2)}\n`,
    );
    writeFileSync(join(src, "skills", "timeline-basics.md"), "---\nslug: timeline-basics\n---\nBasics.\n");
    writeFileSync(join(src, "skills", "trim-and-ripple.md"), "---\nslug: trim-and-ripple\n---\nTrim.\n");
    const dest = join(tmp, "fork");
    const out = forkTree(src, dest, { from: "@finisher/agents", to: "@e2e/agents" });
    const role = JSON.parse(readFileSync(join(dest, "roles", "editor.json"), "utf8"));
    assert.deepEqual(role.prompt.skills, ["@e2e/agents:timeline-basics", "trim-and-ripple", "@other/pack:extra"]);
    assert.deepEqual(out.changed, ["finisher-plugin.json", "roles/editor.json"]);
  }),
);

test(
  "refuses_binary_naming_the_id",
  sandbox((tmp) => {
    const src = join(tmp, "src");
    packageTree(src, { exec: Buffer.concat([Buffer.from([0x7f, 0x45, 0x4c, 0x46, 0x00]), Buffer.from(FROM)]) });
    assert.throws(() => forkTree(src, join(tmp, "fork"), { from: FROM, to: TO }), /bin\/linux-x64\/tool names @finisher\/captions-basic and is not text/);
    // The unscoped spelling in a non-text file is refused as well.
    writeFileSync(join(src, "bin", "linux-x64", "tool"), Buffer.concat([Buffer.from([0x00, 0xff]), Buffer.from("finisher/captions-basic")]));
    assert.throws(() => forkTree(src, join(tmp, "fork2"), { from: FROM, to: TO }), /names @finisher\/captions-basic/);
  }),
);

test(
  "keeps_bin_byte_for_byte",
  sandbox((tmp) => {
    const src = join(tmp, "src");
    packageTree(src);
    // A script under bin/ is valid UTF-8 text, yet is never rewritten: it is an executable.
    const script = "#!/bin/sh\necho hello é\n";
    writeFileSync(join(src, "bin", "run.sh"), script);
    chmodSync(join(src, "bin", "run.sh"), 0o755);
    const dest = join(tmp, "fork");
    const out = forkTree(src, dest, { from: FROM, to: TO });
    for (const f of ["bin/linux-x64/tool", "bin/run.sh"]) {
      assert.deepEqual(readFileSync(join(dest, f)), readFileSync(join(src, f)), f);
      // Windows has no execute bit to keep (#228).
      if (process.platform !== "win32") assert.equal(statSync(join(dest, f)).mode & 0o777, 0o755, `${f} keeps its mode`);
      assert.ok(!out.changed.includes(f), `${f} is not reported changed`);
    }
  }),
);

test(
  "edit_hook_rewrites_manifest_once",
  sandbox((tmp) => {
    const src = join(tmp, "src");
    const original = packageTree(src);
    const seen = [];
    const out = forkTree(src, join(tmp, "fork"), {
      from: FROM,
      to: TO,
      editManifest(m) {
        seen.push(structuredClone(m));
        for (const a of m.analyzers) a.appliesTo = { ...a.appliesTo, languages: ["en"] };
      },
    });
    assert.equal(seen.length, 1, "the hook runs once, for the manifest only");
    assert.equal(seen[0].id, TO, "it sees the manifest with the id already rewritten");
    const m = JSON.parse(readFileSync(join(tmp, "fork", "finisher-plugin.json"), "utf8"));
    assert.deepEqual(m.analyzers[0].appliesTo, { languages: ["en"] });
    m.analyzers[0].appliesTo.languages = [];
    assert.deepEqual({ ...m, id: original.id }, original, "the id and the hook's edit only");
    assert.ok(out.changed.includes("finisher-plugin.json"));
    // A hook may also return a replacement manifest.
    forkTree(src, join(tmp, "fork2"), { from: FROM, to: TO, editManifest: (m2) => ({ ...m2, version: "9.9.9" }) });
    assert.equal(JSON.parse(readFileSync(join(tmp, "fork2", "finisher-plugin.json"), "utf8")).version, "9.9.9");
  }),
);

test(
  "refuses_nonempty_dest",
  sandbox((tmp) => {
    const src = join(tmp, "src");
    packageTree(src);
    const dest = join(tmp, "fork");
    forkTree(src, dest, { from: FROM, to: TO });
    assert.throws(() => forkTree(src, dest, { from: FROM, to: TO }), /not empty/);
    // An existing empty folder is fine.
    const empty = join(tmp, "empty");
    mkdirSync(empty);
    forkTree(src, empty, { from: FROM, to: TO });
    assert.ok(filesOf(empty).includes("finisher-plugin.json"));
  }),
);

test(
  "publish_and_install_fork",
  sandbox(async (tmp) => {
    const src = join(tmp, "src");
    packageTree(src);
    const work = join(tmp, "work");
    mkdirSync(work);
    const calls = [];
    const server = { sd: "server-handle" };
    const warnings = [{ code: "thirdPartyCode" }, { code: "copyleft" }];
    const io = {
      makeRegistry(w, name, dir, publishers) {
        calls.push(["makeRegistry", w, name, dir.startsWith(work), publishers]);
        return {
          dir,
          rootSha256: "r".repeat(64),
          publishDir(folder, id) {
            const m = JSON.parse(readFileSync(join(folder, "finisher-plugin.json"), "utf8"));
            calls.push(["publishDir", folder.startsWith(work), id, m.id]);
          },
        };
      },
      async person(s, tag, payload) {
        calls.push(["person", s, tag, payload]);
        if (tag === "plugin.install") return { installed: { id: TO, kind: "content", enabled: false } };
        if (tag === "plugin.enable") return { installed: { id: TO, state: "active" } };
        return {};
      },
      async console(s, tag, payload) {
        calls.push(["console", s, tag, payload]);
        if (tag === "registry.refresh") return { results: [{ kind: "refreshed" }] };
        if (tag === "plugin.plan") return { planId: "plan-1", digest: "d1", warnings };
        throw new Error(`unexpected ${tag}`);
      },
    };
    const r = await installFork({ server, work, src, from: FROM, to: TO, io });
    assert.deepEqual(
      calls.map((c) => (c[0] === "person" || c[0] === "console" ? [c[0], c[2]] : [c[0]])),
      [["makeRegistry"], ["publishDir"], ["person", "registry.add"], ["console", "registry.refresh"], ["console", "plugin.plan"], ["person", "plugin.install"], ["person", "plugin.enable"]],
      "registry, publish, add, refresh, plan, install, enable, in order",
    );
    assert.deepEqual(calls[0].slice(3), [true, ["e2e"]], "the registry lives under work and delegates the fork's publisher");
    assert.deepEqual(calls[1], ["publishDir", true, TO, TO], "the forked tree is published under its new id");
    const add = calls[2][3];
    assert.deepEqual(add.root, { kind: "sha256", sha256: "r".repeat(64) });
    assert.equal(calls[3][3].id, add.cfg.id, "the refresh names the registry that was added");
    assert.deepEqual(calls[4][3], { id: TO });
    assert.deepEqual(calls[5][3], { planId: "plan-1", digest: "d1", accept: { thirdPartyCode: true, copyleft: true } }, "every warning of the plan is accepted");
    assert.deepEqual(calls[6][3], { id: TO });
    assert.ok(calls.every((c) => c[0] === "makeRegistry" || c[0] === "publishDir" || c[1] === server), "every call goes to the server");
    assert.equal(r.plan.planId, "plan-1");
    assert.deepEqual([r.installed.installed.enabled, r.enabled.installed.state], [false, "active"]);
    assert.equal(JSON.parse(readFileSync(join(r.fork, "finisher-plugin.json"), "utf8")).id, TO, "the fork's folder is returned");
    assert.ok(r.fork.startsWith(work));

    // A refresh that does not say `refreshed` is an error naming the registry.
    io.console = async (_s, tag) => (tag === "registry.refresh" ? { results: [{ kind: "failed" }] } : { planId: "p", digest: "d", warnings: [] });
    await assert.rejects(installFork({ server, work, src, from: FROM, to: "@e2e/other", io }), /refresh/);
    // A plan with no warnings accepts nothing.
    io.console = async (_s, tag) => (tag === "registry.refresh" ? { results: [{ kind: "refreshed" }] } : { planId: "p", digest: "d", warnings: [] });
    calls.length = 0;
    await installFork({ server, work, src, from: FROM, to: "@e2e/third", io });
    assert.deepEqual(calls.find((c) => c[2] === "plugin.install")[3].accept, {});
  }),
);

test("the agents leg's fake-claude: the platform's executable name, and its sessions skipped on Windows alone", () => {
  assert.equal(fakeClaudePath("C:\\t", "win32"), "C:\\t\\release\\fake-claude.exe");
  assert.equal(fakeClaudePath("/t", "linux"), "/t/release/fake-claude");
  assert.equal(fakeClaudePath("/t", "darwin"), "/t/release/fake-claude");
  assert.match(editorSessionsSkip("win32"), /^SKIP fork agents sessions: .*Windows/);
  for (const platform of ["linux", "darwin"]) assert.equal(editorSessionsSkip(platform), undefined, platform);
});

test("a fake-claude record is the session's by its folder in any argv entry, whatever the separators", () => {
  const id = "ses_1";
  // POSIX, Windows, and a Windows path JSON-escaped inside an argument (`--settings {...}`).
  assert.ok(namesSessionDir("--settings=/s/agents/ses_1/settings.json", "/s", id));
  assert.ok(namesSessionDir("C:\\s\\agents\\ses_1\\prompt.md", "C:\\s", id));
  assert.ok(namesSessionDir('{"path":"C:\\\\s\\\\agents\\\\ses_1\\\\x"}', "C:\\s", id));
  assert.ok(namesSessionDir("C:/s/agents/ses_1/x", "C:\\s\\", id), "mixed separators and a trailing one on the server data");
  // Another spelling of the server data still names the session's folder.
  assert.ok(namesSessionDir("/private/var/s/agents/ses_1/x", "/var/s", id));
  // Another session, a prefix of the id, or the folder itself without a path under it is not the session's.
  for (const arg of ["/s/agents/ses_2/x", "C:\\s\\agents\\ses_10\\x", "/s/agents/ses_1", "ses_1"]) assert.equal(namesSessionDir(arg, "/s", id), false, arg);
});
