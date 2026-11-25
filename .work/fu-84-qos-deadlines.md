# fu-84-qos-deadlines

Goal: Gitea #84 as decided: deadlines scale with the worker's QoS class (x20 at macOS
background, x1 elsewhere); a request that joins a running background job promotes it to utility.

Status: implemented and green; awaiting review/merge into sp4c-edit-breadth (not merged).

Next step: review; on merge close #84 citing the merge commit.

Blockers/questions: none.

Last verification: cargo test fin-jobs/fin-jobhost/fin-core/fin-codecs/fin-workers green;
clippy -D warnings clean; vitest jobs/ + media-join/pcm/wave + jobhost green; pnpm gates green
but for rustfmt (fixed); load (yes x10, load 32-97): media-proxy + media-look-proxy base 11 and
10 failed of 41 (ENCODER_HUNG, WORKER_HUNG, wait timeouts), branch 41/41 twice.
