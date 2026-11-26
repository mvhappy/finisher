# fu-58-smb-missing-parent

Goal: on a macOS share, opening a project whose parent another host just made retries instead of failing PROJECT_NOT_FOUND at once (#58).
Status: fix, review fixes (O1 grandparent probe asserted, O2 relative root), tests and spec committed; not merged.
Next step: run the Mac-Windows race row on a real smbfs share (none reachable when built), then merge into sp4c-edit-breadth and close #58.
Blockers/questions: no real smbfs run; the grandparent refresh is reasoned from the measured parent refresh (spec 4 §3.13 item 14).
Last verification: after merging sp4c (u2-stage2's project_file/ carries this branch's hunks), cargo test -p fin-store 1261 pass, 0 fail; pnpm gates pass.
