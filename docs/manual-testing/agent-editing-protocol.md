# Manual test protocol: agents editing your own footage

The owner's checklist for testing Finisher's agents on videos they actually want to make (owner decision of 2026-11-17, plan 7H revision 2). One pass = one video, one or more editing jobs, each job one agent session. The point is to find what breaks and file it so agents can fix it; the eval harness (`pnpm eval`) only covers basic jobs.

Commands are as of 2026-11-17 on the integration branch; `fin <command> --help` and `finisherd help` show the current flags. Run `fin` from the project folder (or pass `--project <dir>`).

## 1. Before the session

- [ ] Server up: `finisherd status`.
- [ ] Harness ready: `finisherd agent providers`. The CLI you want (`claudeCode`, `codex`) shows **available** and **signed in** on your plan. Do not test with an API-key sign-in unless you mean to pay per token.
- [ ] Training capture for these sessions is your choice: `fin diagnostics consent training off` keeps your footage's sessions out of any training store.
- [ ] Project from your footage:
  - `fin project create <dir> --name "<name>"` (add `--rate 25` etc. to match your footage);
  - `fin asset add <file>` for each file;
  - transcripts and analysis as the product offers them at the time (after 8C: the transcript commands).
- [ ] Write the brief first, in a file (`brief.md`): what you want, as you would tell an editor. One job per brief (e.g. "remove the ums", "cut to 60 s keeping the answer about pricing", "captions for the whole thing").

## 2. Run one job

- [ ] Start: `finisherd agent start --project <dir> --harness claudeCode --prompt-file brief.md --title "<short job name>"` (or `--harness codex`). Note the session id it prints.
- [ ] Follow it: `finisherd agent watch <sessionId>`. Approval cards: `finisherd agent approve …` as the console prompts.
- [ ] Note how long it took, whether it asked you anything, and whether it stopped on its own.

## 3. Check the result

- [ ] What it changed: `fin log --branch <the session's branch>` (the branch is on `finisherd agent show <sessionId>`).
- [ ] How it worked: `finisherd agent show <sessionId> --nodes` (calls, `fin` errors and their codes, retries, undos).
- [ ] Look at it: `fin render --branch <branch>` (or a range with its start and end flags) and watch the export.
- [ ] Judge it against the brief, in four lines:
  - **Done?** yes / partly / no;
  - **Right?** what is wrong in the edit (a cut mid-word, a lost sentence, a caption overflowing, the wrong speaker…);
  - **Process:** errors it hit, loops, things it asked that it should have known;
  - **Would you keep it?** keep / fix by hand / redo.
- [ ] Undo it if you do not want it: `finisherd agent rollback <sessionId> --to-run 0`, or keep the branch for later.

## 4. File what you found

Findings go in `TASKS.md`, section **"Owner manual testing and eval findings"**, one line each. **The repo is public:** describe the job in your own words; no footage names, file paths, transcript text, prompts or people's names.

```text
- [ ] MT-<YYYY-MM-DD>-<n> [<claudeCode|codex>] <job in a few words>: <what went wrong> (codes: <fin error codes, if any>; severity: blocker|wrong|annoying). Evidence: archive/manual/<YYYY-MM-DD>/<n>/
```

- [ ] Evidence (local, git-ignored), in `archive/manual/<YYYY-MM-DD>/<n>/`:
  - `finisherd agent show <sessionId> --nodes --json > session.json`;
  - the `fin log` output as `log.txt`;
  - `brief.md` (a copy of the brief you gave);
  - `notes.md` with the four judgement lines and anything else;
  - the export, if small enough to keep.
- [ ] Things that worked well get one line too (`MT-… ok: <job>`), so a later change that breaks them is noticed.

## 5. After a fix

- [ ] An agent fixing a finding re-runs the same job on the same project (the evidence folder keeps the brief) and notes the result on the finding's line before ticking it.
- [ ] A finding that recurs, or that a fixture can reproduce, becomes an eval task (`evals/tasks/`, see `evals/README.md` once 7H is built), so the harness catches it next time.
