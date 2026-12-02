// A plugin command's description as an MCP tool shows it (8J Task 13, spec fc §6.3 M2, §3.14):
// the `en` texts of its title and its arguments' descriptions, scrubbed for a non-human caller
// (`agent`, `mcp`): every location `<path>`, every control, bidi, separator and tag character a
// space, the title cut at 120 characters and a description at 1 KiB; a person reads the text as
// the manifest wrote it. Validation already refuses such characters (`validate_command_text.rs`);
// this is the second wall, for a manifest an older host accepted.
import type { Principal } from "@finisher/contracts";
import type { PluginCommandInfo } from "@finisher/core-types";
import { describe, expect, test } from "vitest";
import { commandDescription, DESCRIPTION_MAX_BYTES, TITLE_MAX_CHARS } from "../src/plugins/command-names.ts";
import { dataScrubber } from "../src/plugins/host/command-data.ts";

const person = { kind: "console", human: true } as Pick<Principal, "kind">;
const agent = { kind: "agent", human: false } as Pick<Principal, "kind">;
const mcp = { kind: "mcp", human: false } as Pick<Principal, "kind">;

const info = (title: string, props: Record<string, unknown>): Pick<PluginCommandInfo, "title" | "args"> => ({
  title,
  args: { type: "object", properties: props, additionalProperties: false } as unknown as PluginCommandInfo["args"],
});
const catalogue = (en: Record<string, string>) => (key: string) => en[key];
const scrub = dataScrubber(["/srv/finisher/data"], "/home/o/film");

describe("a command's MCP description", () => {
  test("mcp_description_scrubbed", () => {
    const i = info("cmd.title", { count: { type: "integer", description: "cmd.count" }, box: { type: "object", properties: { deep: { type: "string", description: "cmd.deep" } } } });
    const en = catalogue({
      "cmd.title": "Tidy /srv/finisher/data/store/x.db now\u202e",
      "cmd.count": "How many\u001b[2J\u2028of C:\\Users\\o\\secret.txt",
      "cmd.deep": "tag \u{e0049}\u{e0067} text",
    });
    for (const caller of [agent, mcp]) {
      const text = commandDescription(i, en, caller, scrub);
      expect(text).not.toMatch(/[\u0000-\u0008\u000b-\u001f\u007f-\u009f\u2028\u2029\u202a-\u202e\u2066-\u2069\u{e0000}-\u{e007f}]/u);
      expect(text).not.toContain("/srv/finisher");
      expect(text).not.toContain("secret.txt");
      expect(text).toContain("Tidy <path> now");
      expect(text).toContain("count: How many");
      expect(text).toContain("box.deep: tag");
    }
    // A person reads the manifest's text as written.
    expect(commandDescription(i, en, person, scrub)).toContain("/srv/finisher/data/store/x.db");
  });

  test("a non-human caller's text is cut: a title at 120 characters, a description at 1 KiB", () => {
    const i = info("cmd.title", { n: { type: "integer", description: "cmd.n" } });
    const text = commandDescription(i, catalogue({ "cmd.title": "é".repeat(500), "cmd.n": "x".repeat(5000) }), agent, scrub);
    const [title, arg] = text.split("\n");
    expect([...title!]).toHaveLength(TITLE_MAX_CHARS);
    expect(Buffer.byteLength(arg!.replace(/^n: /, ""))).toBeLessThanOrEqual(DESCRIPTION_MAX_BYTES);
    expect(Buffer.byteLength(arg!)).toBeGreaterThan(1000);
  });

  test("a key without a text is named by the key, which is a token", () => {
    const i = info("cmd.title", { n: { type: "integer", description: "cmd.n" } });
    expect(commandDescription(i, catalogue({}), mcp, scrub)).toBe("cmd.title\nn: cmd.n");
  });

  test("an argument name that is no token is left out, for every caller", () => {
    const i = info("cmd.title", { "\u001b[2Jx": { type: "string", description: "cmd.x" }, ok: { type: "string", description: "cmd.ok" }, box: { type: "object", properties: { "a b": { type: "string", description: "cmd.ab" } } } });
    const en = catalogue({ "cmd.title": "T", "cmd.x": "bad", "cmd.ok": "fine", "cmd.ab": "bad too" });
    for (const caller of [agent, mcp, person]) {
      const text = commandDescription(i, en, caller, scrub);
      expect(text).not.toContain("\u001b");
      expect(text).not.toContain("a b");
      expect(text).toBe("T\nok: fine");
    }
  });

  test("a command with no arguments is its title", () => {
    expect(commandDescription(info("cmd.title", {}), catalogue({ "cmd.title": "Tidy" }), agent, scrub)).toBe("Tidy");
  });
});
