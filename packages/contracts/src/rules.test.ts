// The portable remembered path form (#687 P1): `PortableCommand` is `RuleCommand`'s charset with
// exactly one leading `${project}` root token in a tool rule's path argument; only
// `finisher.remembered.json`'s `portable` list holds it, and a listed rule may name one.
import { Schema } from "effect";
import { describe, expect, test } from "vitest";
import { ListedRule, PORTABLE_PROJECT, PortableCommand, PortableShape, portableSegmentRefused, RuleCommand } from "./rules.ts";

const is = Schema.is(PortableCommand);

describe("PortableCommand", () => {
  test("a tool rule whose path argument starts with the one ${project} token", () => {
    expect(PORTABLE_PROJECT).toBe("${project}");
    for (const c of ["tool:Read(${project}/docs/a.md)", "tool:apply_patch(${project}/src/a b.rs)", "tool:Write(${project}/x(1).txt)", "tool:Read(${project}/a/*.md)", "tool:NotebookEdit(${project}/n.ipynb)", "tool:Read(${project}/.env)", "tool:Read(${project}/..x/y)", "tool:Read(${project}/a/.b c)", "tool:Read(${project}/ a/b)"]) {
      expect(is(c), c).toBe(true);
    }
  });
  test("anything else is refused: no token, a token not leading, two tokens, another root, a bare token, past 200 characters", () => {
    for (const c of [
      "tool:Read(/data/a.md)",
      "tool:Read(docs/a.md)",
      "tool:Read(docs/${project}/a.md)",
      "tool:Read(${project}/a/${project}/b)",
      "tool:Read(${workspace}/a.md)",
      "tool:Read(${library:x}/a.md)",
      "tool:Read(${project}a.md)",
      "tool:Read(${project})",
      "tool:Read($HOME/a.md)",
      "tool:Read(${project}/a{b}.md)",
      "tool:Read(${project}/a$b.md)",
      "tool:Read(${project}/ä.md)",
      "${project}/a.md",
      "tool:(${project}/a.md)",
      "tool:Re{ad(${project}/a.md)",
      "render",
      "",
      // No segment that names the project or above it, no empty segment, no trailing `/` (review of d866b2132).
      "tool:Read(${project}/.)",
      "tool:Read(${project}/..)",
      "tool:Read(${project}/x/../..)",
      "tool:Read(${project}/x/./y)",
      "tool:Read(${project}/../etc/passwd)",
      "tool:Read(${project}//x)",
      "tool:Read(${project}/x/)",
      "tool:Read(${project}/)",
      // Segments of dots and spaces only, or ending in a dot or a space: trimmed or normalised
      // elsewhere (a path rule's text, Windows names), they name the project or another file (re-check of 4009ebf7d).
      "tool:Read(${project}/. )",
      "tool:Read(${project}/.. )",
      "tool:Read(${project}/x/.. /y)",
      "tool:Read(${project}/...)",
      "tool:Read(${project}/ )",
      "tool:Read(${project}/x.)",
      "tool:Read(${project}/x )",
      "tool:Read(${project}/x./y)",
      "tool:Read(${project}/x /y)",
      `tool:Read(\${project}/${"a".repeat(200)})`,
    ]) {
      expect(is(c), c).toBe(false);
    }
  });
  test("a `:` in a path segment is refused (Windows stream and drive spellings, #717); the tool name and RuleCommand keep it", () => {
    for (const c of ["tool:Read(${project}/a:b)", "tool:Read(${project}/C:)", "tool:Read(${project}/x/C:/y)", "tool:Read(${project}/a.md:zone)", "tool:Read(${project}/:)", "tool:Read(${project}/x/:y)"]) {
      expect(is(c), c).toBe(false);
    }
    expect(is("tool:mcp:x(${project}/a.md)")).toBe(true);
    expect(Schema.is(RuleCommand)("tool:Read(/data/a:b)")).toBe(true);
  });
  test("a Windows device name is refused in any segment, in any case, with or without an extension (#751)", () => {
    for (const seg of ["CON", "con", "Prn", "aux", "NUL", "nul", "COM1", "com9", "LPT1", "lpt9", "com0", "LPT0", "con.txt", "NUL.tar.gz", "Aux.md", "NUL .txt", "com1 .x"]) {
      for (const c of [`tool:Read(\${project}/${seg})`, `tool:Read(\${project}/docs/${seg})`, `tool:Read(\${project}/${seg}/a.md)`]) {
        expect(is(c), c).toBe(false);
        expect(portableSegmentRefused(seg), seg).toBe(true);
      }
    }
    for (const seg of ["console", "com10", "lpt00", "nul_", "aux-1", "connect.md", "xnul", "con_x.txt", "COM", "LPT"]) {
      expect(is(`tool:Read(\${project}/${seg})`), seg).toBe(true);
      expect(portableSegmentRefused(seg), seg).toBe(false);
    }
    expect(portableSegmentRefused("a:b")).toBe(true);
  });
  test("the shape accepts exactly the old form plus `:` in a segment; PortableCommand is the shape less the refused segments", () => {
    const shape = Schema.is(PortableShape);
    for (const c of ["tool:Read(${project}/a:b)", "tool:Read(${project}/C:)", "tool:Read(${project}/:)", "tool:Read(${project}/x/:y)", "tool:Read(${project}/NUL)", "tool:Read(${project}/docs/con.txt)", "tool:Read(${project}/docs/a.md)"]) {
      expect(shape(c), c).toBe(true);
    }
    for (const c of ["tool:Read(${project}/.)", "tool:Read(${project}/x/)", "tool:Read(${project}//x)", "tool:Read(${project}/x.)", "tool:Read(${project}/a{b})", "tool:Read(/data/a:b)", "tool:Read(${project}/a:)b)x", `tool:Read(\${project}/${"a".repeat(200)})`]) {
      expect(shape(c), c).toBe(false);
    }
  });
  test("RuleCommand still refuses the token: finisher.rules.json and agent.rules.add are unchanged", () => {
    expect(Schema.is(RuleCommand)("tool:Read(${project}/a.md)")).toBe(false);
  });
  test("a listed rule may name a portable command or a rule command", () => {
    const base = { id: "r1", effect: "allow", layer: "project", source: "finisher.remembered.json", createdAt: 0, applies: true };
    const decode = Schema.decodeUnknownSync(ListedRule);
    expect(decode({ ...base, command: "tool:Read(${project}/docs/a.md)" }).command).toBe("tool:Read(${project}/docs/a.md)");
    expect(decode({ ...base, command: "render" }).command).toBe("render");
    expect(() => decode({ ...base, command: "tool:Read(${workspace}/a.md)" })).toThrow();
  });
});
