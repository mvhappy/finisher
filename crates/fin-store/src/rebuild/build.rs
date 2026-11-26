//! Building the replacement database (`super`, steps 2 to 6): what the build starts from
//! ([`prepare`]), the build into `project.fdb.rebuild-<ulid>` with its salvage and verify
//! ([`checked`], which also refuses what must not be swapped in), and the cleanup once the
//! swap ran or the build failed ([`settle`]). The swap itself is the caller's: under the
//! exclusive `db.lock` at once (`super::rebuild`), or later under the store's mutex for the
//! in-session seed rebuild (`super::live`), which builds while the store keeps serving.

use std::path::{Path, PathBuf};

use fin_core::{CoreError, Project, new_project};
use serde_json::json;

use super::live::RebuildCancel;
use super::{Plan, RebuildReport, Why, files, salvage, seeds};
use crate::project_file::{genesis_hash, genesis_of};
use crate::verify::VerifyReport;
use crate::{Head, MAIN, Store, StoreError, copies, db, export, history};

/// What a build starts from and the names it uses (step 2 and the salvage sources).
pub(crate) struct Prepared {
    rev0: Project,
    genesis_mismatch: bool,
    old: Option<PathBuf>,
    /// The build, `project.fdb.rebuild-<ulid>` beside the database.
    pub(crate) tmp: PathBuf,
    /// Where the old database is kept once swapped out.
    pub(crate) kept: Option<PathBuf>,
    listed: Vec<String>,
    copies: Vec<PathBuf>,
    stale: Vec<PathBuf>,
}

/// Step 2 and the names: the rev-0 state (`DB_CORRUPT`, `PROJECT_DB_MISSING`), the folder's
/// genesis check (`GENESIS_MISMATCH`), the build's path, the kept copy's name and the salvage
/// sources. `old`: the database being replaced, if any.
pub(crate) fn prepare(
    plan: &Plan,
    why: &Why,
    old: Option<&Path>,
    cancel: Option<&RebuildCancel>,
) -> Result<Prepared, StoreError> {
    let dir = plan.db_path.parent().unwrap_or(Path::new("."));
    let old_rev0 = old.and_then(|p| salvage::rev0(p, &plan.file.id));
    let rev0 = match (&old_rev0, &plan.file.genesis) {
        (Some(p), _) => p.clone(),
        (None, Some(g)) => new_project(plan.file.id.clone(), g.name.clone(), g.rate)?,
        (None, None) if old.is_none() => return Err(super::missing(plan.file, plan.db_path)),
        (None, None) => return Err(super::corrupt_unrecoverable(plan, why)),
    };
    let expected = genesis_hash(&genesis_of(&rev0));
    let foreign = super::foreign_genesis(
        plan.folder.as_ref(),
        &expected,
        cancel.map(RebuildCancel::flag),
    );
    // A scan cut short by a cancel found nothing foreign: the build stops here.
    if let Some(c) = cancel {
        c.check()?;
    }
    if !foreign.is_empty() {
        let g = genesis_of(&rev0);
        return Err(CoreError::new(
            "GENESIS_MISMATCH",
            "the project folder's history was written under another genesis than the one this rebuild would start from",
        )
        .with_details(json!({
            "expected": expected, "found": foreign,
            "genesis": { "name": g.name, "rate": g.rate.to_string() },
            "from": if old_rev0.is_some() { "database" } else { "projectFile" },
        }))
        .with_fix("restore the genesis in finisher.project.json (name and rate at creation) to the one the project was created with, then retry")
        .into());
    }
    let genesis_mismatch = match (&old_rev0, &plan.file.genesis) {
        (Some(p), Some(g)) => genesis_of(p) != *g,
        _ => false,
    };
    let ulid = ulid::Ulid::new().to_string().to_ascii_lowercase();
    let tmp = dir.join(format!("project.fdb.rebuild-{ulid}"));
    // A healthy database replaced by hand is `replaced-*`; a damaged one `corrupt-*`.
    let prefix = match why {
        Why::Manual | Why::SeedDiffers => files::REPLACED,
        _ => files::CORRUPT,
    };
    let kept = old.map(|_| files::kept_name(dir, prefix));
    // Salvage sources: the old database, kept copies it has not salvaged, unfinished builds.
    let listed = old.map(salvage::salvaged_from).unwrap_or_default();
    let copies: Vec<PathBuf> = files::copies(dir, files::CORRUPT)
        .into_iter()
        .chain(files::copies(dir, files::REPLACED))
        .filter(|c| {
            let name = c.file_name().map(|n| n.to_string_lossy().into_owned());
            !name.is_some_and(|n| listed.contains(&n))
        })
        .collect();
    // An in-session build (`cancel`, `super::live`) leaves other builds alone: another store
    // on this database may be writing one, and a leftover is salvaged by the next rebuild
    // under the exclusive lock.
    let stale = if cancel.is_some() {
        vec![]
    } else {
        files::stale_builds(dir, &tmp)
    };
    Ok(Prepared {
        rev0,
        genesis_mismatch,
        old: old.map(Path::to_path_buf),
        tmp,
        kept,
        listed,
        copies,
        stale,
    })
}

