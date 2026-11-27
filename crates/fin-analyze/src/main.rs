//! `fin-analyze`: the bundled analyzers' plugin binary (sub-project 8 spec §8.1). It speaks the
//! `fin-jobs` envelope through the plugin SDK and serves cold `plugin.analyze` v1 jobs of the
//! `speech` analyzer ([`fin_analyze::host_io::serve`], 8C Task 26); it has no commands.

use fin_analyze::host_io;
use fin_analyze::speech::Options;
use fin_plugin_sdk::prelude::*;

#[derive(Default)]
struct Analyze;

impl Plugin for Analyze {
    const ANALYZERS: bool = true;

    fn analyzer(&mut self, host: &Host, call: AnalyzerCall) -> Result<AnalyzeResult, PluginError> {
        host_io::serve(host, &call, Options::default())
    }
}

fin_plugin_sdk::main!(Analyze);
