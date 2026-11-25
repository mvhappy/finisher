// Runs pnpm and other `.cmd` tools (npm) the same way on every OS (#738, #764). On Windows `pnpm`
// is `pnpm.cmd`, which only a shell runs, and the shell joins a command line unquoted: here each argument is quoted for cmd.exe and
// for the argument parser `pnpm.cmd` hands the line to, and the line goes to the shell whole,
// with no argument list (Node warns DEP0190 for arguments with `shell: true`). Node and cargo
// steps never need this: run them with `spawnSync` and no shell. Not handled: a `%NAME%` inside
// an argument, which cmd.exe expands even within quotes.
import { spawnSync } from "node:child_process";

/** `a` as one argument of a cmd.exe command line: quoted when it holds a space or a shell character. */
export function shellArg(a) {
  if (a !== "" && !/[\s&|<>^()"%]/.test(a)) return a;
  // A quote inside is doubled (cmd.exe's quote state stays in step); backslashes right before a
  // quote, the closing one included, are doubled so the parser keeps them as backslashes.
  const body = a.replace(/(\\*)"/g, '$1$1""').replace(/(\\+)$/, "$1$1");
  return `"${body}"`;
}

/**
 * `spawnSync`'s arguments for a `.cmd` tool (`pnpm`, `npm`): `[tool, args, options]`, or on
 * Windows one quoted command line through the shell with no argument list.
 */
export function cmdLine(tool, args, options = {}, platform = process.platform) {
  if (platform !== "win32") return [tool, args, options];
  return [[tool, ...args.map(shellArg)].join(" "), [], { ...options, shell: true }];
}

/** `spawnSync("pnpm", args, options)`, through the shell on Windows only, its arguments quoted. */
export function pnpmSync(args, options = {}) {
  return spawnSync(...cmdLine("pnpm", args, options));
}
