// Frames withheld from a CLI session (#365; agent spec §4.4–§4.6): with the owner's
// `agents.frames` off for the session's project (`settings.ts` `framesPolicy`, read at each
// process start), the CLI's own image read of frame files is turned off and the model is told
// why, with the built-in loop's reason (`FRAMES_WITHHELD_WHY`).
//
// - **Claude Code** (`claudeFrameRules`): settings `permissions.deny` rules denying `Read` of the
//   image types its `Read` shows as images (`IMAGE_EXTENSIONS`; its matcher ignores case and
//   `Read` lower-cases the extension, so one spelling each) anywhere under the project's
//   `workspace/` (every session's folder and `shared/`: an agent may read another session's
//   workspace, spec §5.6) for each spelling of it (as given, as resolved, each in NFC and NFD),
//   under the sandbox's resolved `shared/` (it may be a link elsewhere), and under server data's
//   held-frames root (`media/held-frames.ts`: where a withheld project's looks go since the owner's
//   decision of 2026-11-26; outside every agent root already, the rules are defence in depth). A `deny` rule is
//   decided before auto mode's classifier and outranks any `allow`, and the CLI applies `Read`
//   rules to its other file-reading tools (`Glob`, `Grep`). Claude Code 2.1.332 also merges
//   `Read` deny rules into its own Bash sandbox's `denyRead` (its settings schema says so); on
//   Linux it says glob rules "may be ignored" there, so the shell is not counted on. Paths are
//   written as the CLI matches them (`rule-path.ts`); a path the rules cannot spell (the CLI's cwd
//   is the resolved one, so a drive-letter rule alone would leave its relative reads open)
//   refuses the instance: fail closed.
// - **Codex**: `view_image` is `--disable`d whatever the pin's row says (`codex/launch.ts`), and
//   the instance check reads it back off.
// - **Best effort** (owner decision 2026-11-26): enforced only for the built-in agent; an OS
//   read denial of the frame folders comes with the agent sandbox. Meanwhile a withheld project's
//   looks go to server data (`media/held-frames.ts`) and an agent's `fin look --out` is refused.
// - **Not covered** (spec §4.4 residuals): the CLI's shell can still print an image's bytes
//   (`base64`, `cat`) into the conversation, and in auto mode a call the CLI approves itself
//   never reaches Finisher; an image read before frames were withheld is replayed on resume;
//   managed settings can override the rules; the user's own MCP servers, skills and plugins may
//   show images.
import { posix, win32 } from "node:path";
import { finError } from "../../errors.ts";
import { FRAMES_WITHHELD_WHY } from "../builtin/tool-images.ts";
import { rulePathOf } from "./rule-path.ts";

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
    "move the project to a local folder (on Windows, a drive that is not a network share; elsewhere, a path with no backslash or control character), or let frames reach the provider for this project (agents.frames.projects)",
  );

/** `dir` (absolute) as the rule's path (`rule-path.ts`). Throws `unwritable`. */
function rulePath(dir: string, os: NodeJS.Platform): string {
  const r = rulePathOf(dir, os);
  if ("why" in r) throw unwritable(r.why);
  return r.path;
}

/** The folders a session's frame rules cover: its session workspace's spellings and the resolved `shared/`. */
export interface FrameFolders {
  /** `workspace/<sessionId>` as given and as resolved: the rules cover each one's parent, `workspace/`. */
  readonly workspaces: readonly string[];
  /** `workspace/shared` resolved (`SessionSandbox.shared`). */
  readonly shared?: string;
  /** Server data's held-frames root (`media/held-frames.ts` `heldFramesRoot`), each spelling (#365). */
  readonly held?: readonly string[];
}

/**
 * The `permissions.deny` rules for a session whose frames are withheld (module docs): every
 * image type under each spelling of `workspace/`, under the resolved `shared/` and under the
 * held-frames root. Throws
 * `PROVIDER_UNAVAILABLE` (`framesRuleUnwritable`) for a path the rules cannot spell, or none.
 */
export function claudeFrameRules(f: FrameFolders, os: NodeJS.Platform): string[] {
  if (f.workspaces.length === 0) throw unwritable("no workspace");
  const path = os === "win32" ? win32 : posix;
  const dirs = [...f.workspaces.map((ws) => path.dirname(path.normalize(ws))), ...(f.shared === undefined ? [] : [f.shared]), ...(f.held ?? [])];
  // A `.`/`..` as given is refused before `normalize` could drop it.
  for (const ws of f.workspaces) rulePath(ws, os);
  const rules = new Set<string>();
  for (const dir of dirs.flatMap((d) => [d.normalize("NFC"), d.normalize("NFD")])) {
    const root = rulePath(dir, os);
    for (const ext of IMAGE_EXTENSIONS) rules.add(`Read(${root}/**/*.${ext})`);
  }
  return [...rules];
}
