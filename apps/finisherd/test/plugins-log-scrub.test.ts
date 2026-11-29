// #531: what a plugin writes to the server log names no folder, whatever its delimiters or
// spaces: the host's known roots go whole, and a path run opened by a bracket or a quote
// extends to its closer.
import { mkdirSync, mkdtempSync, realpathSync, rmSync, symlinkSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import { addLogRootSource, addLogRoots, bothForms, hostRoots, scrubLogText } from "../src/plugins/host/log.ts";
import { makeProjectRoots, rootsSignal, serverRootDirs } from "../src/plugins/host/roots.ts";
import { stripDelimitedPaths } from "../src/plugins/scrub.ts";

describe("plugin log scrub (#531)", () => {
  test("every control and format character is a space: zero-width, tag characters, bidi, C0, C1 (8J Task 3)", () => {
    expect(scrubLogText("a​b﻿c⁠d⁤e﻿f\u{E0001}g\u{E0041}h\u{E0000}i‮j⁦k\u0007l\u0085m n")).toBe("a b c d e f g h i j k l m n");
    // ZWJ (U+200D) and ZWNJ (U+200C) stay: a joined emoji sequence and a Persian word keep them.
    expect(scrubLogText("\u{1F469}\u200d\u{1F4BB} \u0645\u06cc\u200c\u062e\u0648\u0627\u0647\u0645")).toBe("\u{1F469}\u200d\u{1F4BB} \u0645\u06cc\u200c\u062e\u0648\u0627\u0647\u0645");
    // A character of a script stays.
    expect(scrubLogText("Jürgen 東京 👍")).toBe("Jürgen 東京 👍");
  });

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
    const changed = rootsSignal();
    const remove = addLogRootSource(serverRootDirs(() => open, () => ({ libraries, folders: { f1: folder } })), changed.subscribe);
    try {
      expect(scrubLogText(`open ${project}/a.mov and ${folder}/c.mov`)).toBe("open <path> and <path>");
      expect(scrubLogText(`${library}/b.mov`)).toBe("<path> Disk/Footage 2023/b.mov");
      const before = hostRoots();
      expect(hostRoots()).toBe(before);
      libraries["l1"] = library;
      // Not told yet: the source is not read again.
      expect(scrubLogText(`${library}/b.mov`)).toBe("<path> Disk/Footage 2023/b.mov");
      changed.bump();
      expect(scrubLogText(`${library}/b.mov`)).toBe("<path>");
      expect(hostRoots()).not.toBe(before);
      expect(hostRoots()).toContain(library);
    } finally {
      remove();
    }
    expect(hostRoots()).not.toContain(library);
    expect(scrubLogText(`${folder}/c.mov`)).toBe("<path> Disk/Shared Clips/c.mov");
  });

  test("a scrub reads a source only after a change it is told of, and keeps its folders when it fails (#697)", () => {
    const changed = rootsSignal();
    let reads = 0;
    let fail = false;
    let dirs = ["/Volumes/Count Disk/A"];
    const remove = addLogRootSource(() => {
      reads++;
      if (fail) throw new Error("closed");
      return dirs;
    }, changed.subscribe);
    try {
      for (let i = 0; i < 1000; i++) scrubLogText(`at /Volumes/Count Disk/A/x.mov and ${i}`);
      hostRoots();
      expect(reads).toBe(1);
      expect(scrubLogText("at /Volumes/Count Disk/A/x.mov")).toBe("at <path>");
      dirs = ["/Volumes/Count Disk/B"];
      changed.bump();
      changed.bump();
      for (let i = 0; i < 100; i++) scrubLogText("x");
      expect(reads).toBe(2);
      expect(scrubLogText("at /Volumes/Count Disk/B/x.mov")).toBe("at <path>");
      // A source that throws fails closed: its last folders stay roots.
      fail = true;
      changed.bump();
      expect(scrubLogText("at /Volumes/Count Disk/B/x.mov")).toBe("at <path>");
      expect(reads).toBe(3);
    } finally {
      remove();
    }
    // Taken out: its folders go, and a bump reaches it no more.
    expect(scrubLogText("at /Volumes/Count Disk/B/x.mov")).toBe("at <path> Disk/B/x.mov");
    changed.bump();
    scrubLogText("x");
    expect(reads).toBe(3);
  });

  test("a source's folder is resolved once while it stays a root; one that left is resolved anew (#761 review)", () => {
    const work = realpathSync(mkdtempSync(join(tmpdir(), "log-resolve-")));
    const [dir, other] = [join(work, "shoot"), join(work, "other")];
    mkdirSync(dir);
    mkdirSync(other);
    const changed = rootsSignal();
    let dirs = [dir];
    const remove = addLogRootSource(() => dirs, changed.subscribe);
    try {
      expect(hostRoots()).toContain(dir);
      // Replaced by a link while it stays a root: another source's change does not resolve it
      // again (a hung mount would block it), so its old form stays (the stated residual).
      rmSync(dir, { recursive: true });
      symlinkSync(other, dir, process.platform === "win32" ? "junction" : "dir");
      changed.bump();
      expect(hostRoots()).not.toContain(other);
      // Gone from the list, then back: resolved anew, to the link's target.
      dirs = [];
      changed.bump();
      expect(hostRoots()).not.toContain(dir);
      dirs = [dir];
      changed.bump();
      expect(hostRoots()).toContain(other);
      // A signal the source's own read fires is that read's change: no read again for it.
      const own = rootsSignal();
      let ownReads = 0;
      const remove2 = addLogRootSource(() => (ownReads++, own.bump(), []), own.subscribe);
      try {
        hostRoots();
        hostRoots();
        expect(ownReads).toBe(1);
        own.bump();
        hostRoots();
        expect(ownReads).toBe(2);
      } finally {
        remove2();
      }
    } finally {
      remove();
      rmSync(work, { recursive: true, force: true });
    }
  });

  test("a project's roots: the host's and its folder, the same array until either changes (#697)", () => {
    const dirs = new Map([["p1", "/Volumes/My Projects/Trip 2024"]]);
    const rootsOf = makeProjectRoots((id) => dirs.get(id));
    expect(rootsOf(undefined)).toBe(hostRoots());
    expect(rootsOf("p2")).toBe(hostRoots());
    // A folder that resolves is resolved once (a hung mount blocks a change, never a scrub); one
    // that does not (not mounted yet) is not kept, so it resolves once it is there.
    expect(bothForms(tmpdir())).toBe(bothForms(tmpdir()));
    expect(bothForms("/Volumes/My Projects/Trip 2024")).not.toBe(bothForms("/Volumes/My Projects/Trip 2024"));
    expect(bothForms("/Volumes/My Projects/Trip 2024")).toEqual(["/Volumes/My Projects/Trip 2024"]);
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
