//! The 6F scaffold: the plain-Rust `core` builds and is reachable on the host (Decision 2).

#[test]
fn core_builds_natively() {
    // `core` is plain Rust, tested natively; `bindings` and `worklet` are thin.
    assert!(!fin_wasm::core::NAME.is_empty());
}
