//! The writer benchmark (U2 stage 3 plan Task 0; the (a″) gate's harness, re-run by Task 10.3 on
//! (a′)). Ignored: run on demand, in release, and read the table it prints:
//!
//! ```text
//! cargo test --release -p fin-store --features test-hooks --test writer_bench -- --ignored --nocapture
//! ```
//!
//! N writer threads (`FIN_BENCH_N`, default `1,2,3,4,5,6,7,8`) each commit `FIN_BENCH_COMMITS`
//! (default 200) one-insert txs to their own branch of one project, on one server, with a real
//! clock, in a fresh project per N under `FIN_BENCH_DIR` (default the temp dir: point it at a
//! network share to measure one). The project starts with `FIN_BENCH_ITEMS` (default 200) items
//! on `main`, which every branch forks. Beside the writers, one reader takes `snapshot` of a
//! branch every 5 ms and the maintenance tick runs every 500 ms (`tick_phased` without backup
//! or compaction, as fin-node's thread does).
//!
//! The locks are today's three layers, modelled in-process: finisherd's `commitLock` (one per
//! project; a `Semaphore(1)`, whose waiters are served in order: a FIFO ticket lock here, since
//! a plain mutex lets one writer re-take it for hundreds of ms), fin-node's engine mutex
//! (`Mutex<Store>`, as fin-node's; reads and the tick's steps take it too) and the store's own
//! transaction. Per commit, p50/p95/max (ms) of:
//! - `commitLock wait` / `under commitLock`;
//! - `engine wait` / `under engine` (the head read, the commit);
//! - `pre-txn`: from holding the engine to planning's start: the dedupe, the fence
//!   (`check_recent`) and the wait for the IMMEDIATE transaction;
//! - `wait for txn` = request → planning's start (the gate's "wait for the writer transaction");
//! - `planning` (rebase, apply, diff, id minting; normalise and the dedupe run before it, in
//!   `pre-txn`) and `append` (inserts,
//!   derived, settle, commit), split by the store's test probe (`take_plan_marks_for_test`);
//!   `txn` = both; `plan share` = Σplanning / Σtxn;
//! - lease acquisition per write is 0 today (the project lease is held from open); the time
//!   the open took to hold it is printed once per N.
//!
//! Reads: `read engine wait`; tick: `tick step under engine` (each `with` of the phased tick).

mod integration_support;

use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Barrier, Condvar, Mutex};
use std::time::{Duration, Instant};

use fin_core::{Op, Rational, SCHEMA_VERSION, Tx};
use fin_store::{BranchCreate, MAIN, OpenOptions, Store, StoreAccess, TickOptions};
use integration_support::{asset, insert};

const LIGHT: TickOptions = TickOptions {
    backup: false,
    compaction: false,
};

fn var(name: &str, default: &str) -> String {
    std::env::var(name).unwrap_or_else(|_| default.to_string())
}

fn tx(id: String, branch: &str, base_rev: u64, ops: Vec<Op>) -> Tx {
    Tx {
        tx_id: id,
        author: "bench".into(),
        branch: branch.into(),
        base_rev,
        schema_version: SCHEMA_VERSION,
        args_hash: None,
        via: None,
        seen_rev: None,
        stack: None,
        subject: None,
        ops,
    }
}

/// finisherd's `commitLock` (module docs): waiters are served in arrival order.
#[derive(Default)]
struct FifoLock {
    /// `(next ticket, ticket served)`.
    state: Mutex<(u64, u64)>,
    turn: Condvar,
}

impl FifoLock {
    fn lock(&self) -> FifoGuard<'_> {
        let mut s = self.state.lock().unwrap();
        let ticket = s.0;
        s.0 += 1;
        while s.1 != ticket {
            s = self.turn.wait(s).unwrap();
        }
        FifoGuard(self)
    }
}

struct FifoGuard<'a>(&'a FifoLock);

impl Drop for FifoGuard<'_> {
    fn drop(&mut self) {
        self.0.state.lock().unwrap().1 += 1;
        self.0.turn.notify_all();
    }
}

/// One commit's timestamps (module docs).
struct Commit {
    request: Instant,
    commit_lock: Instant,
    engine: Instant,
    plan_start: Instant,
    plan_end: Instant,
    done: Instant,
    engine_released: Instant,
    commit_lock_released: Instant,
}

