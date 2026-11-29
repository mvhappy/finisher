# fu-874-codex-path

Goal: #874 owner decisions A (the user's codex, pin as drift reference) and B (CLI homes from the
login shell + agents.<cli>.home), plus the Codex-review fixes on 014e68664 and on e1c555581.

Status: review-of-e1c555581 fixes 1-9 done and tested; test servers hermetic (FIN_TEST_HERMETIC_CLIS);
login-path flake fixed. Land-check at 5e151f333 red only on a machine limit (below).

Next step:
- land-check on a host with lavapipe under /usr/share/vulkan/icd.d (pc-worker); delete the
  target dir ($HOME/.cache/fin-targets/lane-c-874b) once no rerun is needed here.

Blockers/questions:
- Owner: packaging still fetches the pinned codex (scripts/codex-pin.mjs); unused at runtime. Remove?
- Owner: macOS admin group (Intel Homebrew /usr/local/bin): no exception; one line in trustedGroups.
- Sign-in lines of a running server take the home from the console's env, not the server's.
- This host: fin-workers media_sandbox needs system lavapipe (/usr/share/vulkan/icd.d); the
  user-local ICD is not granted to the confined worker, so it fails under FIN_REQUIRE_GPU=1.

Last verification: land-check 5e151f333: all green but fin-workers::media_sandbox
a_confined_look_with_no_usable_driver_falls_back_to_software (no system lavapipe ICD here).
