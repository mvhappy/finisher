// Registry names → tool names (arch D54, #325; agent spec §4.3): the gate of the mapping. The
// hash is a parameter (`@finisher/contracts` has none); these tests pass a lookup of the shared
// vectors, whose digests `crates/fin`'s `registry_names_tests.rs` checks against BLAKE3, so the
// two sides agree on the bytes without a native build here.
import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { describe, expect, test } from "vitest";
import { FinError } from "./errors.ts";
import { REGISTRY, type Registry } from "./registry.ts";
import { TOOL_NAME, TOOL_NAME_MAX, toolNameOf, toolTable } from "./tool-names.ts";
import vectorsJson from "./tool-names.vectors.json" with { type: "json" };

type Vector = { name: string; blake3: string; toolName: string };
const VECTORS: Vector[] = vectorsJson.vectors;
const BY_NAME = new Map(VECTORS.map((v) => [v.name, v.blake3]));

/** The vectors' digests; any other name gets a SHA-256 stand-in (only the form is under test). */
const hash = (bytes: Uint8Array): string => {
  const name = new TextDecoder().decode(bytes);
  return BY_NAME.get(name) ?? createHash("sha256").update(bytes).digest("hex");
};

const vector = (name: string): Vector => VECTORS.find((v) => v.name === name)!;

/** `plugin:<id>/<command>` for every command of the example plugins' manifests. */
function fixturePluginNames(): string[] {
  const root = join(import.meta.dirname, "../../../examples/plugins");
  return readdirSync(root).flatMap((dir) => {
    const m = JSON.parse(readFileSync(join(root, dir, "finisher-plugin.json"), "utf8"));
    return (m.contributes?.commands ?? []).map((c: { name: string }) => `plugin:${m.id}/${c.name}`);
  });
}

describe("toolNameOf", () => {
  test("the three forms: a built-in's id, a short plugin name, a hashed plugin name", () => {
    expect(toolNameOf("clip.insert", hash)).toBe("clip_insert");
    expect(toolNameOf("cherry-pick", hash)).toBe("cherry-pick");
    expect(toolNameOf("plugin:@example/rust-tools/trim-silence", hash)).toBe("x_example_rust-tools_trim-silence");
    const long = "plugin:@studio-tools/long-running-batch/export-everything";
    expect(toolNameOf(long, hash)).toBe(`x_studio-tools_long-running-_${vector(long).blake3.slice(0, 16)}`);
  });

  test("48 characters stay readable; 49 take the hash", () => {
    const at48 = "plugin:@abcdefghij/klmnopqrstuvwxyz/abcdefghijklmnopqr";
    const at49 = `${at48}s`;
    expect(toolNameOf(at48, hash)).toHaveLength(TOOL_NAME_MAX);
    expect(toolNameOf(at48, hash)).toBe("x_abcdefghij_klmnopqrstuvwxyz_abcdefghijklmnopqr");
    expect(toolNameOf(at49, hash)).toBe(`x_abcdefghij_klmnopqrstuvwxy_${vector(at49).blake3.slice(0, 16)}`);
    expect(toolNameOf(at49, hash)).toHaveLength(45);
  });

  test("a 26th character `_` is dropped, so the hashed form never holds `__` (44 characters)", () => {
    const n = "plugin:@abcdefghijklmnopqrstuvwxy/n/very-long-command-name-here";
    expect(toolNameOf(n, hash)).toBe(`x_abcdefghijklmnopqrstuvwxy_${vector(n).blake3.slice(0, 16)}`);
    expect(toolNameOf(n, hash)).toHaveLength(44);
  });

  test("two long plugin names sharing their first 26 characters differ", () => {
    const a = toolNameOf("plugin:@studio-tools/long-running-batch/export-everything", hash)!;
    const b = toolNameOf("plugin:@studio-tools/long-running-batch/export-everything-again", hash)!;
    expect(a.slice(0, 29)).toBe(b.slice(0, 29));
    expect(a).not.toBe(b);
  });

  test("the tool name comes from the id, so an alias or a rename keeps it", () => {
    const fixture: Registry = {
      version: 1,
      commands: [
        {
          name: "item.insert",
          id: "clip.place",
          toolName: "clip_place",
          aliases: [{ name: "clip.put", state: "live" }],
          group: "item",
          rpcs: [],
          identity: [],
          write: false,
          mutates: false,
          composable: false,
          argKinds: {},
        },
      ],
    };
    expect(toolNameOf("item.insert", hash, fixture)).toBe("clip_place");
    expect(toolNameOf("clip.put", hash, fixture)).toBe("clip_place");
  });

  test("a name that is neither a command nor a plugin command has none", () => {
    for (const n of ["tool:workspace_read", "rpc:tx.commit", "clip.nothing", "plugin:<id>/<command>", "plugin:@a/b"]) {
      expect(toolNameOf(n, hash)).toBeUndefined();
    }
  });

  test("a hash that is not lower-case hex is refused", () => {
    expect(() => toolNameOf("plugin:@abcdefghij/klmnopqrstuvwxyz/abcdefghijklmnopqrs", () => "NOT-HEX")).toThrow(/hex/);
  });

  test("the shared vectors", () => {
    expect(VECTORS.length).toBeGreaterThan(0);
    for (const v of VECTORS) {
      expect(v.blake3, v.name).toMatch(/^[0-9a-f]{64}$/);
      expect(toolNameOf(v.name, hash), v.name).toBe(v.toolName);
    }
  });

  test("no tool name, built-in or vector, holds `__` (a client's `mcp__<server>__<tool>` delimiter)", () => {
    const tools = [
      ...REGISTRY.commands.flatMap((c) => (c.toolName === undefined ? [] : [c.toolName])),
      ...VECTORS.map((v) => toolNameOf(v.name, hash)!),
      ...fixturePluginNames().map((n) => toolNameOf(n, hash)!),
    ];
    expect(tools.length).toBeGreaterThan(100);
    for (const t of tools) expect(t, t).not.toContain("__");
  });
});

