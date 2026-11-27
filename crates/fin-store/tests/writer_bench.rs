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
//! - in `baseline` no write acquires (each branch is held from its create); the time the create
//!   took to hold `main` is printed once per N.
//!
//! Reads: `read engine wait`; tick: `tick step under engine` (each `with` of the phased tick).
//!
//! `FIN_BENCH_MODE` (U2 stage 3 Task 10.3): `a1` (default) is the (a′) build: finisherd's lock is
//! per branch (a FIFO lock per branch here; the project lock they hold shared has no exclusive
//! holder in a run, so it is left out), and a write runs its folder phase (`Store::write_phase`:
//! acquisition, D2's pass, the fence) taking the engine only between its steps, then the engine
//! for its transaction (`Store::write_in_phase`). Each branch's lease is let go before the run,
//! so a writer's first commit acquires it (`lease acquisition`, that phase's time). Rows of
//! (a′): `branch lock wait` / `under branch lock`, `folder phase` (all of it) and `phase engine
//! wait` (its steps' waits for the engine, summed per write), `engine wait` (the transaction's
//! wait for the engine once through the door), `door wait` (fin-node's door, `door.rs`: in a1 every
//! entry to the engine, the reader's and the tick's too, goes through it in arrival order), `txn queue` (phase end → planning's start: the
//! wait for other writes' transactions alone). `baseline` is Task 0's model (one `commitLock`, no phase).
//!
//! `FIN_BENCH_MIX`: `insert` (Task 0's: one insert at the head per tx) or `mixed` (default): every
//! third tx inserts five items, and every fourth is written against the head two records back,
//! so the store rebases it over them (planning's share is biased low by inserts at the head).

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

/// One commit's timestamps (module docs). In (a′) `commit_lock` is the branch lock's.
struct Commit {
    request: Instant,
    commit_lock: Instant,
    /// (a′): the folder phase's end, and its steps' waits for the engine (summed).
    phase: Option<(Instant, Duration)>,
    /// (a′): this write's phase acquired its branch's lease.
    acquired: bool,
    /// When it was through the door (a′; else when it asked for the engine).
    turn: Instant,
    engine: Instant,
    plan_start: Instant,
    plan_end: Instant,
    done: Instant,
    engine_released: Instant,
    commit_lock_released: Instant,
}

/// A write's view of the engine mutex in its folder phase (through the door): each step's wait
/// is summed.
struct PhaseAccess<'a> {
    engine: &'a Mutex<Store>,
    door: &'a FifoLock,
    waited: Duration,
}

impl StoreAccess for PhaseAccess<'_> {
    fn with<R>(&mut self, f: impl FnOnce(&mut Store) -> R) -> Option<R> {
        let t = Instant::now();
        let _in = self.door.lock();
        let mut s = self.engine.lock().unwrap();
        self.waited += t.elapsed();
        let r = f(&mut s);
        let _ = s.take_events();
        Some(r)
    }
}

/// What a run models (module docs).
#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Baseline,
    A1,
}

/// The ops and base of commit `c` of a writer at head `head` (module docs, `FIN_BENCH_MIX`).
fn shape(mixed: bool, c: usize, head: u64, a: &str) -> (u64, Vec<Op>) {
    let n = if mixed && c % 3 == 2 { 5 } else { 1 };
    let ops = (0..n)
        .map(|i| {
            let mut op = insert(0, a);
            if let Op::ItemInsert(x) = &mut op {
                x.id = format!("$c{i}");
            }
            op
        })
        .collect();
    let base = if mixed && c % 4 == 3 {
        head.saturating_sub(2)
    } else {
        head
    };
    (base, ops)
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

/// The tick's view of the engine mutex (through the door in a1), timing each step it holds it
/// for.
struct Access<'a> {
    engine: &'a Mutex<Store>,
    door: Option<&'a FifoLock>,
    held: &'a Mutex<Vec<Duration>>,
}

