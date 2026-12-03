# p5-8h-codec-admission

Goal: plan 8H Task 27 (#1088), `codecBackends` admission: typed contribution, `media:file`,
copyleft acknowledgement + owner registry only, `mux` refused (`muxUnsupported`) and reserved.

Status: implemented in one feat commit; awaiting the lane's review and landing.

Next step: lane merges; then Task 31 moves `kind:codecBackends` from PENDING to HOST_FEATURES.

Blockers/questions: none.

Last verification: fin-plugin-api, fin-registry tests green; clippy -D warnings, fmt, regen,
gates (after private-door allow-list fix) re-run before push; console-safe vitest green.
