# fu-43-nfs-dircache

Goal: #43 Linux NFS ordering-rule wait from mount options (acdirmax + 5 s), listing refresh under nocto; #54 cifs/NFS mount options that break the lease warn MOUNT_CACHE_UNSAFE.

Status: implemented and verified locally; awaiting the real-NFS run.

Next step: parent runs the env-gated test tests/dir_cache.rs::a_real_nfs_listing_shows_another_clients_file_within_the_wait on a loopback NFS share (two mounts, the second nosharecache).

Blockers/questions: fin-errors raised.rs fails on the base (FIN_TEST_ALONE in fin-workers, #364 work), not this branch.

Last verification: fin-store lib (storage_kind, tick::tests, scan::tests) 40 ok; tests dir_cache, integration_lease, storage_kind, folder_io_gate, segments_missing, scan, folder_seam, compact ok; fin-errors catalogue ok; clippy -D warnings ok; pnpm regen ok (no diff after commit); contracts vitest error-catalogue + index 25 ok.