/// Steps 3 to 6 into `prep.tmp`: the build, then what refuses its swap (step 5:
/// `REBUILD_DEFERRED`, `REBUILD_WOULD_LOSE`). `cancel`: the in-session build's, which stops it
/// between steps and interrupts its statements (`REBUILD_CANCELLED`).
pub(crate) fn checked(
    plan: &Plan,
    why: &Why,
    prep: &Prepared,
    cancel: Option<&RebuildCancel>,
) -> Result<RebuildReport, StoreError> {
    let (mut report, exported_through) = build(
        plan,
        &prep.tmp,
        prep.rev0.clone(),
        prep.old.as_deref(),
        &prep.copies,
        &prep.stale,
        prep.kept.as_deref(),
        &prep.listed,
        cancel,
    )?;
    report.reason = why.name().to_string();
    report.problem = match why {
        Why::Corrupt(p) => Some(p.clone()),
        _ => None,
    };
    report.genesis_mismatch = prep.genesis_mismatch;
    if let (Why::Corrupt(problem), Some(error)) = (why, &report.import_error) {
        return Err(super::deferred(plan, problem, error));
    }
    if let (Why::SeedDiffers, Some(error)) = (why, &report.import_error) {
        return Err(CoreError::new(
            "REBUILD_DEFERRED",
            "the rebuild from the log waits: the project folder could not be read in full",
        )
        .with_details(json!({ "importError": error }))
        .into());
    }
    if matches!(why, Why::Manual | Why::SeedDiffers) && report.missing_from_folder > 0 {
        return Err(super::would_lose(&report, exported_through));
    }
    Ok(report)
}

/// After the swap (`Ok`): unfinished builds are removed and kept copies pruned. After a
/// failure: the build is removed.
pub(crate) fn settle(
    prep: &Prepared,
    result: Result<RebuildReport, StoreError>,
) -> Result<RebuildReport, StoreError> {
    let dir = prep.tmp.parent().unwrap_or(Path::new("."));
    match result {
        Ok(r) => {
            for s in &prep.stale {
                files::remove_with_sides(s);
            }
            for p in [files::CORRUPT, files::REPLACED] {
                files::prune(dir, p, r.corrupt_copy.as_deref(), &r.kept_for_recovery);
            }
            Ok(r)
        }
        Err(e) => {
            files::remove_with_sides(&prep.tmp);
            Err(e)
        }
    }
}

