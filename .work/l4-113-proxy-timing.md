# l4-113-proxy-timing

Goal: per-stage split of the `media.proxy` 540 job (decode / composite / readback / encode
handoff) to explain the Mac gap (#113: job 6-7.5x vs VideoToolbox encode 26x).

Status: readback row and bench landed in the branch; lavapipe run done. Not merged.

Next step: a Mac lane runs the bench (command below) and pastes the table into #113.
  git fetch home && git checkout l4-113-proxy-timing && git submodule update --init &&
  cargo test --release -p fin-workers --test media_proxy_bench -- --ignored --nocapture

Blockers/questions: none.

Last verification: lavapipe (FIN_GPU=software FIN_REQUIRE_GPU=1): fin-workers unit
proxy+diag, media_proxy, media_diag_jobs, media_diag pass; clippy, fmt clean.
