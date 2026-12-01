# fix-872-control-cancel

Goal: #872, `control_cancel_withdraws_card` timed out at its own 20 s guard on macOS.
Status: no slow setup reproduces on the Mac (current base or ee4bd5273); fix drops the 20 s override (ef2f02fa2).
Next step: codex_o review; Mac 10-run of the file; land-check on worker1 (target ~/.cache/fin-targets/fix-872); land submit --lane a --task 872.
Blockers/questions: none.
Last verification: file passes 30/30 on the Mac at load 32-45; case 4.5 s, setup 0.33-0.86 s.
