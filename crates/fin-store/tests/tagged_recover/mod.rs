//! Recovery setups with device-tagged ids (spec 4 §4.9.1): `integration_support::diverge`'s
//! split, with a winner that names the asset `t0` made by its minted id, and twins (two
//! servers sharing one server id, so one tag) for the tests whose premise is a collision.
#![allow(dead_code)]

use std::fs;

use fin_store::{MAIN, Store};

use crate::integration_support::diverge::{Split, split};
use crate::integration_support::{Env, commit, insert};

/// The id of the asset at `path` on `main` (as `s` sees it, whoever minted it).
pub fn asset_id(s: &Store, path: &str) -> String {
    let (_, p) = s.snapshot(MAIN).unwrap();
    p.assets
        .iter()
        .find(|(_, a)| a.location.path == path.trim_start_matches('/'))
        .unwrap_or_else(|| panic!("no asset {path}: {:?}", p.assets.keys()))
        .0
        .clone()
}

/// The asset `t0` made (`/m/0.mov`).
pub fn a0(s: &Store) -> String {
    asset_id(s, "/m/0.mov")
}

/// The id of the branch named `name`.
pub fn id_of(s: &Store, name: &str) -> String {
    s.branches(true)
        .unwrap()
        .into_iter()
        .find(|b| b.name == name)
        .unwrap_or_else(|| panic!("no branch {name}"))
        .id
}

/// B's `u1`: a clip of `t0`'s asset.
pub fn winner(b: &mut Store) {
    let a = a0(b);
    commit(b, "u1", vec![insert(0, &a)]);
}

/// Makes server `to` a twin of `from` (one server id, so one device tag): `from`'s id is
/// minted now if it has none, and `to`'s server data gets a copy of its `server-id` before
/// `to` first opens. Without `server-id.origin` the id is kept (`server_id.rs`), and a
/// database rebuilt from the folder adopts the claim's nonce, so the two mint the same ids,
/// as every server did before tags.
pub fn twin(e: &Env, from: &str, to: &str) {
    fin_store::server_id(&e.data(from)).unwrap();
    fs::create_dir_all(e.data(to)).unwrap();
    fs::copy(
        e.data(from).join(fin_store::server_id::SERVER_ID_FILE),
        e.data(to).join(fin_store::server_id::SERVER_ID_FILE),
    )
    .unwrap();
}

/// As `diverge::diverged`, with `before` committed and exported by A first.
pub fn diverged_with(
    e: &Env,
    before: impl FnOnce(&mut Store),
    tail: impl FnOnce(&mut Store),
) -> Split {
    let mut s = split(e, before, |_| {}, winner);
    tail(&mut s.a);
    s.a.set_test_lease(1, false);
    e.poll(&mut s.a);
    s.a.set_test_lease(3, true);
    s
}

/// A's unexported `tail` loses to B's `u1` (`diverge::diverged`).
pub fn diverged(e: &Env, tail: impl FnOnce(&mut Store)) -> Split {
    diverged_with(e, |_| {}, tail)
}
