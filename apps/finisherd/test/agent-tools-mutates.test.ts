// The registry's `mutates` flag is what the built-in loop reads (readiness audit CLI-4, D4):
// `write` means "a project write", so job cancel, agent stop, project rebuild or render (no
// project writes, but they change something) ran in parallel as reads. Every registry command
// that mutates is now run alone, in order; every one that does not stays a read.
import { REGISTRY } from "@finisher/contracts/registry";
import { describe, expect, test } from "vitest";
import { FinIndex } from "../src/agent/builtin/fin-tool.ts";
import { isWrite } from "../src/agent/builtin/tools.ts";

const commands = REGISTRY.commands.filter((c) => c.dynamic !== true);
const index = new FinIndex(commands.map((c) => ({ name: c.name, write: c.write, mutates: c.mutates, paths: [] })), [{ long: "--dry-run", values: 0 }]);

describe("isWrite reads the registry's mutates flag (CLI-4)", () => {
  test("every project write mutates", () => {
    for (const c of commands) if (c.write) expect(c.mutates, c.name).toBe(true);
  });

  test("the audit's commands mutate though they are no project writes", () => {
    for (const name of ["job.cancel", "agent.stop", "project.rebuild", "render", "agent.spawn", "library.scan", "cache.gc"]) {
      const c = commands.find((x) => x.name === name);
      expect(c, name).toMatchObject({ write: false, mutates: true });
    }
  });

  test("every registry command is a write exactly when it mutates", () => {
    for (const c of commands) {
      const argv = c.name.split(".");
      expect(isWrite("fin", { argv }, index), c.name).toBe(c.mutates);
    }
  });

  test("a dry run makes only a project write a read", () => {
    expect(isWrite("fin", { argv: ["clip", "trim", "--dry-run"] }, index)).toBe(false);
    expect(isWrite("fin", { argv: ["render", "--dry-run"] }, index)).toBe(true);
    expect(isWrite("fin", { argv: ["job", "cancel", "--dry-run"] }, index)).toBe(true);
  });

  test("an older fin with no mutates flag reads write as before", () => {
    const old = new FinIndex([{ name: "view", write: false, paths: [] }, { name: "item.trim", write: true, paths: [] }]);
    expect(isWrite("fin", { argv: ["view"] }, old)).toBe(false);
    expect(isWrite("fin", { argv: ["item", "trim"] }, old)).toBe(true);
  });
});
