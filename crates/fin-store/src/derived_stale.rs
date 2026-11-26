//! Derived tables of additive DB steps, kept right while an older binary writes (arch D39,
//! #637).
//!
//! An additive step adds a derived table older code does not read ([`crate::migrations`]), so
//! an older binary opens the database and writes records without maintaining it. Nothing asks
//! the older binary to cooperate: the step's migration creates the table and calls
//! [`install`], whose triggers on each table it is derived from (its `sources`) mark it in
//! `derived_stale` on every insert, update and delete, whichever binary makes them. The
//! binary that has the table lists it in [`ADDITIVE`] and rebuilds a marked one from the log
//! when it opens the database, before serving ([`catch_up`]). The binary's own writes mark it
//! too, so it is rebuilt at the next open unless the write that maintains it incrementally
//! clears the mark in the same transaction, after catching up at the transaction's start (so
//! a mark another connection set is never cleared unread). A reader that serves the table while
//! another connection may write catches up first.
//!
//! The derived tables of breaking steps (`branches`, `record_links`, `drops`, `id_counters`)
//! need none of this: no older binary opens a database past a breaking step.

use rusqlite::{Connection, OptionalExtension, TransactionBehavior};

use crate::StoreError;

/// The table of marks: the name of each derived table a change to its sources left stale.
const TABLE: &str = "derived_stale";

/// A derived table an additive DB step added.
#[derive(Clone, Copy, Debug)]
#[doc(hidden)]
pub struct AdditiveDerived {
    /// The table.
    pub table: &'static str,
    /// The tables it is computed from: every change to one marks it.
    pub sources: &'static [&'static str],
    /// Recomputes the whole table from its sources (it is never one of them).
    pub rebuild: fn(&Connection) -> Result<(), StoreError>,
}

/// The derived tables of this code's additive DB steps (none yet: every step is breaking).
const ADDITIVE: &[AdditiveDerived] = &[];

#[cfg(any(test, feature = "test-hooks"))]
thread_local! {
    static REGISTERED: std::cell::RefCell<Option<Vec<AdditiveDerived>>> =
        const { std::cell::RefCell::new(None) };
}

/// Test hook: the derived tables this thread's stores treat as their own, in place of
/// [`ADDITIVE`] (an empty list stands for an older binary that does not know them).
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn set_additive_derived_for_test(tables: Vec<AdditiveDerived>) {
    REGISTERED.with(|r| *r.borrow_mut() = Some(tables));
}

fn registered() -> Vec<AdditiveDerived> {
    #[cfg(any(test, feature = "test-hooks"))]
    if let Some(tables) = REGISTERED.with(|r| r.borrow().clone()) {
        return tables;
    }
    ADDITIVE.to_vec()
}

/// For an additive step's migration, after it creates `derived`: the triggers that mark it on
/// every change to its sources, and its mark, so the next open fills it.
#[cfg_attr(
    not(any(test, feature = "test-hooks")),
    expect(dead_code, reason = "called by the first additive step's migration")
)]
pub(crate) fn install(conn: &Connection, derived: &AdditiveDerived) -> Result<(), StoreError> {
    let name = derived.table;
    let mut sql = format!(
        "CREATE TABLE IF NOT EXISTS {TABLE} (name TEXT PRIMARY KEY);
         INSERT OR IGNORE INTO {TABLE} (name) VALUES ('{name}');"
    );
    for source in derived.sources {
        for (event, tag) in [("INSERT", "ins"), ("UPDATE", "upd"), ("DELETE", "del")] {
            sql.push_str(&format!(
                "CREATE TRIGGER IF NOT EXISTS \"{TABLE}_{name}_{source}_{tag}\"
                 AFTER {event} ON \"{source}\"
                 BEGIN INSERT OR IGNORE INTO {TABLE} (name) VALUES ('{name}'); END;"
            ));
        }
    }
    conn.execute_batch(&sql)?;
    Ok(())
}

/// Test hook: [`install`].
#[cfg(any(test, feature = "test-hooks"))]
#[doc(hidden)]
pub fn install_derived_for_test(
    conn: &Connection,
    derived: &AdditiveDerived,
) -> Result<(), StoreError> {
    install(conn, derived)
}

/// Rebuilds each of this code's additive derived tables that is marked, and clears its mark,
/// in one transaction. Nothing to do (and no query) while there are none.
pub(crate) fn catch_up(conn: &mut Connection) -> Result<(), StoreError> {
    let tables = registered();
    if tables.is_empty() {
        return Ok(());
    }
    let txn = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let present: i64 = txn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type = 'table' AND name = ?1",
        [TABLE],
        |r| r.get(0),
    )?;
    if present > 0 {
        for derived in &tables {
            let marked = txn
                .query_row(
                    &format!("SELECT 1 FROM {TABLE} WHERE name = ?1"),
                    [derived.table],
                    |_| Ok(()),
                )
                .optional()?
                .is_some();
            if marked {
                (derived.rebuild)(&txn)?;
                txn.execute(
                    &format!("DELETE FROM {TABLE} WHERE name = ?1"),
                    [derived.table],
                )?;
            }
        }
    }
    txn.commit()?;
    Ok(())
}
