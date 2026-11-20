// `agents.frames` (#359): whether rendered frames reach the model provider, `send` for the
// server and `projects.<id>` overriding it either way; default on. Read per use, and fail
// closed: anything unusable withholds (the owner's rule that a mistyped value never turns a
// privacy switch on), reported once through `readAgentSettings`.
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { afterEach, beforeEach, describe, expect, test } from "vitest";
import { framesOffAnywhere, framesPolicy, readAgentSettings } from "../src/agent/settings.ts";

let dir: string;
beforeEach(() => {
  dir = mkdtempSync(join(tmpdir(), "agent-frames-"));
});
afterEach(() => rmSync(dir, { recursive: true, force: true }));

const P = "01projectaaaaaaaaaaaaaaaaaa";
const Q = "01projectbbbbbbbbbbbbbbbbbb";
const writeRaw = (text: string) => writeFileSync(join(dir, "settings.json"), text);
const write = (agents: unknown) => writeRaw(JSON.stringify({ agents }));
const SEND = { send: true };
const OFF = { send: false, reason: "off" };
const INVALID = { send: false, reason: "invalid" };

describe("agents.frames", () => {
  test("default on: no file, no section, no key, an empty object", () => {
    expect(framesPolicy(dir, P)).toEqual(SEND);
    write({});
    expect(framesPolicy(dir, P)).toEqual(SEND);
    write({ frames: {} });
    expect(framesPolicy(dir, P)).toEqual(SEND);
    write({ frames: { send: true } });
    expect(framesPolicy(dir, P)).toEqual(SEND);
    expect(readAgentSettings(dir).error).toBeUndefined();
    expect(framesOffAnywhere(dir)).toBe(false);
  });

  test("send false withholds for every project; a project entry wins either way", () => {
    write({ frames: { send: false } });
    expect(framesPolicy(dir, P)).toEqual(OFF);
    expect(framesOffAnywhere(dir)).toBe(true);
    write({ frames: { send: false, projects: { [P]: true } } });
    expect(framesPolicy(dir, P)).toEqual(SEND);
    expect(framesPolicy(dir, Q)).toEqual(OFF);
    write({ frames: { projects: { [P]: false } } });
    expect(framesPolicy(dir, P)).toEqual(OFF);
    expect(framesPolicy(dir, Q)).toEqual(SEND);
    expect(framesOffAnywhere(dir)).toBe(true);
    expect(readAgentSettings(dir).error).toBeUndefined();
  });

  test("project ids compare case-insensitively", () => {
    write({ frames: { projects: { [P.toUpperCase()]: false } } });
    expect(framesPolicy(dir, P)).toEqual(OFF);
  });

  test("fails closed: an unusable file, agents, frames or projects withholds for every project", () => {
    for (const text of ["{", "[]", JSON.stringify({ agents: 3 }), JSON.stringify({ agents: { frames: "off" } }), JSON.stringify({ agents: { frames: { projects: [] } } })]) {
      writeRaw(text);
      expect(framesPolicy(dir, P), text).toEqual(INVALID);
      expect(framesOffAnywhere(dir), text).toBe(true);
    }
    write({ frames: { projects: [] } });
    expect(readAgentSettings(dir).error).toContain("agents.frames.projects");
  });

  test("a non-boolean send withholds except where a project names a boolean", () => {
    write({ frames: { send: "yes", projects: { [P]: true, [Q]: false } } });
    expect(framesPolicy(dir, P)).toEqual(SEND);
    expect(framesPolicy(dir, Q)).toEqual(OFF);
    expect(framesPolicy(dir, "01projectcccccccccccccccccc")).toEqual(INVALID);
    expect(readAgentSettings(dir).error).toContain("agents.frames.send must be true or false");
  });

  test("a non-boolean project entry withholds for that project only", () => {
    write({ frames: { projects: { [P]: "no" } } });
    expect(framesPolicy(dir, P)).toEqual(INVALID);
    expect(framesPolicy(dir, Q)).toEqual(SEND);
    expect(readAgentSettings(dir).error).toContain(`agents.frames.projects.${P} must be true or false`);
  });

  test("two entries for one project in different case are invalid for it, whatever their values", () => {
    for (const [a, b] of [[false, true], ["no", true], [true, true]] as const) {
      write({ frames: { send: false, projects: { [P]: a, [P.toUpperCase()]: b } } });
      expect(framesPolicy(dir, P), `${a} ${b}`).toEqual(INVALID);
      expect(readAgentSettings(dir).error).toContain(`agents.frames.projects names ${P} more than once`);
    }
  });
});
