// Finisher's copy of Codex's known-safe commands (plan 7E AM-17, Q4(a); built in Task 9S): the
// commands Codex runs in manual mode (`read-only` + `untrusted`) without asking, so that the
// backstop (AM-4(iii), Task 10) records such a completion as an `approval` node `by: "harness"`
// instead of killing the instance as stray.
//
// **Vendored from the pinned 0.167.0 source** (github.com/openai/codex, tag `rust-v0.167.0`,
// Apache-2.0; `THIRD_PARTY_NOTICES.md`, "OpenAI Codex CLI 0.167.0"): that version has **no**
// built-in known-safe list. A command no exec-policy rule matches prompts under `untrusted`
// whatever it is (`codex-rs/core/src/exec_policy.rs`,
// `render_decision_for_unmatched_command_for_platform`: `AskForApproval::UnlessTrusted =>
// Decision::Prompt`; its tests show `echo hello` and a `bash -lc` script prompting). The only
// commands that run unasked there are those a user's own exec-policy rule allows (`~/.codex/rules`,
// a trusted project's rules), which Finisher cannot see; and such an allow also runs the command
// outside the sandbox when every segment matches (`ExecApprovalRequirement::Skip
// {bypass_sandbox}`). Finisher therefore treats nothing as known-safe on 0.167.0: such a
// completion in manual mode is stray (notice, turn failed, instance killed), never recorded as
// allowed. TODO(7E Task 0): confirm on a signed-in run; a re-pin re-reads the source.
//
// **It fails closed:** a command it cannot classify is not safe. A shell wrapper (`bash -lc`,
// `sh -c`, `zsh -lc` …) is not safe either: parsing its script (Codex's rule for scripts: split on
// `&&`, `||`, `;`, `|` into plain words, each part itself known-safe) would go through
// `cli/shell-words.ts`, and is built only when a pin brings a list (TODO(7E re-pin)).

/** The 0.167.0 pin's built-in known-safe programs: none (module docs). */
export const KNOWN_SAFE_0167: ReadonlySet<string> = new Set();

/**
 * A classifier over `list`: an argv whose program, as a bare name, is listed. **At the re-pin
 * that brings a list, this must become argument-aware** (as Codex's own rules are: `git status`
 * may be safe where `git push` is not, `find` without `-exec`/`-delete`, `sed` without `-i`), with a
 * test table from that pin's source; matching the program name alone would be too wide.
 */
export function knownSafeWith(list: ReadonlySet<string>): (argv: readonly string[]) => boolean {
  return (argv) => {
    const program = argv[0];
    if (program === undefined || program.trim() === "" || program !== program.trim()) return false;
    // A path is not a bare name: it may be anything (`/tmp/ls`).
    if (/[\\/]/.test(program)) return false;
    // A shell wrapper's script is not parsed (module docs): never safe.
    if (/^(?:ba|z|da|k)?sh$/.test(program)) return false;
    return list.has(program);
  };
}

/** Whether Codex 0.167.0 runs `argv` unasked under `untrusted` by its own list: never (module docs). */
export const isKnownSafe: (argv: readonly string[]) => boolean = knownSafeWith(KNOWN_SAFE_0167);
