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

Each finding goes in its own Gitea issue: a one-line title, and the finding as the body. **The repo is public:** describe the job in your own words; no footage names, file paths, transcript text, prompts or people's names.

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
- [ ] A finding that recurs, or that a fixture can reproduce, becomes an eval task (below), so the harness catches it next time.

## 6. Turn a finding into an eval task

Only a finding a task can state: a brief, a starting project the setup can build (generated media, or a fixture in `evals/fixtures.json`), and a final state that a check can tell right from wrong. Judgement calls ("looks off") stay manual.

- [ ] Write `evals/tasks/<new>/task.json` and `README.md` as `evals/README.md` ("Writing a task") describes. `catches` names the failure mode in general terms, never your footage, and no other task may name the same one. No footage, prompt text, file paths or people's names go in a tracked file.
- [ ] Prove it: `pnpm eval check --task <new>`. The oracle (a scripted solution) must pass every required check and the null solution (no edits) must fail at least one, so the check reproduces the finding and a fix can satisfy it. Fix the task until it passes; nothing runs on a subscription.
- [ ] Commit the task and name it on the finding's line (`eval: <new>`).

## 7. Before closing a finding

For a finding fixed in `fin` (its commands, errors or guidance), check the fix against the earlier eval run instead of one lucky session:

- [ ] Build the candidate `fin`, then run the tasks with it on the CLI the finding came from: `pnpm eval run --cli <claude> --fin <path> --only <task> …` (`pnpm eval plan` with the same options first shows the sessions it would use; `run` asks to proceed). It runs on your plan and counts against the session caps (`packages/eval/README.md`, "The guard"). Note the run id it prints.
- [ ] Compare with a run from before the fix: `pnpm eval report <newRunId> --against <runId>`. Closing needs the finding's task `pass` (marked `fixed`) and no task marked `broke`. A flip on one model-driven task can be noise: repeat that task once (`pnpm eval run … --only <task>`, under a new run id) before believing it.
- [ ] Put the two run ids on the finding's line, then tick it.
