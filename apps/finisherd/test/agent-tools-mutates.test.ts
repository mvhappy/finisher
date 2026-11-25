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

  // 7G Task 14: a session renders (and looks and listens) through this tool; a render changes the
  // project folder and starts a job, so it runs alone and in order, while perception reads.
  test("render_is_not_parallel_read: a render is serial (isWrite from mutates, not write), look and listen are reads", () => {
    const render = commands.find((c) => c.name === "render")!;
    expect(render).toMatchObject({ write: false, mutates: true });
    for (const argv of [["render"], ["render", "--from", "0", "--to", "120", "--no-wait"], ["render", "--out", "x.mp4"], ["render", "--qa"], ["render", "--check"], ["render", "--dry-run"]]) {
      expect(isWrite("fin", { argv }, index), argv.join(" ")).toBe(true);
    }
    for (const argv of [["look", "--at", "1s"], ["look", "--at", "1s,2s", "--no-wait"], ["listen"], ["listen", "--from", "0", "--to", "5"]]) {
      expect(isWrite("fin", { argv }, index), argv.join(" ")).toBe(false);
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
