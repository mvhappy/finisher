// #531: what a plugin writes to the server log names no folder, whatever its delimiters or
// spaces: the host's known roots go whole, and a path run opened by a bracket or a quote
// extends to its closer.
import { homedir, tmpdir } from "node:os";
import { describe, expect, test } from "vitest";
import { addLogRoots, scrubLogText } from "../src/plugins/host/log.ts";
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
