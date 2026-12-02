# p8j-t8-manifest-content

Goal: 8J Task 8 (#882): `roles`, `prompts`, `skills` typed and validated in manifests (stacked on p8j-t7-role-schemas, #881).
Status: done and reviewed; waiting for #881 (T7) to land, then merge sp4c-edit-breadth, land submit (--lane l2 --task 882).
Next step: after #881 lands: merge origin/sp4c-edit-breadth, re-verify, land submit + wait, wt-done --into auto --rm target dir.
Blockers/questions: none.
Last verification: fin-plugin-api tests, clippy -D warnings, fmt ok; pnpm gates 60 of 62 (typecheck ok; 2 fail only on missing thorvg/libvpx submodules).
