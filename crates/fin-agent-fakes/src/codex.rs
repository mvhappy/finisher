//! `fake-codex`: argv parsing, configuration, the script, threads and the JSON-RPC runner.
//!
//! A stand-in for `codex app-server --listen stdio://` (codex-cli 0.167.0), shaped after what
//! plan 7E's Task 0 saw on the real binary. See the crate documentation for the script and the
//! observed file.

mod argv;
mod config;
mod config_check;
mod fixture;
mod host;
mod observed;
mod params;
mod patch_fs;
mod policy;
mod runner;
mod script;
mod threads;
mod toml_doc;
mod toml_value;

/// Runs the fake with the arguments after `argv[0]`; returns the process exit code.
pub fn run(args: Vec<String>) -> i32 {
    if args.first().map(String::as_str) == Some(host::COMMAND) {
        return host::main(&args[1..]);
    }
    runner::main(args)
}
