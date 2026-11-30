# l4-presubmit-warm
Goal: one warm presubmit target dir per host, under the heavy lock, capped (LAND_PRESUBMIT_TARGET_MAX_GB).
Status: implemented; tests green; gates and review pending.
Next step: heavy gates, fresh review, land submit.
Blockers/questions: none.
Last verification: node --test presubmit-check, land-submodules, land-check-rerun: 51/51; review fixed.