/// Steps 3, 4 and 6 of the module docs, into `tmp`.
#[allow(clippy::too_many_arguments)]
fn build(
    plan: &Plan,
    tmp: &Path,
    rev0: Project,
    old: Option<&Path>,
    copies: &[PathBuf],
    stale: &[PathBuf],
    kept: Option<&Path>,
    listed: &[String],
    cancel: Option<&RebuildCancel>,
) -> Result<(RebuildReport, u64), StoreError> {
    let mut conn = db::connect(tmp, true)?;
    if let Some(c) = cancel {
        c.attach(&conn);
    }
    db::init(&mut conn, &rev0, MAIN)?;
    copies::record(&conn, plan.project_dir)?;
    // This server's earlier ids before the import pass, so the segments they wrote import as
    // its own (spec 4 §4.9.2 "Privacy": device hashes of `meta serverIds`); salvage notes
    // them again later.
    if let Some(ids) = old
        .and_then(|p| {
            rusqlite::Connection::open_with_flags(p, rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY)
                .ok()
        })
        .and_then(|c| history::server_ids(&c).ok())
    {
        for id in ids {
            history::note_server_id(&conn, &id)?;
        }
    }
    history::note_server_id(&conn, plan.identity.id())?;
    let heads = std::collections::HashMap::from([(MAIN.to_string(), Head::made(rev0))]);
    let mut store = Store::new(
        conn,
        plan.file.id.clone(),
        tmp.to_path_buf(),
        plan.project_dir,
        plan.folder.clone(),
        plan.identity.clone(),
        heads,
        (plan.kind, None),
        plan.opts,
    );
    store.export.leases = export::StoreLeases::default();
    // The import pass stops between segments and records once cancelled.
    store.import.cancel = cancel.map(RebuildCancel::flag);
    let expected = db::meta(&store.conn, "genesisHash")?.unwrap_or_default();
    // A database whose seed differed from the log, or is not compared yet, is rebuilt from the
    // log alone (#384, #577): no seed at all (a child's was compared against a start taken
    // from its parent's; an uncompared one would be taken again).
    if !old.is_some_and(crate::diffs::seeds_unsettled_at) {
        store.import.seeds = seeds::read(plan.folder.as_ref(), &plan.file.id, &expected);
    }
    let imported = store.import();
    // An interrupted statement may surface as the pass's error, or not at all.
    if let Some(c) = cancel {
        c.check()?;
    }
    let imported = imported?;
    let now = crate::commit::now_ms();
    let mut report = RebuildReport {
        reason: String::new(),
        problem: None,
        records: 0,
        salvaged: 0,
        missing_from_folder: 0,
        rebuilt_through: 0,
        salvage_complete: true,
        salvage_errors: vec![],
        seeded_from_snapshot: store.import.seeded,
        corrupt_copy: None,
        salvaged_copies: vec![],
        kept_for_recovery: vec![],
        genesis_mismatch: false,
        import_error: imported.error,
        verify: VerifyReport {
            ok: true,
            checks: vec![],
        },
    };
    // Kept copies the new database will list as salvaged: those listed before that still
    // exist, those salvaged now, and the old database once it is kept.
    let mut salvaged_from: Vec<String> = listed.to_vec();
    let mut exported_through = 0;
    let mut incomplete: Vec<salvage::Incomplete> = vec![];
    let sources = old
        .into_iter()
        .map(|p| (p.to_path_buf(), true))
        .chain(copies.iter().map(|p| (p.clone(), true)))
        .chain(stale.iter().map(|p| (p.clone(), false)));
    for (src, counted) in sources {
        if let Some(c) = cancel {
            c.check()?;
        }
        let out = salvage::run(&src, &store.conn, now)?;
        report.salvaged += out.added;
        if Some(src.as_path()) == old {
            report.missing_from_folder += out.lost_exported;
            exported_through = out.exported_through;
        }
        if Some(src.as_path()) == old {
            incomplete.extend(out.incomplete.iter().cloned());
        }
        let copy = if Some(src.as_path()) == old {
            kept.and_then(Path::file_name)
        } else {
            src.file_name()
        }
        .map(|n| n.to_string_lossy().into_owned());
        if counted && !out.errors.is_empty() {
            if let Some(copy) = copy {
                incomplete.retain(|i| i.copy != copy);
                incomplete.push(salvage::Incomplete {
                    copy,
                    errors: out.errors.iter().take(5).cloned().collect(),
                    at: now,
                    acknowledged: false,
                });
            }
            report.salvage_errors.extend(out.errors);
        }
        if copies.contains(&src)
            && let Some(n) = src.file_name()
        {
            let n = n.to_string_lossy().into_owned();
            report.salvaged_copies.push(n.clone());
            salvaged_from.push(n);
        }
    }
    report.salvage_complete = report.salvage_errors.is_empty();
    if let Some(k) = kept.and_then(Path::file_name) {
        salvaged_from.push(k.to_string_lossy().into_owned());
    }
    salvaged_from.sort();
    salvaged_from.dedup();
    salvage::set_incomplete(&store.conn, &incomplete)?;
    report.kept_for_recovery = incomplete
        .iter()
        .filter(|i| !i.acknowledged)
        .map(|i| i.copy.clone())
        .collect();
    db::set_meta(
        &store.conn,
        "salvagedFrom",
        &serde_json::to_string(&salvaged_from)?,
    )?;
    let records: i64 = store
        .conn
        .query_row("SELECT COUNT(*) FROM txs", [], |r| r.get(0))?;
    report.records = db::to_u64(records)?;
    report.rebuilt_through = db::latest_rev(&store.conn, MAIN)?.unwrap_or(0);
    // Verify reads every segment again: not once cancelled.
    if let Some(c) = cancel {
        c.check()?;
    }
    report.verify = crate::verify::run(&crate::verify::Subject {
        conn: &store.conn,
        project_dir: plan.project_dir,
        folder: plan.folder.as_ref(),
        project_id: &plan.file.id,
        kind: plan.kind,
        live: None,
        damage: None,
    });
    store
        .conn
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))?;
    drop(store);
    Ok((report, exported_through))
}
