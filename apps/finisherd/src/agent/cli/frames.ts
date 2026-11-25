// Frames withheld from a CLI session (#365; agent spec §4.4–§4.6): with the owner's
// `agents.frames` off for the session's project (`settings.ts` `framesPolicy`, read at each
// process start), the CLI's own image read of frame files is turned off and the model is told
// why, with the built-in loop's reason (`FRAMES_WITHHELD_WHY`).
//
// - **Claude Code** (`claudeFrameRules`): settings `permissions.deny` rules denying `Read` of the
//   image types its `Read` shows as images (`IMAGE_EXTENSIONS`, lower and upper case) under the
//   session's workspace and its `shared/` sibling, each spelling of the workspace (as given, as
//   resolved). A `deny` rule is decided before auto mode's classifier and outranks any `allow`,
//   and the CLI applies `Read` rules to its other file-reading tools (`Glob`, `Grep`). Claude
//   Code 2.1.332 also merges `Read` deny rules into its own Bash sandbox's `denyRead` (its
//   settings schema says so); on Linux it says glob rules "may be ignored" there, so the shell is
//   not counted on. Paths are written as the CLI matches them: `//` and the absolute path; on
//   Windows `//c/…` (its normalisation: drive letter in lower case, forward slashes). A
//   parenthesis is written `[(]`/`[)]` (the CLI's own hint for a literal one) and each glob
//   character as a one-character class. A path the rules cannot spell (relative, `.`/`..`, a
//   control character, a POSIX backslash, a Windows UNC path, whose matching form is not known)
//   refuses the instance: fail closed.
// - **Codex**: `view_image` is `--disable`d whatever the pin's row says (`codex/launch.ts`), and
//   the instance check reads it back off.
// - **Not covered** (spec §4.4 residuals): the CLI's shell can still print an image's bytes
//   (`base64`, `cat`) into the conversation, and in auto mode a call the CLI approves itself
//   never reaches Finisher; the user's own MCP servers, skills and plugins may show images.
import { posix, win32 } from "node:path";
import { finError } from "../../errors.ts";
import { FRAMES_WITHHELD_WHY } from "../builtin/tool-images.ts";

/** What a CLI session whose frames are withheld is told, after its role prompt. */
export const FRAMES_CLI_NOTE = `No rendered frame is shown to you in this session: ${FRAMES_WITHHELD_WHY} Reading frame images (fin look's PNGs) is turned off; do not open them another way (the shell included).`;

/** `system` with the note after it. */
export const withFramesNote = (system: string): string => (system === "" ? FRAMES_CLI_NOTE : `${system}\n\n${FRAMES_CLI_NOTE}`);

/** The file types Claude Code's `Read` shows as images (its own set, 2.1.332); `fin look` writes `png`. */
export const IMAGE_EXTENSIONS = ["png", "jpg", "jpeg", "gif", "webp"] as const;

const unwritable = (why: string) =>
  finError(
    "PROVIDER_UNAVAILABLE",
    `frames are withheld for this project and Claude Code's image reads cannot be denied for its workspace (${why})`,
    { harness: "claudeCode", reason: "framesRuleUnwritable" },
    "move the project to a local folder whose path has no backslash or control character, or let frames reach the provider for this project (agents.frames.projects)",
  );

/** Each glob or rule character as a literal (module docs). */
const literal = (s: string): string => s.replace(/[()[*?{}]/g, (c) => `[${c}]`);

/** `dir` (absolute) as the rule's path: `//` and its absolute path, the CLI's form. Throws `unwritable`. */
function rulePath(dir: string, os: NodeJS.Platform): string {
  if (/\p{Cc}/u.test(dir)) throw unwritable("a control character in its path");
  let segs: string[];
  if (os === "win32") {
    if (/^[\\/]{2}/.test(dir)) throw unwritable("a network (UNC) path");
    const m = /^([A-Za-z]):[\\/](.*)$/.exec(dir);
    if (m === null) throw unwritable("not an absolute path");
    segs = [m[1]!.toLowerCase(), ...m[2]!.split(/[\\/]+/)];
  } else {
    if (!posix.isAbsolute(dir)) throw unwritable("not an absolute path");
    if (dir.includes("\\")) throw unwritable("a backslash in its path");
    segs = dir.split("/");
  }
  segs = segs.filter((s) => s !== "");
  if (segs.some((s) => s === "." || s === "..")) throw unwritable("a . or .. in its path");
  return `//${segs.map(literal).join("/")}`;
}

/**
 * The `permissions.deny` rules for a session whose frames are withheld (module docs): for each
 * spelling of its workspace, that folder and its `shared/` sibling, every image type. Throws
 * `PROVIDER_UNAVAILABLE` (`framesRuleUnwritable`) for a path the rules cannot spell or none.
 */
export function claudeFrameRules(workspaces: readonly string[], os: NodeJS.Platform): string[] {
  if (workspaces.length === 0) throw unwritable("no workspace");
  const path = os === "win32" ? win32 : posix;
  const rules = new Set<string>();
  for (const ws of workspaces) {
    for (const dir of [ws, path.join(path.dirname(ws), "shared")]) {
      const root = rulePath(dir, os);
      for (const ext of IMAGE_EXTENSIONS) for (const e of [ext, ext.toUpperCase()]) rules.add(`Read(${root}/**/*.${e})`);
    }
  }
  return [...rules];
}
