# p5-869-asset-limits (#869)

## Goal
Split the asset size limit in three (owner 2026-11-28): placed copies into `assets/` keep 2 GiB
(media, image), linked media and images have no cap, SVG/Lottie keep 16 MiB; remote ingest gets
free-disk headroom only (spec note). Prove a > 4 GiB source end to end first.

## Status
- Heavy test passes on main code (probe, demux, decode, proxy, hash of a 4.3 GiB file); limit split in progress.

## Next step
- Run the heavy test; fix any 32-bit offset bug; split limits.json (placed/linked), fin-probe
  place.rs, fin limits.rs precheck, finisherd probe.ts; spec 7 §11.1 skew rule.

## Blockers/questions
- none

## Last verification
- none yet
