//! The setup fin's server tests need (#507): what a checkout lacks before they can run, and the
//! one message that names the exact build. cargo cannot make the JS side from inside its own
//! tests (the build would run once per test binary, under cargo's lock on the target dir), so a
//! fresh checkout gets that message instead of a silent skip.

use crate::support;

use std::fs;

use support::{missing_builds, server_failure, setup_failure};

/// A fresh checkout: no `node_modules`, no fin-node binary, no test-hooks binary; each is named,
/// and the message gives the one command that makes them all.
#[test]
fn a_fresh_checkout_names_every_missing_build_and_the_command() {
    let (_tmp, root) = support::real_tempdir();
    let missing = missing_builds(&root);
    assert_eq!(missing.len(), 3, "{missing:?}");
    let message = setup_failure(&missing);
    for m in &missing {
        assert!(message.contains(m.as_str()), "{message}");
    }
    assert!(
        message.contains(
            "pnpm install && pnpm --filter @finisher/fin-node build && pnpm --filter @finisher/fin-node build:test"
        ),
        "{message}"
    );
    assert!(message.contains("FIN_SKIP_SERVER_TESTS=1"), "{message}");
}

/// Only the test-hooks binary missing (fin-node was built, `pnpm test` never ran): that alone is
/// named, so the test-hooks tests never skip silently.
#[test]
fn a_missing_test_hooks_binary_alone_is_named() {
    let (_tmp, root) = support::real_tempdir();
    fs::create_dir_all(root.join("apps/finisherd/node_modules")).unwrap();
    fs::create_dir_all(root.join("packages/fin-node")).unwrap();
    fs::write(
        root.join("packages/fin-node/fin-node.linux-x64-gnu.node"),
        b"",
    )
    .unwrap();
    let missing = missing_builds(&root);
    assert_eq!(missing.len(), 1, "{missing:?}");
    assert!(missing[0].contains("test-hooks"), "{missing:?}");
    fs::create_dir_all(root.join("packages/fin-node/test/native")).unwrap();
    fs::write(
        root.join("packages/fin-node/test/native/fin-node.linux-x64-gnu.node"),
        b"",
    )
    .unwrap();
    assert!(missing_builds(&root).is_empty());
}

/// A Node problem alone gets no build command (building does not fix the Node version); with a
/// missing build too, both are named and the command is given; with neither, nothing fails.
#[test]
fn a_node_problem_alone_names_no_build_command() {
    let node = "finisherd needs Node 26+, found v24".to_string();
    let alone = server_failure(Some(node.clone()), &[]).unwrap();
    assert!(alone.contains(&node), "{alone}");
    assert!(!alone.contains("pnpm install"), "{alone}");
    assert!(alone.contains("FIN_SKIP_SERVER_TESTS=1"), "{alone}");
    let builds = vec!["no fin-node binary in packages/fin-node".to_string()];
    let both = server_failure(Some(node.clone()), &builds).unwrap();
    assert!(
        both.contains(&node) && both.contains(&builds[0]) && both.contains("pnpm install"),
        "{both}"
    );
    assert!(server_failure(None, &[]).is_none());
}