#[derive(Default)]
struct Samples(Vec<(&'static str, Vec<Duration>)>);

impl Samples {
    fn push(&mut self, name: &'static str, d: Duration) {
        match self.0.iter_mut().find(|(n, _)| *n == name) {
            Some((_, v)) => v.push(d),
            None => self.0.push((name, vec![d])),
        }
    }

    fn get(&self, name: &str) -> Vec<Duration> {
        let mut v = self
            .0
            .iter()
            .find(|(n, _)| *n == name)
            .map(|(_, v)| v.clone())
            .unwrap_or_default();
        v.sort();
        v
    }
}

fn ms(d: Duration) -> f64 {
    d.as_secs_f64() * 1000.0
}

/// `(p50, p95, max)` of sorted `v`, in ms.
fn pct(v: &[Duration]) -> (f64, f64, f64) {
    if v.is_empty() {
        return (0.0, 0.0, 0.0);
    }
    let at = |q: f64| v[((v.len() as f64 * q).ceil() as usize).clamp(1, v.len()) - 1];
    (ms(at(0.50)), ms(at(0.95)), ms(*v.last().unwrap()))
}

/// The tick's view of the engine mutex, timing each step it holds it for.
struct Access<'a> {
    engine: &'a Mutex<Store>,
    held: &'a Mutex<Vec<Duration>>,
}

impl StoreAccess for Access<'_> {
    fn with<R>(&mut self, f: impl FnOnce(&mut Store) -> R) -> Option<R> {
        let mut s = self.engine.lock().unwrap();
        let t = Instant::now();
        let r = f(&mut s);
        self.held.lock().unwrap().push(t.elapsed());
        let _ = s.take_events();
        Some(r)
    }
}

/// A fresh project under `root` with `items` items on `main` and `n` branches forked from it:
/// the store, the branch ids and how long the open took to hold the lease.
fn project(root: &std::path::Path, n: usize, items: usize) -> (Store, Vec<String>, Duration) {
    let t = Instant::now();
    let mut s = Store::create_with(
        &root.join("server"),
        &root.join("Bench"),
        "Bench",
        Rational::from_int(30),
        None,
        OpenOptions::default(),
    )
    .unwrap();
    let acquired = t.elapsed();
    assert!(s.lease().is_some(), "the creator holds the lease");
    let head = s.head(MAIN);
    s.commit(tx("seed-asset".into(), MAIN, head, vec![asset("/m/0.mov")]))
        .unwrap();
    let (_, p) = s.snapshot(MAIN).unwrap();
    let a = p.assets.keys().next().unwrap().clone();
    for c in 0..items.div_ceil(10) {
        let ops = (0..10.min(items - c * 10))
            .map(|i| {
                let mut op = insert(0, &a);
                if let Op::ItemInsert(x) = &mut op {
                    x.id = format!("$c{i}");
                }
                op
            })
            .collect();
        let head = s.head(MAIN);
        s.commit(tx(format!("seed-{c}"), MAIN, head, ops)).unwrap();
    }
    let branches = (0..n)
        .map(|i| {
            s.create_branch(BranchCreate {
                tx_id: format!("branch-{i}"),
                author: "bench".into(),
                name: Some(format!("w{i}")),
                from: MAIN.into(),
                at: None,
                dry_run: false,
                args_hash: None,
            })
            .unwrap()
            .branch
            .id
        })
        .collect();
    (s, branches, acquired)
}

/// One run at `n` writers (module docs).
struct Run {
    samples: Samples,
    rate: f64,
    acquired: Duration,
    /// Σplanning / Σtxn, in percent.
    plan_share: f64,
}

