# fu-740-typed-outputs

## Goal
Gitea #740: type what the output-conventions check skipped, the stored boundary, `openObjects`
and `elements` everywhere; with #771 (owner ruling 2026-11-25): the media results' clashing keys
renamed in the second sanctioned pre-release pass, the node payload's stored keys marked stored,
the payload check strict in tests only.

## Status
- Done (#740): stored boundary, fin and RPC typing, switches on, node payload by kind, docs.
- Done (#771, local branch fu-771-renames): renames at the wire, mirrors, `STORED_KEYS`,
  strict-only payload check, allow-list down to the three open objects, approvals removed.
- Not pushed: Gitea rejected the git and API token (git push and `gt` fail).

## Next step
- Push fu-740-typed-outputs and fu-771-renames to home once Gitea auth works again.
- Coordinator: review and land fu-771-renames; close #771 and #740 after the merge.

## Blockers/questions
- Coordinator: `library.file stages[].version` is a string (catalogue `TEXT`), so it was typed,
  not renamed to `stageVersion`; confirm.
- Coordinator: the #771 key names were chosen here (issue body unreadable); confirm them.

## Last verification
- See the fu-771-renames report (commands and outcomes).
