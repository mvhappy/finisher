//! `fin-analyze`: the bundled analyzers' plugin binary (sub-project 8 spec §8.1). It speaks the
//! `fin-jobs` envelope through the plugin SDK; the `speech` analyzer's `analyze` jobs are 8C
//! Task 12's. Until then it answers every command as unknown.

use fin_plugin_sdk::prelude::*;

#[derive(Default)]
struct Analyze;

impl Plugin for Analyze {
    fn command(&mut self, _host: &Host, call: CommandCall) -> Result<CommandOut, PluginError> {
        Err(call.unknown())
    }
}

fin_plugin_sdk::main!(Analyze);
