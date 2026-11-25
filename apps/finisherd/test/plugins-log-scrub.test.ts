// #531: what a plugin writes to the server log names no folder, whatever its delimiters or
// spaces: the host's known roots go whole, and a path run opened by a bracket or a quote
// extends to its closer.
import { homedir, tmpdir } from "node:os";
import { describe, expect, test } from "vitest";
import { addLogRootSource, addLogRoots, hostRoots, scrubLogText } from "../src/plugins/host/log.ts";
import { makeProjectRoots, serverRootDirs } from "../src/plugins/host/roots.ts";
import { stripDelimitedPaths } from "../src/plugins/scrub.ts";

describe("plugin log scrub (#531)", () => {
  test("the issue's examples leave nothing of the path", () => {
    expect(scrubLogText("open</private.mov>")).toBe("open<<path>>");
    expect(scrubLogText("open(/home/user/My Project/source.mov) failed")).toBe("open(<path>) failed");
  });

  test("a run opened by a bracket, quote or backtick extends to its closer", () => {
    expect(stripDelimitedPaths("a [/x/My Folder/b.mov] c")).toBe("a [<path>] c");
    expect(stripDelimitedPaths(`read "C:\\Users\\Jane Doe\\a.mov" now`)).toBe(`read "<path>" now`);
    expect(stripDelimitedPaths("at `/srv/My Share/x` then")).toBe("at `<path>` then");
    expect(stripDelimitedPaths("see ('file:///a%20b/My Docs/c.mov')")).toBe("see ('<path>')");
    expect(stripDelimitedPaths("a {/x/My Folder/b.mov} c")).toBe("a {<path>} c");
    // One level of brackets inside the run (`Trip (2024)`, `Program Files (x86)`).
    expect(scrubLogText("open(/Users/jane/Movies/Trip (2024)/a.mov) failed")).toBe("open(<path>) failed");
    // A JSON-escaped quote closes only the run it opened: the text stays JSON.
    const json = JSON.stringify({ stdin: JSON.stringify({ dir: "/x/My Project", n: 1 }) });
    const out = scrubLogText(json);
    expect(JSON.parse(JSON.parse(out).stdin)).toEqual({ dir: "<path>", n: 1 });
    // #496's Windows vectors, escaped once and twice.
    for (const p of ["C:\\Users\\x\\proj", "\\\\?\\C:\\proj\\a.ts", "\\\\srv\\share\\p", "C:\\proj\\", "C:\\", "\\\\?\\C:\\", "C:\\My Project\\a b"]) {
      const once = JSON.stringify({ dir: p, after: 1 });
      expect(JSON.parse(scrubLogText(once)), p).toEqual({ dir: "<path>", after: 1 });
      const twice = JSON.stringify({ stdin: once });
      expect(JSON.parse((JSON.parse(scrubLogText(twice)) as { stdin: string }).stdin), p).toEqual({ dir: "<path>", after: 1 });
    }
    // Not a path inside: kept.
    expect(stripDelimitedPaths("a (note: b) and [1/2] and 'it is' (file: none)")).toBe("a (note: b) and [1/2] and 'it is' (file: none)");
  });

  test("an unclosed opener falls back to the whitespace rule", () => {
    expect(scrubLogText("open(/x/My Project/a.mov")).toBe("open(<path> Project/a.mov");
    // A closer followed by more of a path ends no run: the patterns take it all.
    expect(scrubLogText("[C:\\x]\\SECRET and note (C:\\a)\\Jane")).toBe("[<path> and note (<path>");
    // Residual (spec §3.6): a path that does not start right after its opener.
    expect(scrubLogText("open(path=/x/My Project/a.mov)")).toBe("open(path=<path> Project/a.mov)");
  });

  test("the host's roots go whole, spaces and all", () => {
    const home = homedir();
    // Residual (spec §3.6): a root's tail stops at a space.
    expect(scrubLogText(`open ${home}/My Project/a.mov`)).toBe("open <path> Project/a.mov");
    expect(scrubLogText(`tmp ${tmpdir()}/x y/z`)).not.toContain(tmpdir());
    const data = "/srv/Finisher Data";
    const remove = addLogRoots([data]);
    try {
      expect(scrubLogText(`at file://${encodeURI(data)}/plugins/p/index.mjs:2:7 and ${data}/x`)).toBe("at <path> and <path>");
    } finally {
      remove();
    }
    expect(scrubLogText(`${data}/x`)).toBe("<path> Data/x");
    // Counted: one host's close keeps a root another host still adds.
    const a = addLogRoots([data]);
    const b = addLogRoots([data]);
    a();
    expect(scrubLogText(`${data}/x`)).toBe("<path>");
    b();
    expect(scrubLogText(`${data}/x`)).toBe("<path> Data/x");
  });

  test("the server's roots go whole, and one mapped later from its next line on (#697)", () => {
    const project = "/Volumes/My Projects/Trip 2024";
    const library = "/Volumes/Stock Disk/Footage 2023";
    const folder = "/Volumes/Link Disk/Shared Clips";
    const open = [project];
    const libraries: Record<string, string> = {};
    const remove = addLogRootSource(serverRootDirs(() => open, () => ({ libraries, folders: { f1: folder } })));
    try {
      expect(scrubLogText(`open ${project}/a.mov and ${folder}/c.mov`)).toBe("open <path> and <path>");
      expect(scrubLogText(`${library}/b.mov`)).toBe("<path> Disk/Footage 2023/b.mov");
      const before = hostRoots();
      expect(hostRoots()).toBe(before);
      libraries["l1"] = library;
      expect(scrubLogText(`${library}/b.mov`)).toBe("<path>");
      expect(hostRoots()).not.toBe(before);
      expect(hostRoots()).toContain(library);
    } finally {
      remove();
    }
    expect(hostRoots()).not.toContain(library);
    expect(scrubLogText(`${folder}/c.mov`)).toBe("<path> Disk/Shared Clips/c.mov");
  });

  test("a project's roots: the host's and its folder, the same array until either changes (#697)", () => {
    const dirs = new Map([["p1", "/Volumes/My Projects/Trip 2024"]]);
    const rootsOf = makeProjectRoots((id) => dirs.get(id));
    expect(rootsOf(undefined)).toBe(hostRoots());
    expect(rootsOf("p2")).toBe(hostRoots());
    const p1 = rootsOf("p1");
    expect(p1).toContain("/Volumes/My Projects/Trip 2024");
    expect(rootsOf("p1")).toBe(p1);
    // Moved: rebuilt.
    dirs.set("p1", "/Volumes/Other/Trip");
    expect(rootsOf("p1")).not.toBe(p1);
    expect(rootsOf("p1")).toContain("/Volumes/Other/Trip");
    // The host's roots changed (a library mapped): rebuilt on the new ones.
    const kept = rootsOf("p1");
    const remove = addLogRoots(["/Volumes/Lib X"]);
    try {
      expect(rootsOf("p1")).not.toBe(kept);
      expect(rootsOf("p1")).toContain("/Volumes/Lib X");
    } finally {
      remove();
    }
  });

  test("Windows verbatim and UNC forms", () => {
    expect(scrubLogText("open \\\\?\\C:\\a\\b.mov and \\\\srv\\share\\c.mov")).toBe("open <path> and <path>");
  });

  test("prose without a path is unchanged; a path stops at a space outside delimiters", () => {
    expect(scrubLogText("rendered 3/4 frames (75%) in 1:02, ok")).toBe("rendered 3/4 frames (75%) in 1:02, ok");
    expect(scrubLogText("key=/a b")).toBe("key=<path> b");
  });

  test("a cut stays well formed and openers without closers are linear", () => {
    const s = scrubLogText(`(${"/é".repeat(3000)}`);
    expect(Buffer.byteLength(s)).toBeLessThanOrEqual(4096);
    expect(s.includes("\uFFFD")).toBe(false);
    // 64 Ki units: a quadratic scan takes seconds here, a linear one milliseconds.
    for (const unit of ["(/", "</", "[C:\\", "{/", '"/', "\\\"/", "(/(/a)", "`/", "'C:\\\\\\x", '"C:\\\\a', "'/\\\\\\\\"]) {
      const t0 = performance.now();
      stripDelimitedPaths(unit.repeat(Math.ceil(65536 / unit.length)));
      // One opener, then a long run of the rest (a truncated JSON-escaped Windows path).
      stripDelimitedPaths(unit.slice(0, 2) + unit.slice(1).repeat(Math.ceil(65536 / unit.length)));
      scrubLogText(unit.repeat(Math.ceil(8192 / unit.length)));
      expect(performance.now() - t0, unit).toBeLessThan(500);
    }
  });
});
