// The portable remembered path form (#687 P1, P4): `PortableCommand` is `RuleCommand`'s charset
// with exactly one leading root token (`${project}`, or `${workspace}` since P4, #671) in a tool
// rule's path argument; only `finisher.remembered.json`'s `portable` list holds it, and a listed
// rule may name one.
import { Schema } from "effect";
import { describe, expect, test } from "vitest";
import { AgentProjectTrustPayload, AgentRulesListSuccess, ListedRule, PORTABLE_PROJECT, PORTABLE_WORKSPACE, PortableCommand, portableRootIdOf, portableRootOf, PortableShape, portableSegmentRefused, portableTokenOf, RuleCommand, RuleLayer, RuleWhere } from "./rules.ts";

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
      "tool:Read(${library:x}/a.md)",
      "tool:Read(${other}/a.md)",
      "tool:Read(${folder:x}/a.md)",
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
    expect(decode({ ...base, command: "tool:Read(${workspace}/a.md)" }).command).toBe("tool:Read(${workspace}/a.md)");
    expect(() => decode({ ...base, command: "tool:Read(${other}/a.md)" })).toThrow();
  });
});

describe("the ${workspace} root (#687 P4, #671)", () => {
  test("a tool rule whose path argument starts with the one ${workspace} token; its root is told apart", () => {
    expect(PORTABLE_WORKSPACE).toBe("${workspace}");
    for (const c of ["tool:Read(${workspace}/docs/a.md)", "tool:workspace_read(${workspace}/a b.txt)", "tool:Write(${workspace}/x(1).txt)", "tool:Read(${workspace}/a/*.md)", "tool:Read(${workspace}/.env)", "tool:Read(${workspace}/..x/y)"]) {
      expect(is(c), c).toBe(true);
      expect(portableRootOf(c), c).toBe("workspace");
    }
    expect(portableRootOf("tool:Read(${project}/a.md)")).toBe("project");
    expect(portableRootOf("tool:mcp:x(${workspace}/a.md)")).toBe("workspace");
  });
  test("the token alone, above it, two tokens, a token not leading, mixed roots: refused", () => {
    for (const c of [
      "tool:Read(${workspace})",
      "tool:Read(${workspace}/)",
      "tool:Read(${workspace}/..)",
      "tool:Read(${workspace}/.)",
      "tool:Read(${workspace}/x/../..)",
      "tool:Read(${workspace}//x)",
      "tool:Read(${workspace}/x/)",
      "tool:Read(${workspace}/x.)",
      "tool:Read(${workspace}a.md)",
      "tool:Read(${workspace}/a/${workspace}/b)",
      "tool:Read(${workspace}/a/${project}/b)",
      "tool:Read(${project}/a/${workspace}/b)",
      "tool:Read(${workspace}${project}/a)",
      "tool:Read(docs/${workspace}/a.md)",
      "tool:Read(${Workspace}/a.md)",
      "tool:Read(${workspaces}/a.md)",
      "tool:Read(${work}/a.md)",
      `tool:Read(\${workspace}/${"a".repeat(200)})`,
    ]) {
      expect(is(c), c).toBe(false);
    }
  });
  test("refused segments under ${workspace}: a `:`, a Windows device name; the shape keeps them as refusedSegment", () => {
    const shape = Schema.is(PortableShape);
    for (const c of ["tool:Read(${workspace}/a:b)", "tool:Read(${workspace}/C:)", "tool:Read(${workspace}/NUL)", "tool:Read(${workspace}/docs/con.txt)", "tool:Read(${workspace}/LPT1/a.md)"]) {
      expect(is(c), c).toBe(false);
      expect(shape(c), c).toBe(true);
    }
  });
  test("RuleCommand refuses the token too", () => {
    expect(Schema.is(RuleCommand)("tool:Read(${workspace}/a.md)")).toBe(false);
  });
  test("old servers read a ${workspace} entry as invalid: the frozen P1 PortableCommand and the #751 PortableShape refuse it", () => {
    // Copied verbatim from 72d973e32 (P1 `PortableCommand`) and 363153775 (#751 `PortableShape`): the same pattern.
    const P1 = /^tool:[A-Za-z0-9_.:@-]+\(\$\{project\}(?:\/(?![. ]*(?:\/|\)$))[A-Za-z0-9_.:@*() -]*[A-Za-z0-9_:@*()-])+\)$/;
    const SHAPE_751 = /^tool:[A-Za-z0-9_.:@-]+\(\$\{project\}(?:\/(?![. ]*(?:\/|\)$))[A-Za-z0-9_.:@*() -]*[A-Za-z0-9_:@*()-])+\)$/;
    for (const c of ["tool:Read(${workspace}/docs/a.md)", "tool:workspace_read(${workspace}/a)", "tool:Read(${workspace}/a:b)", "tool:Write(${workspace}/x(1).txt)"]) {
      expect(P1.test(c), c).toBe(false);
      expect(SHAPE_751.test(c), c).toBe(false);
    }
    expect(P1.test("tool:Read(${project}/docs/a.md)")).toBe(true);
  });
});

