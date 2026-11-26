# l4-17-model-proxy (#17)

Goal: model downloads honour HTTPS_PROXY/ALL_PROXY/NO_PROXY and the macOS/Windows proxy settings,
through a CONNECT tunnel to the policy-checked target address.

Status: built; Opus review findings 1-4 and nits fixed; tested on Linux.

Next step: owner's answer on the CONNECT form, then merge into sp4c-edit-breadth.

Blockers/questions:
- Owner: CONNECT by checked address fails on hosts without external DNS and on name-only CONNECT
  policies (spec 8.2). Reviewers recommend C: CONNECT by name when proxied, local lookup as veto
  (refuse non-public answers; proxy resolves only when local lookup fails). Not built yet.
- macOS and Windows readers only type-checked for their targets; run on a Mac and a Windows box.

Last verification: cargo test -p fin-fetch (20 unit, 11 download, 13 proxy); -p fin-node
--features test-hooks --test models (23); clippy -D warnings fin-fetch (lib, all-targets);
target clippy of the OS readers (aarch64-apple-darwin, x86_64-pc-windows-msvc).
