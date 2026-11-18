// `pnpm eval plan|run|resume|report|check|fixtures` (plan 7H). The commands land task by task;
// until one does it exits 1 and names the task that builds it.
import { fileURLToPath } from "node:url";

/** Each command, what it does and the plan 7H task that builds it. */
export const COMMANDS = {
  plan: { about: "print what a run would do: tasks x CLIs, sign-in checks, session budget", task: 8 },
  run: { about: "run the tasks (--cli claude|codex|local|fake, --only, --repeat, --against, --fin <path>)", task: 7 },
  resume: { about: "continue a run without re-running scored work: resume <runId>", task: 7 },
  report: { about: "write the per-task report of a run (--against <runId>)", task: 5 },
  check: { about: "validate tasks: schema, fixtures, oracle and null solution (--task <id>)", task: 11 },
  fixtures: { about: "list, fetch and verify the fixture cache", task: 2 },
} as const;

type Command = keyof typeof COMMANDS;

export const USAGE = `usage: pnpm eval <command> [options]

commands:
${(Object.keys(COMMANDS) as Command[]).map((c) => `  ${c.padEnd(9)}${COMMANDS[c].about}`).join("\n")}

Results go under archive/evals/ (git-ignored). See evals/README.md.
`;

/** Runs the CLI; the returned number is the exit code. */
export function main(argv: readonly string[], out: { log(s: string): void; error(s: string): void }): number {
  const [cmd] = argv;
  if (cmd === undefined || cmd === "help" || cmd === "--help" || cmd === "-h") {
    out.log(USAGE.trimEnd());
    return 0;
  }
  if (!Object.hasOwn(COMMANDS, cmd)) {
    out.error(`eval: unknown command \`${cmd}\`\n${USAGE.trimEnd()}`);
    return 2;
  }
  out.error(`eval ${cmd}: not implemented yet (plan 7H Task ${COMMANDS[cmd as Command].task})`);
  return 1;
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  process.exitCode = main(process.argv.slice(2), console);
}
