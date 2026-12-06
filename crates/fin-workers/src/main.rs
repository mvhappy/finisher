//! `fin-workers`: the one worker binary (spec §6.2). Arguments only; the families and helpers
//! are in `families.rs`.
//!
//! ```text
//! fin-workers <family> [--warm]        run a family's worker (stdin/stdout envelope); the engine
//!                                       appends `--warm` for a warm spawn
//! fin-workers media --replay <jobdir> [--params <file>] [--originals-anywhere] [--trust-checks]
//!                    [--reference]      runs a media job directory without a host
//!                                       (`media/replay.rs`): originals from anywhere, the
//!                                       directory's check files granted, the CPU reference
//!                                       drawing a look (test-hooks builds)
//! fin-workers --helper <name>:<variant> run a helper (test builds: test:ok|exitEarly|hang|spawn|call,
//!                                       codec-echo:ok)
//! fin-workers watchdog <host pid>       the Unix host watchdog (`watchdog.rs`)
//! fin-workers --spawn-broker            the Windows host's spawn broker image: created
//!                                       suspended and never resumed; exits 0 at once if it is
//!                                       (first thing in `main`)
//! fin-workers --version                 prints the envelope id
//! ```
//!
//! Exit 2 for usage errors and unknown families or helpers. `fin_sandbox::self_apply` is
//! registered as the self-sandbox entry before anything else runs: a `FIN_SELF_SANDBOX`
//! request (the `worker` profile, plan 7C Decision 3) is applied before `hello` (to every
//! thread from Landlock ABI 8; below it the process must still have one), and any failure
//! exits 78 (fail closed). The encoder-hang deadline reads this process's QoS class
//! (`fin_jobs::qos`, registered with `fin_codecs::set_hang_scale_source`).

mod families;
mod library;
mod media;
#[cfg(test)]
mod test_alone;
#[cfg(feature = "test-hooks")]
mod test_family;
#[cfg(unix)]
mod watchdog;

const USAGE: i32 = 2;

fn usage(msg: &str) -> ! {
    eprintln!("fin-workers: {msg}");
    eprintln!(
        "usage: fin-workers <family> [--warm] | media --metal-archive <file> (macOS) | media --replay <jobdir> [--params <file>] [--originals-anywhere] [--trust-checks] [--reference] | --helper <name>:<variant> | watchdog <host pid> | --version"
    );
    std::process::exit(USAGE)
}

/// The QoS class's deadline scale, times [`test_hang_scale`].
fn hang_scale() -> u32 {
    fin_jobs::qos::current_deadline_scale().saturating_mul(test_hang_scale())
}

/// #982: `FIN_TEST_HANG_SCALE=<n>` (at least 1) multiplies the encoder and decoder sessions' hang
/// deadlines (`ENCODER_HUNG`, `DECODER_HUNG`), so a test's worker on a loaded host is not cut by
/// the product's wall-clock watchdog (Decision 20). Never a VM gate check's: that is a fixed
/// 8 s at any scale (`fin_codecs::vm_gate_check_deadline`, #228).
/// Read only in a `test-hooks` build: a release worker keeps the product's deadline.
/// The largest test scale: with the QoS scale (20 at most) it keeps every deadline an `Instant`
/// can be moved by.
#[cfg(feature = "test-hooks")]
const MAX_TEST_HANG_SCALE: u32 = 1000;

#[cfg(feature = "test-hooks")]
fn test_hang_scale() -> u32 {
    static SCALE: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *SCALE.get_or_init(|| match std::env::var("FIN_TEST_HANG_SCALE") {
        Err(_) => 1,
        Ok(v) => v
            .parse::<u32>()
            .ok()
            .filter(|n| (1..=MAX_TEST_HANG_SCALE).contains(n))
            .unwrap_or_else(|| {
                panic!("FIN_TEST_HANG_SCALE={v:?}: a whole number, 1 to {MAX_TEST_HANG_SCALE}")
            }),
    })
}

#[cfg(not(feature = "test-hooks"))]
fn test_hang_scale() -> u32 {
    1
}

fn main() {
    // The spawn broker (Windows) never runs; should something resume it, it does nothing.
    if std::env::args_os()
        .nth(1)
        .is_some_and(|a| a == "--spawn-broker")
    {
        std::process::exit(0);
    }
    fin_jobs::sandbox::register(fin_sandbox::self_apply);
    // The encoder and decoder hang deadlines scale with this process's QoS class (spec 5 §6.2,
    // #84), and in a test build with `FIN_TEST_HANG_SCALE` (#982).
    fin_codecs::set_hang_scale_source(hang_scale);
    #[cfg(feature = "test-hooks")]
    test_family::capture_start();
    let args: Vec<String> = std::env::args().skip(1).collect();
    #[cfg(feature = "test-hooks")]
    if let Some(code) = test_family::hidden_main(&args) {
        std::process::exit(code);
    }
    let first = args.first().map(String::as_str);
    match first {
        None => usage("no family"),
        Some("--version") => println!("{}", fin_jobs::envelope_id()),
        #[cfg(unix)]
        Some("watchdog") => std::process::exit(watchdog::run(&args[1..])),
        Some("--helper") => {
            let spec = args
                .get(1)
                .map(String::as_str)
                .unwrap_or_else(|| usage("--helper needs <name>:<variant>"));
            if args.len() > 2 {
                usage("too many arguments");
            }
            if families::run_helper(spec).is_none() {
                usage(&format!("unknown helper {spec:?}"));
            }
        }
        Some("media") if args.get(1).is_some_and(|a| a == "--replay") => {
            std::process::exit(media::replay::main(&args[2..]))
        }
        #[cfg(target_os = "macos")]
        Some("media") if args.get(1).is_some_and(|a| a == "--metal-archive") => {
            std::process::exit(media::shader_cache::record_main(&args[2..]))
        }
        Some(family) => {
            let warm = match args.get(1).map(String::as_str) {
                None => false,
                Some("--warm") if args.len() == 2 => true,
                Some(other) => usage(&format!("unknown argument {other:?}")),
            };
            if families::run_family(family, warm).is_none() {
                usage(&format!("unknown family {family:?}"));
            }
        }
    }
}
