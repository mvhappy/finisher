// Every `fin …` invocation finisherd writes into a string (its errors' fixes, its notes) names a
// real `fin` command (readiness audit CLI-5): `fin job wait <job>` did not exist (it is `fin
// wait`). Words that start no registry command (`fin and finisherd`, `fin tool`) are prose.
import { readdirSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { REGISTRY } from "@finisher/contracts/registry";
import { expect, test } from "vitest";

const SRC = fileURLToPath(new URL("../src/", import.meta.url));
const NAMES = new Set(REGISTRY.commands.filter((c) => c.dynamic !== true).map((c) => c.name));
const FIRST = new Set([...NAMES].map((n) => n.split(".")[0]));

function* files(dir: string): Generator<string> {
  for (const e of readdirSync(dir, { withFileTypes: true })) {
    const p = join(dir, e.name);
    if (e.isDirectory()) yield* files(p);
    else if (e.name.endsWith(".ts") && !p.includes("/generated/")) yield p;
  }
}

/** The `fin <words>` of every string literal in `text` (comments are skipped). */
function invocations(text: string): string[][] {
  const out: string[][] = [];
  const code = text.replace(/^\s*\/\/.*$/gm, "").replace(/\/\*[\s\S]*?\*\//g, "");
  for (const lit of code.match(/"(?:[^"\\\n]|\\.)*"|'(?:[^'\\\n]|\\.)*'|`(?:[^`\\]|\\.)*`/g) ?? []) {
    for (const m of lit.matchAll(/\bfin((?: [a-z][a-z-]*)+)/g)) out.push((m[1] as string).trim().split(" "));
  }
  return out;
}

test("every fin invocation in finisherd's strings names a registry command", () => {
  const bad: string[] = [];
  let checked = 0;
  for (const file of files(SRC)) {
    for (const words of invocations(readFileSync(file, "utf8"))) {
      if (!FIRST.has(words[0] as string)) continue;
      checked++;
      const named = words.some((_, k) => NAMES.has(words.slice(0, k + 1).join(".")));
      if (!named) bad.push(`${file.slice(SRC.length)}: fin ${words.join(" ")}`);
    }
  }
  expect(bad).toEqual([]);
  expect(checked).toBeGreaterThan(30);
});

test("the check catches the old spelling", () => {
  const words = invocations('"the listen keeps running: fin job wait <job>"')[0] as string[];
  expect(words.some((_, k) => NAMES.has(words.slice(0, k + 1).join(".")))).toBe(false);
});
