# sp6e-t28: 6E Task 28, one-click refresh confirmed by a person

## Goal
RPC media.refresh (dry run, expect binding, keep, relink refused until OD2d's item.relink), fin asset refresh, console listing.

## Status
- Server (media.refresh), console listing, fin asset refresh (ac737bf72) built; server review fixed (f32549267).
- OD2d recorded in the 6E plan.

## Next step
Review of the fin CLI half; merge integration; tests + gates on the merge; land (Task: #824, not done until item.relink). Then item.relink branch (schema after #728's 12->13), wire relink.

## Blockers/questions
Owner: keep for an asset with no vetted row (lane mail 10612): (a) new control table, (b) as built.

## Last verification
tsc clean; vitest media-refresh-rpc 19/19; child: cargo test -p fin all but catalogue_details (codes not in this branch), clippy clean.
