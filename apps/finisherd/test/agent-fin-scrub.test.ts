// #212: what the built-in agent's `fin` tool hands the model names no host path, as a hook's
// notice: the stderr tail, a failed `fin`'s text and its error document's words and path values.
// The workspace becomes relative, the project folder `${project}`, the home and every other
// absolute path `<path>`; the error's code and its details' machine words stay.
import { chmodSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { finScrubber, scrubFinStdout, scrubTail } from "../src/agent/builtin/fin-scrub.ts";
import { builtinTools } from "../src/agent/builtin/tools.ts";
import { rebase } from "../src/plugins/scrub.ts";

const posix = process.platform !== "win32";
const HOME = homedir();
const WIN_ABS = String.raw`C:\Users\Jane Doe\AppData\Local\Finisher\fin.exe`;

describe("fin tool scrub, Linux-style roots", () => {
  const project = "/home/alice/My Film";
  const ws = `${project}/workspace/S1`;
  const scrub = finScrubber({ workspace: [ws], project: [project], other: ["/home/alice"] }, "linux");

  test("the session's folders become what the model works with; other paths go", () => {
    expect(scrub(`open ${ws}/notes.md failed`)).toBe("open notes.md failed");
    expect(scrub(`cwd ${ws}`)).toBe("cwd .");
    expect(scrub(`probe ${project}/media/a.mov: bad header`)).toBe("probe ${project}/media/a.mov: bad header");
    expect(scrub(`config /home/alice/.config/finisher/x.toml`)).toBe("config <path>");
    expect(scrub("lock /srv/finisher/data/projects.lock held")).toBe("lock <path> held");
    expect(scrub(`load "${"/opt/My Tools/fin"}" failed`)).toBe('load "<path>" failed');
    expect(scrub(`spawn ${WIN_ABS} failed`)).toBe("spawn <path> failed");
    // Residual (as hook notices): an unquoted POSIX path's rest after a space.
    expect(scrub("open /srv/My Share/a.mov")).toBe("open <path> Share/a.mov");
    // Not a path: kept.
    expect(scrub("at 00:01:02 track v1, 3/4 done")).toBe("at 00:01:02 track v1, 3/4 done");
  });

  test("an error document keeps its code and machine words, its words and path values scrubbed", () => {
    const doc = {
      error: {
        code: "IO",
        class: "io",
        message: `cannot read ${project}/media/a.mov: permission denied (/var/lib/finisher/cache/x)`,
        fix: `check that ${ws}/w.json exists and /etc/finisher is readable`,
        hint: `see ${WIN_ABS}`,
        details: { path: "/mnt/nas/library/a.mov", reason: "denied", field: "location.path", kind: "media", nested: [{ file: `${HOME}/x.mov` }], n: 3 },
      },
    };
    const out = scrubFinStdout(doc, true, scrub) as { error: Record<string, unknown> };
    expect(out.error).toEqual({
      code: "IO",
      class: "io",
      message: "cannot read ${project}/media/a.mov: permission denied (<path>)",
      fix: "check that w.json exists and <path> is readable",
      hint: expect.any(String),
      details: { path: "<path>", reason: "denied", field: "location.path", kind: "media", nested: [{ file: expect.any(String) }], n: 3 },
    });
    const text = JSON.stringify(out);
    for (const leak of ["/home/alice", "/var/lib", "/mnt/nas", "/etc/finisher", HOME, "Jane Doe", "Users"]) expect(text, leak).not.toContain(leak);
    // A successful answer is the model's to read.
    expect(scrubFinStdout({ path: "/mnt/nas/a.mov" }, false, scrub)).toEqual({ path: "/mnt/nas/a.mov" });
    expect(scrubFinStdout("at /mnt/nas/a.mov", true, scrub)).toBe("at <path>");
  });

  test("a cut tail drops the end of a path whose start was cut", () => {
    const held = Buffer.from(`ice/My Film/media/a.mov done\nlast line ${project}/b.mov`);
    expect(scrubTail(held, true, 1024, scrub)).toBe("… Film/media/a.mov done\nlast line ${project}/b.mov");
    expect(scrubTail(Buffer.from("e".repeat(2000)), true, 1024, scrub)).toBe("e".repeat(1024));
  });
});

describe("fin tool scrub, Windows-style roots", () => {
  const project = String.raw`C:\Users\Jane\Videos\Film`;
  const ws = String.raw`C:\Users\Jane\Videos\Film\workspace\S1`;
  const scrub = finScrubber({ workspace: [ws], project: [project], other: [String.raw`C:\Users\Jane`] }, "win32");

  test("either separator and any case, the session's folders and the rest", () => {
    expect(scrub(String.raw`open C:\Users\Jane\Videos\Film\workspace\S1\notes.md failed`)).toBe("open notes.md failed");
    expect(scrub(String.raw`probe c:\users\jane\videos\film\media\a.mov: bad`)).toBe(String.raw`probe ${project}\media\a.mov: bad`.replace(project, "${project}"));
    expect(scrub("probe C:/Users/Jane/Videos/Film/media/a.mov")).toBe("probe ${project}/media/a.mov");
    expect(scrub(String.raw`cache C:\Users\Jane\AppData\Local\fin\x.db`)).toBe("cache <path>");
    expect(scrub(String.raw`share \\nas\media\a.mov gone`)).toBe("share <path> gone");
    expect(scrub(String.raw`verbatim \\?\D:\x\y`)).toBe("verbatim <path>");
  });

  test("an error document", () => {
    const doc = { error: { code: "NOT_FOUND", message: String.raw`no file C:\Users\Jane\Videos\Film\media\b.mov`, details: { path: String.raw`D:\Footage\b.mov`, reason: "missing" } } };
    expect(scrubFinStdout(doc, true, scrub)).toEqual({ error: { code: "NOT_FOUND", message: String.raw`no file ${project}\media\b.mov`.replace(project, "${project}"), details: { path: "<path>", reason: "missing" } } });
  });

  test("rebase keeps a JSON-escaped quote and a sibling folder", () => {
    expect(rebase(String.raw`"C:\x\proj\"`, String.raw`C:\x\proj`, ".", "win32")).toBe(String.raw`".\"`);
    expect(rebase(String.raw`C:\x\project2\a`, String.raw`C:\x\proj`, ".", "win32")).toBe(String.raw`C:\x\project2\a`);
  });
});

describe.skipIf(!posix)("fin tool scrub through the executor", () => {
  let tmp: string;
  let project: string;
  let ws: string;
  beforeEach(() => {
    tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-scrub-")));
    project = join(tmp, "My Film");
    ws = join(project, "workspace", "S1");
    mkdirSync(ws, { recursive: true });
  });
  afterEach(() => rmSync(tmp, { recursive: true, force: true }));

  /** A stand-in `fin` that answers `schema commands` and fails `boom` with what `${fin}.boom` holds. */
  function fakeFin(boom: { stderr: string; stdout: string }): string {
    const path = join(tmp, "fin");
    writeFileSync(`${path}.boom`, JSON.stringify(boom));
    writeFileSync(
      path,
      `#!${process.execPath}
const fs = require("node:fs");
const [cmd, ...rest] = process.argv.slice(2);
if (cmd === "schema" && rest[0] === "commands") { process.stdout.write(JSON.stringify({ globals: [], commands: [{ name: "boom", write: false, paths: [], flags: [] }] })); }
else { const b = JSON.parse(fs.readFileSync(__filename + ".boom", "utf8")); process.stderr.write(b.stderr); process.stdout.write(b.stdout); process.exit(4); }
`,
    );
    chmodSync(path, 0o755);
    return path;
  }

  const run = async (fin: string) => {
    const exec = builtinTools({ finPath: fin, projectDirOf: () => project });
    const call = { sessionId: "S1", projectId: "P1", runId: "R1", callId: "01JC0000000000000000000006", providerId: "p", cwd: ws, env: { PATH: process.env.PATH ?? "" } };
    return exec.run({ ...call, tool: "fin", input: { argv: ["boom"] } }, new AbortController().signal);
  };

  test("no absolute path reaches the model; the error's code and machine words survive", async () => {
    const stderr = [`warn: ${ws}/draft.json is stale`, `error: cannot open ${project}/media/a.mov`, `  at ${tmp}/elsewhere/lib.rs:12`, `  home ${HOME}/.cache/fin`, `  win ${WIN_ABS}`, ""].join("\n");
    const error = {
      code: "IO",
      message: `cannot open ${project}/media/a.mov (${HOME}/.config/finisher)`,
      fix: `free space under ${tmp}/scratch`,
      hint: `or check ${WIN_ABS}`,
      details: { path: `${project}/media/a.mov`, reason: "denied", field: "location.path", archive: `${tmp}/x.zip` },
    };
    const fin = fakeFin({ stderr, stdout: JSON.stringify({ error }) });
    const r = await run(fin);
    expect(r.ok).toBe(false);
    const out = r.output as { exit: number; stdout: { error: Record<string, unknown> }; stderrTail: string };
    expect(out.exit).toBe(4);
    expect(out.stdout.error).toMatchObject({ code: "IO", message: expect.stringContaining("${project}/media/a.mov"), details: { path: "${project}/media/a.mov", reason: "denied", field: "location.path" } });
    expect(out.stderrTail).toContain("warn: draft.json is stale");
    expect(out.stderrTail).toContain("error: cannot open ${project}/media/a.mov");
    const text = JSON.stringify(r.output);
    for (const leak of [tmp, HOME, "Jane Doe", "AppData"]) expect(text, leak).not.toContain(leak);
  });

  test("a failed fin's text is scrubbed too", async () => {
    const fin = fakeFin({ stderr: "", stdout: `panic at ${tmp}/src/main.rs:3 reading ${project}/a.mov` });
    const r = await run(fin);
    expect((r.output as { stdout: string }).stdout).toBe("panic at <path>:3 reading ${project}/a.mov");
  });
});
