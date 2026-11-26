# fu-84-qos-deadlines

Goal: Gitea #84 as decided: deadlines scale with the worker's QoS class (x20 at macOS
background, x1 elsewhere); a request that joins a background job promotes it to utility.

Status: review findings fixed: promotion kept per job (`Engine.promoted`) so queued, retried and
resumed runs start at utility; a joined queued/paused job takes the joiner's priority;
`promote` required in media wiring; no warm kind at background QoS; spec worst case noted.

Next step: re-review; on merge close #84 citing the merge commit.

Blockers/questions: none.

Last verification: cargo test fin-jobs/fin-jobhost/fin-codecs(testing)/fin-workers green; clippy
-D warnings clean; vitest jobs/ + media-join/pcm/wave/proxy + jobhost green; pnpm gates 57/57.
Interleaved A/B media-proxy + media-look-proxy, yes x10 (load 16-30): base 3/41 failed once in 3
(encoder hang), branch 0/3; yes x20 (load 30-84): base 11, 8, 5 failed (ENCODER_HUNG, encoder
stopped), branch 0, 1, 1 (job wait timeouts at load 55-84, no hang codes).
