# fix-872-control-cancel

Goal: #872, `control_cancel_withdraws_card` timed out at its own 20 s guard on macOS.
Status: no slow setup reproduces on macOS (current base or ee4bd5273); the case keeps the config's timeout.
Next step: land-check on a Linux worker; land submit --lane a --task 872.
Blockers/questions: none.
Last verification: the file passes 30/30 on macOS at load 28-45; case 4.4-4.8 s, setup 0.33-0.86 s.
