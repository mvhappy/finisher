# l4-17-model-proxy (#17)

Goal: model downloads honour HTTPS_PROXY/ALL_PROXY/NO_PROXY and the macOS/Windows proxy settings,
through a CONNECT tunnel to the policy-checked target address.

Status: built and tested on Linux (fin-fetch proxy tests, fin-node models, fin-fonts).

Next step: coordinator review; merge into sp4c-edit-breadth.

Blockers/questions:
- Owner: pinning CONNECT to the checked address fails on hosts with no external DNS and on proxies
  that allow CONNECT by host name only (spec 8.2 residuals). Accept, or allow name-form CONNECT?
- macOS and Windows readers only type-checked for their targets; run on a Mac and a Windows box.

Last verification: cargo test -p fin-fetch; -p fin-node --features test-hooks --test models;
-p fin-fonts; clippy -D warnings fin-fetch (lib, all-targets); target clippy of the OS readers.
