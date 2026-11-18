//! Prints the JSON Schema of `EvalTask` and `Score` (with everything they reference) to stdout.
//! `packages/eval/scripts/generate.mjs` turns it into `src/generated/eval-types.ts`.

use fin_eval::{EvalTask, Score};
use schemars::{SchemaGenerator, generate::SchemaSettings};
use serde_json::json;

fn main() {
    let mut generator = SchemaGenerator::new(SchemaSettings::draft2020_12());
    generator.subschema_for::<EvalTask>();
    generator.subschema_for::<Score>();
    let schema = json!({
        "$schema": "https://json-schema.org/draft/2020-12/schema",
        "title": "FinEval",
        "$defs": generator.take_definitions(true),
    });
    println!(
        "{}",
        serde_json::to_string_pretty(&schema).expect("the schema serialises")
    );
}