fn run(root: PathBuf, n: usize, commits: usize, items: usize) -> Run {
    let (store, branches, acquired) = project(&root, n, items);
    let (_, p) = store.snapshot(MAIN).unwrap();
    let a = p.assets.keys().next().unwrap().clone();
    let engine = Arc::new(Mutex::new(store));
    let commit_lock = Arc::new(FifoLock::default());
    let stop = Arc::new(AtomicBool::new(false));
    let start = Arc::new(Barrier::new(n + 1));
    let tick_held = Arc::new(Mutex::new(Vec::new()));
    let ticker = {
        let (engine, stop, held) = (engine.clone(), stop.clone(), tick_held.clone());
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let mut access = Access {
                    engine: &engine,
                    held: &held,
                };
                Store::tick_phased(&mut access, Instant::now(), LIGHT).unwrap();
                std::thread::sleep(Duration::from_millis(500));
            }
        })
    };
    let reader = {
        let (engine, stop, branches) = (engine.clone(), stop.clone(), branches.clone());
        std::thread::spawn(move || {
            let mut waits = Vec::new();
            let mut i = 0;
            while !stop.load(Ordering::Relaxed) {
                let t = Instant::now();
                let s = engine.lock().unwrap();
                waits.push(t.elapsed());
                let _ = s.snapshot(&branches[i % branches.len()]).unwrap();
                drop(s);
                i += 1;
                std::thread::sleep(Duration::from_millis(5));
            }
            waits
        })
    };
    let writers: Vec<_> = branches
        .iter()
        .cloned()
        .enumerate()
        .map(|(w, branch)| {
            let (engine, commit_lock, start, a) = (
                engine.clone(),
                commit_lock.clone(),
                start.clone(),
                a.clone(),
            );
            std::thread::spawn(move || {
                start.wait();
                (0..commits)
                    .map(|c| {
                        let request = Instant::now();
                        let held = commit_lock.lock();
                        let commit_lock_at = Instant::now();
                        let mut s = engine.lock().unwrap();
                        let engine_at = Instant::now();
                        let head = s.head(&branch);
                        let t = tx(format!("w{w}-{c}"), &branch, head, vec![insert(0, &a)]);
                        s.commit(t).unwrap();
                        let done = Instant::now();
                        let (plan_start, plan_end) = Store::take_plan_marks_for_test()
                            .expect("the commit planned on this thread");
                        drop(s);
                        let engine_released = Instant::now();
                        drop(held);
                        Commit {
                            request,
                            commit_lock: commit_lock_at,
                            engine: engine_at,
                            plan_start,
                            plan_end,
                            done,
                            engine_released,
                            commit_lock_released: Instant::now(),
                        }
                    })
                    .collect::<Vec<_>>()
            })
        })
        .collect();
    start.wait();
    let t = Instant::now();
    let all: Vec<Commit> = writers
        .into_iter()
        .flat_map(|h| h.join().unwrap())
        .collect();
    let elapsed = t.elapsed();
    stop.store(true, Ordering::Relaxed);
    let reads = reader.join().unwrap();
    ticker.join().unwrap();
    let mut out = Samples::default();
    let (mut plan, mut txn) = (Duration::ZERO, Duration::ZERO);
    for c in &all {
        out.push("commitLock wait", c.commit_lock - c.request);
        out.push("under commitLock", c.commit_lock_released - c.commit_lock);
        out.push("engine wait", c.engine - c.commit_lock);
        out.push("under engine", c.engine_released - c.engine);
        out.push("pre-txn", c.plan_start - c.engine);
        out.push("wait for txn", c.plan_start - c.request);
        out.push("planning", c.plan_end - c.plan_start);
        out.push("append", c.done - c.plan_end);
        out.push("txn", c.done - c.plan_start);
        plan += c.plan_end - c.plan_start;
        txn += c.done - c.plan_start;
    }
    for w in reads {
        out.push("read engine wait", w);
    }
    for d in tick_held.lock().unwrap().iter() {
        out.push("tick step under engine", *d);
    }
    let store = Arc::try_unwrap(engine).ok().unwrap().into_inner().unwrap();
    store.close().unwrap();
    Run {
        samples: out,
        rate: all.len() as f64 / elapsed.as_secs_f64(),
        acquired,
        plan_share: 100.0 * plan.as_secs_f64() / txn.as_secs_f64().max(1e-9),
    }
}

const ROWS: [&str; 11] = [
    "commitLock wait",
    "under commitLock",
    "engine wait",
    "under engine",
    "pre-txn",
    "wait for txn",
    "planning",
    "append",
    "txn",
    "read engine wait",
    "tick step under engine",
];

#[test]
#[ignore = "a benchmark: run on demand (module docs)"]
fn writer_bench() {
    let ns: Vec<usize> = var("FIN_BENCH_N", "1,2,3,4,5,6,7,8")
        .split(',')
        .map(|s| s.trim().parse().unwrap())
        .collect();
    let commits: usize = var("FIN_BENCH_COMMITS", "200").parse().unwrap();
    let items: usize = var("FIN_BENCH_ITEMS", "200").parse().unwrap();
    let base = std::env::var_os("FIN_BENCH_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    println!("writer_bench: {commits} commits per writer, {items} items on main, ms p50/p95/max");
    let mut summary = Vec::new();
    for n in ns {
        let tmp = tempfile::tempdir_in(&base).unwrap();
        let Run {
            samples: s,
            rate,
            acquired,
            plan_share: share,
        } = run(tmp.path().to_path_buf(), n, commits, items);
        println!(
            "\nN = {n}: {rate:.0} commits/s; open held the lease after {:.1} ms; lease \
             acquisition per write 0 (held)",
            ms(acquired)
        );
        println!("| metric | p50 | p95 | max |\n|---|---:|---:|---:|");
        for row in ROWS {
            let (p50, p95, max) = pct(&s.get(row));
            println!("| {row} | {p50:.2} | {p95:.2} | {max:.2} |");
        }
        println!("| plan share (Σplanning/Σtxn) | {share:.0}% | | |");
        summary.push((n, rate, pct(&s.get("wait for txn")).1, share));
    }
    println!("\n| N | commits/s | p95 wait for txn (ms) | plan share |\n|---:|---:|---:|---:|");
    for (n, rate, p95, share) in summary {
        println!("| {n} | {rate:.0} | {p95:.2} | {share:.0}% |");
    }
}