describe("the ${folder:<id>} and ${library:<id>} roots (#687 P5)", () => {
  const F = "01hzx8k3q9v7m2n4p6r8s0t1w3";
  const L = "7zzzzzzzzzzzzzzzzzzzzzzzzz";
  const shape = Schema.is(PortableShape);
  test("a tool rule whose path argument starts with one root token naming a lower-case ULID; its root, id and token are told apart", () => {
    for (const [c, root, id] of [
      [`tool:Read(\${folder:${F}}/a.md)`, "folder", F],
      [`tool:Write(\${folder:${F}}/x/y(1).txt)`, "folder", F],
      [`tool:Read(\${library:${L}}/clips/a b.mov)`, "library", L],
      [`tool:mcp:x(\${library:${L}}/a)`, "library", L],
    ] as const) {
      expect(is(c), c).toBe(true);
      expect(portableRootOf(c), c).toBe(root);
      expect(portableRootIdOf(c), c).toBe(id);
      expect(portableTokenOf(c), c).toBe(`\${${root}:${id}}`);
    }
    expect(portableRootIdOf("tool:Read(${project}/a.md)")).toBeUndefined();
    expect(portableRootIdOf("tool:Read(${workspace}/a.md)")).toBeUndefined();
    expect(portableTokenOf("tool:Read(${project}/a.md)")).toBe("${project}");
    expect(portableTokenOf("tool:Read(${workspace}/a.md)")).toBe("${workspace}");
  });
  test("an upper-case, short, long or non-ULID id, another kind, a bare or second token, or a token not leading is refused (and is no shape)", () => {
    for (const c of [
      `tool:Read(\${folder:${F.toUpperCase()}}/a.md)`,
      `tool:Read(\${folder:${F.slice(1)}}/a.md)`,
      `tool:Read(\${folder:${F}0}/a.md)`,
      "tool:Read(${folder:81hzx8k3q9v7m2n4p6r8s0t1w3}/a.md)",
      "tool:Read(${folder:01hzx8k3q9v7m2n4p6r8s0t1wi}/a.md)",
      "tool:Read(${folder:01hzx8k3q9v7m2n4p6r8s0t1wl}/a.md)",
      "tool:Read(${folder:01hzx8k3q9v7m2n4p6r8s0t1wo}/a.md)",
      "tool:Read(${folder:01hzx8k3q9v7m2n4p6r8s0t1wu}/a.md)",
      "tool:Read(${folder:}/a.md)",
      "tool:Read(${folder}/a.md)",
      `tool:Read(\${disk:${F}}/a.md)`,
      `tool:Read(\${Folder:${F}}/a.md)`,
      `tool:Read(\${folder: ${F}}/a.md)`,
      `tool:Read(\${folder:${F}})`,
      `tool:Read(\${folder:${F}}/)`,
      `tool:Read(\${folder:${F}}/..)`,
      `tool:Read(\${folder:${F}}a.md)`,
      `tool:Read(\${folder:${F}}/a/\${library:${L}}/b)`,
      `tool:Read(\${folder:${F}}/a/\${project}/b)`,
      `tool:Read(\${project}/a/\${folder:${F}}/b)`,
      `tool:Read(\${library:${L}}\${folder:${F}}/a)`,
      `tool:Read(docs/\${folder:${F}}/a.md)`,
    ]) {
      expect(is(c), c).toBe(false);
      expect(shape(c), c).toBe(false);
    }
  });
  test("the token's ':' is no segment's: a ':' or a device name in a segment is refusedSegment, as under ${project}", () => {
    for (const c of [`tool:Read(\${folder:${F}}/a:b)`, `tool:Read(\${folder:${F}}/C:)`, `tool:Read(\${library:${L}}/NUL)`, `tool:Read(\${library:${L}}/docs/con.txt)`, `tool:Read(\${folder:${F}}/LPT1/a.md)`]) {
      expect(is(c), c).toBe(false);
      expect(shape(c), c).toBe(true);
    }
    expect(portableSegmentRefused(`folder:${F}`)).toBe(true);
  });
  test("RuleCommand refuses the tokens", () => {
    expect(Schema.is(RuleCommand)(`tool:Read(\${folder:${F}}/a.md)`)).toBe(false);
    expect(Schema.is(RuleCommand)(`tool:Read(\${library:${L}}/a.md)`)).toBe(false);
  });
  test("old servers read a root entry as invalid: the frozen P4 PortableShape refuses it", () => {
    // Copied verbatim from the P4 merge (458245c27): `PortableShape`'s pattern.
    const SHAPE_P4 = /^tool:[A-Za-z0-9_.:@-]+\(\$\{(?:project|workspace)\}(?:\/(?![. ]*(?:\/|\)$))[A-Za-z0-9_.:@*() -]*[A-Za-z0-9_:@*()-])+\)$/;
    for (const c of [`tool:Read(\${folder:${F}}/a.md)`, `tool:Read(\${library:${L}}/a.md)`, `tool:Read(\${folder:${F}}/a:b)`]) expect(SHAPE_P4.test(c), c).toBe(false);
    expect(SHAPE_P4.test("tool:Read(${workspace}/a.md)")).toBe(true);
  });
  test("a listed rule says why a root line applies to nothing here; the listing hashes the roots; the trust binds them", () => {
    const base = { id: "r", effect: "allow", command: `tool:Read(\${folder:${F}}/a.md)`, layer: "project", source: "finisher.remembered.json", createdAt: 1, applies: true };
    for (const rootState of ["unmapped", "changed"]) expect(Schema.decodeUnknownSync(ListedRule)({ ...base, rootState }).rootState).toBe(rootState);
    expect(() => Schema.decodeUnknownSync(ListedRule)({ ...base, rootState: "gone" })).toThrow();
    expect(Schema.decodeUnknownSync(ListedRule)({ ...base, rootPath: "/mnt/nas/clips" }).rootPath).toBe("/mnt/nas/clips");
    const hash = `sha256:${"a".repeat(64)}`;
    expect(Schema.decodeUnknownSync(AgentRulesListSuccess)({ rules: [], rootsHash: hash }).rootsHash).toBe(hash);
    expect(Schema.decodeUnknownSync(AgentProjectTrustPayload)({ projectId: "p", expectedHash: "none", expectedRootsHash: "none", challenge: "1234" }).expectedRootsHash).toBe("none");
  });
});

describe("the default layer and where.pluginHolds (8J Task 4)", () => {
  test("layer_order_tie_break_default_last: RuleLayer holds default, last", () => {
    expect(RuleLayer.literals).toEqual(["managed", "local", "project", "user", "role", "default"]);
  });
  test("pluginHolds_strict_decode: net and secrets, at least one, no other permission", () => {
    const decode = Schema.decodeUnknownSync(RuleWhere);
    expect(decode({ pluginHolds: ["net", "secrets"] })).toEqual({ pluginHolds: ["net", "secrets"] });
    expect(decode({ pluginHolds: ["secrets"] })).toEqual({ pluginHolds: ["secrets"] });
    for (const bad of [{ pluginHolds: ["fs"] }, { pluginHolds: [] }, { pluginHolds: "net" }, { pluginHolds: ["net", "net"] }]) {
      expect(() => decode(bad), JSON.stringify(bad)).toThrow();
    }
  });
});
