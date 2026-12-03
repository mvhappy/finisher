// The role and saved-prompt schemas live in Rust (8J Task 7; plugins-first-class §3.2 "Where the
// schemas live"): finisherd decodes both through fin-node, so the server and install validation
// refuse the same files for the same reasons, and the hash it records is fin-plugin-api's.
// The refusal corpus is `crates/fin-plugin-api/tests/fixtures/definitions-refused.json`, which
// the crate's own tests read too.
import { mkdtempSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";
import { canonicalSha256, parseRole, parseSavedPrompt } from "@finisher/fin-node";
import { describe, expect, it } from "vitest";
import { PROMPT_STRING_MAX } from "@finisher/contracts";
import { KNOWN_TOOLS, loadRoles } from "../src/agent/roles.ts";
import { loadPrompt } from "../src/agent/saved-prompts.ts";
import { AGENTS_PACK, BUNDLED_ROLES, PROMPTS_DIR as BUNDLED_DIR, ROLES_DIR } from "./support/agents-pack.ts";

const roleOf = (_pack: string | undefined, name: string) => BUNDLED_ROLES.get(name);

const CORPUS = new URL("../../../crates/fin-plugin-api/tests/fixtures/definitions-refused.json", import.meta.url);

type Doc = Record<string, unknown>;
interface Case { readonly kind: "role" | "prompt"; readonly text?: string; readonly patch?: Doc; readonly field: string; readonly reason: string }
const table = JSON.parse(readFileSync(CORPUS, "utf8")) as { base: { role: Doc; prompt: Doc }; cases: Case[] };

/** The case's file text: `text`, else the base with `patch` applied at the top level (`null` removes). */
function textOf(c: Case): string {
  if (c.text !== undefined) return c.text;
  const out: Doc = { ...table.base[c.kind] };
  for (const [k, v] of Object.entries(c.patch ?? {})) {
    if (v === null) delete out[k];
    else out[k] = v;
  }
  return JSON.stringify(out);
}

/** `v` as JSON with every object's members in reverse name order: another spelling of the same value. */
function reversedKeys(v: unknown): string {
  if (Array.isArray(v)) return `[ ${v.map(reversedKeys).join(" , ")} ]`;
  if (v !== null && typeof v === "object") {
    const keys = Object.keys(v).sort().reverse();
    return `{ ${keys.map((k) => `${JSON.stringify(k)} : ${reversedKeys((v as Doc)[k])}`).join(" , ")} }`;
  }
  return JSON.stringify(v);
}

const bundledFiles = (dir: URL): Array<[string, string]> =>
  readdirSync(dir).filter((f) => f.endsWith(".json")).sort().map((f) => [f, readFileSync(new URL(f, dir), "utf8")]);

function errorOf(f: () => unknown): { code?: string; details?: Record<string, unknown>; message?: string } {
  try {
    f();
  } catch (e) {
    return e as { code?: string; details?: Record<string, unknown> };
  }
  return {};
}

describe("role and saved-prompt schemas in Rust", () => {
  it("every_bundled_role_parses_in_rust", () => {
    const files = bundledFiles(ROLES_DIR);
    expect(files.length).toBe(7);
    for (const [file, text] of files) {
      const parsed = parseRole(text);
      expect(parsed.ok, file).toBe(true);
      if (parsed.ok) expect(`${parsed.definition.name}.json`).toBe(file);
    }
  });

  it("every_bundled_prompt_parses_in_rust", () => {
    const files = bundledFiles(BUNDLED_DIR);
    expect(files.length).toBeGreaterThan(0);
    for (const [file, text] of files) {
      const parsed = parseSavedPrompt(text);
      expect(parsed.ok, file).toBe(true);
      if (parsed.ok) expect(`${parsed.definition.name}.json`).toBe(file);
    }
  });

  // Both sides run the one Rust parser (fin-node's binding is how finisherd validates now); what this
  // pins is that the binding answers the crate's field and reason, and that finisherd's loaders carry
  // them unchanged into their errors (`ROLE_INVALID`, a prompt's `INVALID_REQUEST.problem`). A
  // prompt case reaches `loadPrompt` as a parsed value (as settings and project files do), so the
  // file-text cases (`notJson`, `duplicateKey`) are the binding's and the roles' only.
  it("ts_and_rust_refuse_the_same_corpus", () => {
    expect(table.cases.length).toBeGreaterThan(30);
    for (const c of table.cases) {
      const text = textOf(c);
      const label = `${c.kind} ${c.field} ${c.reason}`;
      // Rust, through the binding.
      const rust = c.kind === "role" ? parseRole(text) : parseSavedPrompt(text);
      expect(rust.ok, label).toBe(false);
      if (!rust.ok) expect({ field: rust.field, reason: rust.reason }, label).toEqual({ field: c.field, reason: c.reason });
      // finisherd's loaders, which refuse with the same field and reason.
      if (c.kind === "role") {
        const dir = mkdtempSync(join(tmpdir(), "fin-roles-rust-"));
        writeFileSync(join(dir, "editor.json"), text);
        const e = errorOf(() => loadRoles(pathToFileURL(`${dir}/`), AGENTS_PACK));
        expect(e.code, label).toBe("ROLE_INVALID");
        expect(e.details, label).toMatchObject({ file: "editor.json", field: c.field, reason: c.reason });
      } else {
        let raw: unknown;
        try {
          raw = JSON.parse(text);
        } catch {
          continue; // A file that is not JSON never reaches `loadPrompt` (the file reader says so).
        }
        const e = errorOf(() => loadPrompt(raw, "corpus", roleOf));
        expect(e.code, label).toBe("INVALID_REQUEST");
        expect(e.details, label).toMatchObject({ source: "corpus", field: c.field, problem: c.reason });
      }
    }
  });

  it("ts_and_rust_role_hash_equal", () => {
    for (const [file, text] of bundledFiles(ROLES_DIR)) {
      const role = BUNDLED_ROLES.get(file.replace(/\.json$/, ""))!;
      const parsed = parseRole(text);
      expect(parsed.ok && parsed.sha256, file).toBe(role.sha256);
      expect(role.sha256, file).toBe(canonicalSha256(text));
      const again = parseRole(reversedKeys(JSON.parse(text)));
      expect(again.ok && again.sha256, file).toBe(role.sha256);
    }
    for (const [file, text] of bundledFiles(BUNDLED_DIR)) {
      const parsed = parseSavedPrompt(text);
      expect(parsed.ok && parsed.sha256, file).toBe(canonicalSha256(text));
      const again = parseSavedPrompt(reversedKeys(JSON.parse(text)));
      expect(again.ok && again.sha256, file).toBe(parsed.ok && parsed.sha256);
    }
  });

  it("role_rule_default_id_refused", () => {
    const text = textOf({ kind: "role", patch: { rules: [{ id: "default.plugin-egress", effect: "ask", command: "plugin:*/x" }] }, field: "", reason: "" });
    const dir = mkdtempSync(join(tmpdir(), "fin-roles-rust-"));
    writeFileSync(join(dir, "editor.json"), text);
    const e = errorOf(() => loadRoles(pathToFileURL(`${dir}/`), AGENTS_PACK));
    expect(e).toMatchObject({ code: "ROLE_INVALID", details: { file: "editor.json", field: "rules[0].id", reason: "reservedId" } });
  });

  it("prompt_template_unknown_slot_refused", () => {
    const raw = { ...table.base.prompt, template: "Cut {{count}} clips of {{length}}." };
    const e = errorOf(() => loadPrompt(raw, "test", roleOf));
    expect(e).toMatchObject({ code: "INVALID_REQUEST", details: { field: "template", problem: "unknownSlot" } });
    expect(String(e.details?.reason)).toContain("{{length}}");
  });

  it("the TypeScript constants agree with the crate's (KNOWN_TOOLS, PROMPT_STRING_MAX)", () => {
    const role = (allow: string[]) => parseRole(textOf({ kind: "role", patch: { tools: { allow } }, field: "", reason: "" }));
    for (const t of KNOWN_TOOLS) expect(role([t]).ok, t).toBe(true);
    expect(role(["NotATool"]).ok).toBe(false);
    const prompt = (d: string) => parseSavedPrompt(textOf({ kind: "prompt", patch: { template: "{{n}}", params: [{ name: "n", type: "string", default: d }] }, field: "", reason: "" }));
    expect(prompt("x".repeat(PROMPT_STRING_MAX)).ok).toBe(true);
    expect(prompt("x".repeat(PROMPT_STRING_MAX + 1)).ok).toBe(false);
  });

  it("the bundled roles still load from the directory", () => {
    expect([...loadRoles(ROLES_DIR, AGENTS_PACK).keys()]).toEqual([...BUNDLED_ROLES.keys()]);
  });
});
