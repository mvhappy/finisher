# fu-43-nfs-dircache

Goal: #43 Linux NFS ordering-rule wait from mount options (max(acdirmin, acdirmax) + 5 s), listing refresh under nocto; #54 cifs/NFS mount options that break the lease warn MOUNT_CACHE_UNSAFE.

Status: review findings S1, S2, O3-O7 and the NFS project-file retry fixed; measured on a loopback NFS share (spec 4 §3.6).

Next step: owner review and landing into sp4c-edit-breadth.

Blockers/questions: fin-errors every_raised_code_has_a_row fails on the base (#790, FIN_TEST_ALONE), not this branch.

Last verification: fin-store lib 257 ok; 9 integration suites 111 ok; real-NFS test ok at defaults, nocto+acdirmax=20, acdirmin=5+acdirmax=20; clippy/fmt ok; pnpm regen no diff.
