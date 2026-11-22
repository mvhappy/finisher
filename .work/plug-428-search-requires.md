# plug-428-search-requires

- Goal: #428 the signed TargetCustom carries `requires`; registry search marks packages this host would refuse (plan Task 10).
- Status: implemented; Codex review: 2 blockers fixed, re-checked (no blockers). Full set pending (load-gated).
- Next step: act on the review; land.
- Blockers/questions: none.
- Last verification: targeted cargo tests (fin-registry, fin-plugin-api, fin-plugin-cli, fin-node) pass; clippy clean; console vitest 21/21, registries 14/14; typecheck, generated types, file size ok. fin cli_apply apply_dry_run_head_moved_before_plan failed (unrelated, to check against base).
