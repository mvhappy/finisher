// #212: what the built-in agent's `fin` tool hands the model names no host path, as a hook's
// notice: the stderr tail and all a failed `fin` printed. The workspace and the project folder
// become paths relative to the workspace, server data, the home and every other absolute path
// `<path>`; only the error's top-level code and class are kept as written.
import { chmodSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { finScrubber, scrubFinStdout, scrubTail, sessionRebases } from "../src/agent/builtin/fin-scrub.ts";
import { builtinTools } from "../src/agent/builtin/tools.ts";
import { rebase, stripPaths } from "../src/plugins/scrub.ts";

const posix = process.platform !== "win32";
const HOME = homedir();
const WIN_ABS = String.raw`C:\Users\Jane Doe\AppData\Local\Finisher\fin.exe`;
const MAC_DATA = "/Users/jane/Library/Application Support/Finisher";

describe("fin tool scrub, Linux-style roots", () => {
  const project = "/home/alice/My Film";
  const ws = `${project}/workspace/S1`;
  const scrub = finScrubber({ rebases: sessionRebases(ws, project, "linux").rebases, other: ["/home/alice", MAC_DATA] }, "linux");

  test("the session's folders become paths relative to the workspace; other paths go", () => {
    expect(scrub(`open ${ws}/notes.md failed`)).toBe("open notes.md failed");
    expect(scrub(`cwd ${ws}`)).toBe("cwd .");
    expect(scrub(`probe ${project}/media/a.mov: bad header`)).toBe("probe ../../media/a.mov: bad header");
    expect(scrub(`config /home/alice/.config/finisher/x.toml`)).toBe("config <path>");
    expect(scrub("lock /srv/finisher/data/projects.lock held")).toBe("lock <path> held");
    expect(scrub(`load "${"/opt/My Tools/fin"}" failed`)).toBe('load "<path>" failed');
    expect(scrub(`spawn ${WIN_ABS} failed`)).toBe("spawn <path> failed");
    // Server data goes whole, its endpoint with it (macOS: a space in `Application Support`).
    expect(scrub(`no answer at ${MAC_DATA}/run/fin.sock`)).toBe("no answer at <path>");
    // Residual (as hook notices): an unquoted POSIX path's rest after a space.
    expect(scrub("open /srv/My Share/a.mov")).toBe("open <path> Share/a.mov");
    // Not a path: kept.
    expect(scrub("at 00:01:02 track v1, 3/4 done")).toBe("at 00:01:02 track v1, 3/4 done");
  });

  test("a folder is taken only at a boundary", () => {
    // A sibling whose name goes on after a space, and the folder inside a longer path.
    expect(scrub(`open ${project} old/a.mov`)).not.toContain("../..");
    // (The home root inside it goes too: `/Volumes/Backup<path>`, then the patterns.)
    expect(scrub(`open /Volumes/Backup${project}/a.mov`)).toBe("open <path><path> Film/a.mov");
    expect(scrub(`open ${project}2/a.mov`)).toBe("open <path> Film2/a.mov");
    expect(scrub(`in ${project}, then`)).toBe("in ../.., then");
  });

  test("a path's parts in any script go whole", () => {
    for (const p of ["/media/jürgen/Disk/a.mov", "/run/media/josé/USB/b.mov", "/Volumes/Données/c.mov", "/mnt/Видео/d.mov"]) {
      expect(stripPaths(`open ${p} failed`), p).toBe("open <path> failed");
      expect(scrub(`open ${p} failed`), p).toBe("open <path> failed");
    }
  });

  test("an error document keeps its code and class; everything else is scrubbed, fixed words unchanged", () => {
    const doc = {
      error: {
        code: "IO",
        class: "io",
        message: `cannot read ${project}/media/a.mov: permission denied (/var/lib/finisher/cache/x)`,
        fix: `check that ${ws}/w.json exists and /etc/finisher is readable`,
        hint: `see ${WIN_ABS}`,
        details: {
          path: "/mnt/nas/library/a.mov",
          reason: 'invalid type at line 1: "/Volumes/Client A/a.mov"',
          field: "location.path",
          kind: "noSource",
          code: "PATH_NOT_ALLOWED",
          state: "HELD",
          nested: [{ file: `${HOME}/x.mov` }],
          [`/srv/keys/${"k"}`]: 1,
          n: 3,
        },
      },
    };
    const out = scrubFinStdout(doc, true, scrub) as { error: Record<string, unknown> };
    expect(out.error).toMatchObject({
      code: "IO",
      class: "io",
      message: "cannot read ../../media/a.mov: permission denied (<path>)",
      fix: "check that w.json exists and <path> is readable",
      details: { path: "<path>", reason: 'invalid type at line 1: "<path>"', field: "location.path", kind: "noSource", code: "PATH_NOT_ALLOWED", state: "HELD", "<path>": 1, n: 3 },
    });
    const text = JSON.stringify(out);
    for (const leak of ["/home/alice", "/var/lib", "/mnt/nas", "/etc/finisher", "/Volumes", "/srv/keys", HOME, "Jane Doe", "Users"]) expect(text, leak).not.toContain(leak);
    // A successful answer is the model's to read; anything a failed fin printed is scrubbed.
    expect(scrubFinStdout({ path: "/mnt/nas/a.mov" }, false, scrub)).toEqual({ path: "/mnt/nas/a.mov" });
    expect(scrubFinStdout({ path: "/mnt/nas/a.mov", items: ["/srv/x/y"] }, true, scrub)).toEqual({ path: "<path>", items: ["<path>"] });
    expect(scrubFinStdout("at /mnt/nas/a.mov", true, scrub)).toBe("at <path>");
  });

  test("a cut tail starts after its first line break", () => {
    const held = Buffer.from(`ne Doe\\AppData\\x.mov done\nlast line ${project}/b.mov`);
    expect(scrubTail(held, true, 1024, scrub)).toBe("…\nlast line ../../b.mov");
    expect(scrubTail(Buffer.from("ice/My Film/a.mov no break"), true, 1024, scrub)).toBe("… Film/a.mov no break");
    expect(scrubTail(Buffer.from("e".repeat(2000)), true, 1024, scrub)).toBe("e".repeat(1024));
  });

  test("a project the workspace does not lie in goes whole", () => {
    const r = sessionRebases("/srv/ws/S1", project, "linux");
    expect(r).toEqual({ rebases: [["/srv/ws/S1", "."]], whole: [project] });
    const s = finScrubber({ rebases: r.rebases, other: r.whole }, "linux");
    expect(s(`open ${project}/a.mov and /srv/ws/S1/n.md`)).toBe("open <path> and n.md");
  });
});

describe("fin tool scrub, Windows-style roots", () => {
  const project = String.raw`C:\Users\Jane\Videos\Film`;
  const ws = String.raw`C:\Users\Jane\Videos\Film\workspace\S1`;
  const scrub = finScrubber({ rebases: sessionRebases(ws, project, "win32").rebases, other: [String.raw`C:\Users\Jane`] }, "win32");

  test("either separator and any case, the session's folders and the rest", () => {
    expect(scrub(String.raw`open C:\Users\Jane\Videos\Film\workspace\S1\notes.md failed`)).toBe("open notes.md failed");
    expect(scrub(String.raw`probe c:\users\jane\videos\film\media\a.mov: bad`)).toBe(String.raw`probe ..\..\media\a.mov: bad`);
    expect(scrub("probe C:/Users/Jane/Videos/Film/media/a.mov")).toBe("probe ../../media/a.mov".replace("../..", String.raw`..\..`));
    expect(scrub(String.raw`cache C:\Users\Jane\AppData\Local\fin\x.db`)).toBe("cache <path>");
    expect(scrub(String.raw`share \\nas\media\a.mov gone`)).toBe("share <path> gone");
    expect(scrub(String.raw`share \\nås\média\a.mov gone`)).toBe("share <path> gone");
    expect(scrub(String.raw`verbatim \\?\D:\x\y`)).toBe("verbatim <path>");
  });

  test("an error document", () => {
    const doc = { error: { code: "NOT_FOUND", message: String.raw`no file C:\Users\Jane\Videos\Film\media\b.mov`, details: { path: String.raw`D:\Footage\b.mov`, reason: "missing" } } };
    expect(scrubFinStdout(doc, true, scrub)).toEqual({ error: { code: "NOT_FOUND", message: String.raw`no file ..\..\media\b.mov`, details: { path: "<path>", reason: "missing" } } });
  });

  test("rebase keeps a JSON-escaped quote and a sibling folder", () => {
    expect(rebase(String.raw`"C:\x\proj\"`, String.raw`C:\x\proj`, ".", "win32")).toBe(String.raw`".\"`);
    expect(rebase(String.raw`C:\x\project2\a`, String.raw`C:\x\proj`, ".", "win32")).toBe(String.raw`C:\x\project2\a`);
  });
});

// #212 re-check: the boundary after a folder once scanned each `,`/`(` run to its end and back,
// quadratic in a failed fin's stdout (up to 1 MiB) or a hook's 64 KiB context; now linear. The
// quadratic form took ~4 s on 100 KB, so a 256 KB text under 5 s even under load proves it.
test("rebase stays linear on a folder repeated before `,` and `(`", () => {
  for (const sep of [",", "("]) {
    const text = `/srv/p${sep}`.repeat(256 * 1024 / 7) + "x".repeat(64 * 1024);
    const t0 = performance.now();
    const out = rebase(text, "/srv/p", ".", "linux");
    expect(performance.now() - t0).toBeLessThan(5_000);
    // Each folder but the last is followed by a run with a separator (the next one) and stays.
    expect(out).toBe(`${text.slice(0, text.lastIndexOf("/srv/p"))}.${text.slice(text.lastIndexOf("/srv/p") + 6)}`);
  }
  // Same matches as before: a folder before a space-run with a separator is left alone.
  expect(rebase("/srv/p old/a.mov", "/srv/p", ".", "linux")).toBe("/srv/p old/a.mov");
  expect(rebase("/srv/p, then", "/srv/p", ".", "linux")).toBe("., then");
});

describe.skipIf(!posix)("fin tool scrub through the executor", () => {
  let tmp: string;
  let project: string;
  let ws: string;
  let data: string;
  beforeEach(() => {
    tmp = realpathSync(mkdtempSync(join(tmpdir(), "fin-scrub-")));
    project = join(tmp, "My Film");
    ws = join(project, "workspace", "S1");
    data = join(tmp, "Application Support", "Finisher");
    mkdirSync(ws, { recursive: true });
    mkdirSync(join(data, "run"), { recursive: true });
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
    const exec = builtinTools({ finPath: fin, projectDirOf: () => project, serverData: data });
    const call = { sessionId: "S1", projectId: "P1", runId: "R1", callId: "01JC0000000000000000000006", providerId: "p", cwd: ws, env: { PATH: process.env.PATH ?? "", FIN_SERVER: join(data, "run", "fin.sock") } };
    return exec.run({ ...call, tool: "fin", input: { argv: ["boom"] } }, new AbortController().signal);
  };

  test("no absolute path reaches the model; the error's code survives", async () => {
    const stderr = [`warn: ${ws}/draft.json is stale`, `error: cannot open ${project}/media/a.mov`, `  at ${tmp}/elsewhere/lib.rs:12`, `  home ${HOME}/.cache/fin`, `  win ${WIN_ABS}`, `  usb /media/jürgen/Disk/a.mov`, ""].join("\n");
    const error = {
      code: "SERVER_TIMEOUT",
      message: `cannot open ${project}/media/a.mov (${HOME}/.config/finisher)`,
      fix: `free space under ${tmp}/scratch`,
      hint: `or check ${WIN_ABS}`,
      details: { endpoint: join(data, "run", "fin.sock"), path: `${project}/media/a.mov`, reason: `bad record in ${tmp}/x.db`, field: "location.path", archive: `${tmp}/x.zip` },
    };
    const fin = fakeFin({ stderr, stdout: JSON.stringify({ error }) });
    const r = await run(fin);
    expect(r.ok).toBe(false);
    const out = r.output as { exit: number; stdout: { error: Record<string, unknown> }; stderrTail: string };
    expect(out.exit).toBe(4);
    expect(out.stdout.error).toMatchObject({
      code: "SERVER_TIMEOUT",
      message: expect.stringContaining("../../media/a.mov"),
      details: { endpoint: "<path>", path: "../../media/a.mov", reason: "bad record in <path>", field: "location.path" },
    });
    expect(out.stderrTail).toContain("warn: draft.json is stale");
    expect(out.stderrTail).toContain("error: cannot open ../../media/a.mov");
    const text = JSON.stringify(r.output);
    for (const leak of [tmp, HOME, "Jane Doe", "AppData", "Application Support", "jürgen"]) expect(text, leak).not.toContain(leak);
  });

  test("a failed fin's text is scrubbed too", async () => {
    const fin = fakeFin({ stderr: "", stdout: `panic at ${tmp}/src/main.rs:3 reading ${project}/a.mov` });
    const r = await run(fin);
    // `:3` goes with a root's run (`TMPDIR` under the home), stays after a pattern's.
    expect((r.output as { stdout: string }).stdout).toMatch(/^panic at <path>(?::3)? reading \.\.\/\.\.\/a\.mov$/);
  });
});
