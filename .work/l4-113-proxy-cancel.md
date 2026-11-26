# l4-113-proxy-cancel

## Goal
#113 item (1) replacement: SVT-AV1 lp clamp, and proxy/matte encoder sessions take the job's cancel token.

## Status
- lp clamp cherry-picked; `Frames::cancel` wired for proxy and matte; tests added.

## Next step
- Review, then merge into sp4c-edit-breadth.

## Blockers/questions
- None.

## Last verification
- FIN_GPU=software FIN_REQUIRE_GPU=1: fin-workers unit (encode_pipeline proxy proxy_audio matte mattes render_encode) 56 ok; media_proxy 23, media_matte 6, media_mattes 2, media_diag_jobs 4 ok; fin-codecs lp_is_clamped ok; clippy -D warnings clean; fmt clean.
