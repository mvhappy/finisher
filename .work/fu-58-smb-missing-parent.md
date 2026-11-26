# fu-58-smb-missing-parent

Goal: on a macOS share, opening a project whose parent another host just made retries instead of failing PROJECT_NOT_FOUND at once (#58).
Status: fix, review fixes (O1 grandparent probe asserted, O2 relative root), tests and spec committed; not merged.
Next step: run the Mac-Windows race row on a real smbfs share (none reachable when built), then merge into sp4c-edit-breadth and close #58.
Merge with home/u2-stage2 (it moves project_file.rs into project_file/): this branch's module-doc hunk goes to project_file/mod.rs ~L33 (the "typo) a folder without `.finisher/`" lines); its two test hunks go to project_file/tests.rs ~L63-76 (the local missing-parent check after `network_for_test(None)`, and the hooked missing-parent retry after `read_project_file_once(&gone)`).
Blockers/questions: no real smbfs run; the grandparent refresh is reasoned from the measured parent refresh (spec 4 §3.13 item 14).
Last verification: cargo test -p fin-store pass (new tests fail without the fix); pnpm gates pass.