impl StoreAccess for Access<'_> {
    fn with<R>(&mut self, f: impl FnOnce(&mut Store) -> R) -> Option<R> {
        let _in = self.door.map(FifoLock::lock);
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

fn run(root: PathBuf, n: usize, commits: usize, items: usize, mode: Mode, mixed: bool) -> Run {
    let (mut store, branches, acquired) = project(&root, n, items);
    if mode == Mode::A1 {
        // Each writer's first commit acquires its branch (module docs).
        for b in &branches {
            store.release_for_test(b);
        }
    }
    let (_, p) = store.snapshot(MAIN).unwrap();
    let a = p.assets.keys().next().unwrap().clone();
    let engine = Arc::new(Mutex::new(store));
    let commit_lock = Arc::new(FifoLock::default());
    let branch_locks: Arc<Vec<FifoLock>> = Arc::new((0..n).map(|_| FifoLock::default()).collect());
    // fin-node's door (`door.rs`, a1 only): every entry to the engine in arrival order.
    let door = Arc::new(FifoLock::default());
    let stop = Arc::new(AtomicBool::new(false));
    let start = Arc::new(Barrier::new(n + 1));
    let tick_held = Arc::new(Mutex::new(Vec::new()));
    let ticker = {
        let (engine, stop, held, door) = (
            engine.clone(),
            stop.clone(),
            tick_held.clone(),
            door.clone(),
        );
        std::thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                let mut access = Access {
                    engine: &engine,
                    door: (mode == Mode::A1).then_some(&*door),
                    held: &held,
                };
                Store::tick_phased(&mut access, Instant::now(), LIGHT).unwrap();
                std::thread::sleep(Duration::from_millis(500));
            }
        })
    };
    let reader = {
        let (engine, stop, branches, door) =
            (engine.clone(), stop.clone(), branches.clone(), door.clone());
        std::thread::spawn(move || {
            let mut waits = Vec::new();
            let mut i = 0;
            while !stop.load(Ordering::Relaxed) {
                let t = Instant::now();
                let entry = (mode == Mode::A1).then(|| door.lock());
                let s = engine.lock().unwrap();
                waits.push(t.elapsed());
                let _ = s.snapshot(&branches[i % branches.len()]).unwrap();
                drop(s);
                drop(entry);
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
            let (engine, commit_lock, branch_locks, door, start, a) = (
                engine.clone(),
                commit_lock.clone(),
                branch_locks.clone(),
                door.clone(),
                start.clone(),
                a.clone(),
            );
            std::thread::spawn(move || {
                start.wait();
                (0..commits)
                    .map(|c| {
                        let request = Instant::now();
                        let held = match mode {
                            Mode::Baseline => commit_lock.lock(),
                            Mode::A1 => branch_locks[w].lock(),
                        };
                        let commit_lock_at = Instant::now();
                        let (phase, prepared, acquired) = match mode {
                            Mode::Baseline => (None, None, false),
                            Mode::A1 => {
                                let mut access = PhaseAccess {
                                    engine: &engine,
                                    door: &door,
                                    waited: Duration::ZERO,
                                };
                                let was = {
                                    let _in = door.lock();
                                    engine.lock().unwrap().lease_state_of(&branch)
                                };
                                let p = Store::write_phase(&mut access, &[branch.as_str()])
                                    .unwrap()
                                    .expect("the store is there");
                                let acquired =
                                    !matches!(was, fin_store::lease::LeaseState::Held { .. });
                                (Some((Instant::now(), access.waited)), Some(p), acquired)
                            }
                        };
                        let entry = (mode == Mode::A1).then(|| door.lock());
                        let turn_at = Instant::now();
                        let mut s = engine.lock().unwrap();
                        let engine_at = Instant::now();
                        let head = s.head(&branch);
                        let (base, ops) = shape(mixed, c, head, &a);
                        let t = tx(format!("w{w}-{c}"), &branch, base, ops);
                        match prepared {
                            Some(p) => s.write_in_phase(p, |s| s.commit(t)).unwrap(),
                            None => s.commit(t).unwrap(),
                        };
                        let done = Instant::now();
                        let (plan_start, plan_end) = Store::take_plan_marks_for_test()
                            .expect("the commit planned on this thread");
                        drop(s);
                        let engine_released = Instant::now();
                        drop(entry);
                        drop(held);
                        Commit {
                            request,
                            commit_lock: commit_lock_at,
                            phase,
                            acquired,
                            turn: turn_at,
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
        let (lock, under) = match mode {
            Mode::Baseline => ("commitLock wait", "under commitLock"),
            Mode::A1 => ("branch lock wait", "under branch lock"),
        };
        out.push(lock, c.commit_lock - c.request);
        out.push(under, c.commit_lock_released - c.commit_lock);
        let ready = match c.phase {
            Some((end, waited)) => {
                out.push("folder phase", end - c.commit_lock);
                out.push("phase engine wait", waited);
                out.push("txn queue", c.plan_start - end);
                if c.acquired {
                    out.push("lease acquisition", end - c.commit_lock);
                }
                end
            }
            None => c.commit_lock,
        };
        if mode == Mode::A1 {
            out.push("door wait", c.turn - ready);
        }
        out.push("engine wait", c.engine - c.turn);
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

const ROWS: [&str; 18] = [
    "commitLock wait",
    "under commitLock",
    "branch lock wait",
    "under branch lock",
    "folder phase",
    "phase engine wait",
    "lease acquisition",
    "txn queue",
    "door wait",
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
    let mode = match var("FIN_BENCH_MODE", "a1").as_str() {
        "baseline" => Mode::Baseline,
        "a1" => Mode::A1,
        other => panic!("FIN_BENCH_MODE {other:?}: baseline or a1"),
    };
    let mixed = match var("FIN_BENCH_MIX", "mixed").as_str() {
        "insert" => false,
        "mixed" => true,
        other => panic!("FIN_BENCH_MIX {other:?}: insert or mixed"),
    };
    let base = std::env::var_os("FIN_BENCH_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    println!(
        "writer_bench: mode {}, mix {}, {commits} commits per writer, {items} items on main, \
         ms p50/p95/max",
        if mode == Mode::A1 { "a1" } else { "baseline" },
        if mixed { "mixed" } else { "insert" },
    );
    let mut summary = Vec::new();
    for n in ns {
        let tmp = tempfile::tempdir_in(&base).unwrap();
        let Run {
            samples: s,
            rate,
            acquired,
            plan_share: share,
        } = run(tmp.path().to_path_buf(), n, commits, items, mode, mixed);
        println!(
            "\nN = {n}: {rate:.0} commits/s; the create held the lease after {:.1} ms",
            ms(acquired)
        );
        println!("| metric | p50 | p95 | max |\n|---|---:|---:|---:|");
        for row in ROWS.iter().filter(|r| !s.get(r).is_empty()) {
            let (p50, p95, max) = pct(&s.get(row));
            println!("| {row} | {p50:.2} | {p95:.2} | {max:.2} |");
        }
        println!("| plan share (Σplanning/Σtxn) | {share:.0}% | | |");
        summary.push((
            n,
            rate,
            pct(&s.get("wait for txn")).1,
            pct(&s.get("txn queue")).1,
            share,
        ));
    }
    println!(
        "\n| N | commits/s | p95 wait for txn (ms) | p95 txn queue (ms) | plan share |\n\
         |---:|---:|---:|---:|---:|"
    );
    for (n, rate, p95, queue, share) in summary {
        println!("| {n} | {rate:.0} | {p95:.2} | {queue:.2} | {share:.0}% |");
    }
}