describe("the exported registry", () => {
  test("every static row has a distinct tool name in the grammar, from its id; the pattern row has none", () => {
    const seen = new Map<string, string>();
    for (const c of REGISTRY.commands) {
      if (c.dynamic === true) {
        expect(c.toolName, c.name).toBeUndefined();
        continue;
      }
      expect(c.toolName, c.name).toBe(c.id.replaceAll(".", "_"));
      expect(c.toolName!, c.name).toMatch(TOOL_NAME);
      expect(c.toolName!.startsWith("x_"), c.name).toBe(false);
      expect(seen.get(c.toolName!), c.name).toBeUndefined();
      seen.set(c.toolName!, c.name);
    }
    expect(seen.size).toBeGreaterThan(100);
  });

  test("the example plugins' commands map into the grammar", () => {
    const names = fixturePluginNames();
    expect(names.length).toBeGreaterThan(0);
    for (const n of names) expect(toolNameOf(n, hash), n).toMatch(TOOL_NAME);
  });
});

describe("toolTable", () => {
  test("every built-in and the example plugins' commands: no collision, and the table reverses", () => {
    const names = [...REGISTRY.commands.filter((c) => c.dynamic !== true).map((c) => c.name), ...fixturePluginNames()];
    const table = toolTable(names, hash);
    expect(table.size).toBe(names.length);
    for (const n of names) expect(table.get(toolNameOf(n, hash)!)).toBe(n);
  });

  test("a constructed pair that collides is refused with both names", () => {
    // The short form of a plugin command named by another's hashed form.
    const long = "plugin:@abcdefghij/klmnopqrstuvwxyz/abcdefghijklmnopqrs";
    const forged = `plugin:@abcdefghij/klmnopqrstuvwxy/${vector(long).blake3.slice(0, 16)}`;
    expect(toolNameOf(forged, hash)).toBe(toolNameOf(long, hash));
    let thrown: unknown;
    try {
      toolTable(["clip.insert", long, forged], hash);
    } catch (e) {
      thrown = e;
    }
    expect(thrown).toBeInstanceOf(FinError);
    const err = thrown as FinError;
    expect(err.code).toBe("TOOL_NAME_COLLISION");
    expect(err.details).toEqual({ toolName: toolNameOf(long, hash), names: [long, forged] });
  });

  test("a command's alias is its command, not a collision", () => {
    const fixture: Registry = {
      version: 1,
      commands: [
        {
          name: "item.insert",
          id: "item.insert",
          toolName: "item_insert",
          aliases: [{ name: "clip.put", state: "live" }],
          group: "item",
          rpcs: [],
          identity: [],
          write: false,
          mutates: false,
          composable: false,
          argKinds: {},
        },
      ],
    };
    expect([...toolTable(["clip.put", "item.insert"], hash, fixture)]).toEqual([["item_insert", "item.insert"]]);
  });

  test("a name with no tool name is refused", () => {
    expect(() => toolTable(["clip.insert", "clip.nothing"], hash)).toThrow(/clip\.nothing/);
  });
});
