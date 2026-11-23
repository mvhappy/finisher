//! The error catalogue (arch D51, #323): every error code Finisher raises, with its class and
//! the type of its details, declared once as Rust rows in per-feature modules (`codes/`).
//!
//! The catalogue is exported as JSON Schema (`examples/export_catalogue.rs`) into
//! `@finisher/contracts` (`errors.json`, `src/generated/errors.ts`). Codes are append-only: a
//! code is never renamed, never changes class and is never reused; one nothing raises any more
//! stays as a row marked [`Entry::retired`]. `tests/data/classes.txt` is the ledger of every
//! code's class and `tests/data/untyped.txt` lists the codes whose details are still [`Open`].
//! `fin-errors` depends on `fin-core`, never the reverse; it builds for wasm32.

mod class;
pub mod codes;

use schemars::{JsonSchema, Schema, SchemaGenerator, generate::SchemaSettings};
use serde::de::DeserializeOwned;
use serde_json::{Map, Value, json};

pub use class::Class;
pub use fin_core::Details;

/// The details of a code not typed yet: any JSON object.
pub type Open = Map<String, Value>;

/// One row of the catalogue.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub code: &'static str,
    pub class: Class,
    /// The feature module the row is declared in.
    pub feature: &'static str,
    /// Nothing raises it any more; its class and schema stay for stored errors.
    pub retired: bool,
    /// Its details are [`Open`] (listed in `tests/data/untyped.txt`).
    pub open: bool,
    /// The JSON Schema of its details (named types land in the generator's `$defs`).
    pub schema: fn(&mut SchemaGenerator) -> Schema,
    /// Whether a value is its details: a typed row refuses a field its type does not declare.
    pub check: fn(&Value) -> Result<(), String>,
}

fn schema_of<D: JsonSchema>(g: &mut SchemaGenerator) -> Schema {
    g.subschema_for::<D>()
}

fn check_of<D: DeserializeOwned>(v: &Value) -> Result<(), String> {
    serde_json::from_value::<D>(v.clone())
        .map(drop)
        .map_err(|e| e.to_string())
}

impl Entry {
    /// A row whose details are not typed yet (any JSON object).
    pub const fn open(feature: &'static str, code: &'static str, class: Class) -> Entry {
        Entry {
            code,
            class,
            feature,
            retired: false,
            open: true,
            schema: schema_of::<Open>,
            check: check_of::<Open>,
        }
    }

    /// The row of `D::CODE`, whose details are `D` (declared with `deny_unknown_fields`).
    pub const fn typed<D: Details + JsonSchema + DeserializeOwned>(
        feature: &'static str,
        class: Class,
    ) -> Entry {
        Entry {
            code: D::CODE,
            class,
            feature,
            retired: false,
            open: false,
            schema: schema_of::<D>,
            check: check_of::<D>,
        }
    }

    /// The same row, retired.
    pub const fn retired(self) -> Entry {
        Entry {
            retired: true,
            ..self
        }
    }
}

/// Every row, feature by feature.
pub fn entries() -> impl Iterator<Item = &'static Entry> {
    codes::ALL.iter().flat_map(|f| f.iter())
}

/// The row of `code`, if the catalogue has one.
pub fn find(code: &str) -> Option<&'static Entry> {
    entries().find(|e| e.code == code)
}

/// The class of `code`: its row's, else [`Class::Internal`].
pub fn class_of(code: &str) -> Class {
    find(code).map_or(Class::Internal, |e| e.class)
}

/// The exported catalogue: `{version: 1, codes: [{code, class, feature, retired?, details}], $defs}`.
pub fn catalogue() -> Value {
    let rows: Vec<Entry> = entries().copied().collect();
    catalogue_of(&rows)
}

/// The export of `rows`, sorted by code; deterministic.
pub fn catalogue_of(rows: &[Entry]) -> Value {
    let mut rows = rows.to_vec();
    rows.sort_by_key(|e| e.code);
    let mut g = SchemaGenerator::new(SchemaSettings::draft2020_12());
    let codes: Vec<Value> = rows
        .iter()
        .map(|e| {
            let mut row = json!({
                "code": e.code,
                "class": e.class.name(),
                "feature": e.feature,
                "details": (e.schema)(&mut g).to_value(),
            });
            if e.retired {
                row["retired"] = json!(true);
            }
            row
        })
        .collect();
    let defs: Map<String, Value> = g.take_definitions(true).into_iter().collect();
    json!({ "version": 1, "codes": codes, "$defs": defs })
}

/// The ledger (`tests/data/classes.txt`) for `existing`'s lines and the rows: `CODE<TAB>class`
/// lines, sorted, each once. A line whose code changed class stays beside the new one, so
/// `ledger_holds` names it.
pub fn ledger(existing: &str) -> String {
    let mut lines: Vec<String> = existing
        .lines()
        .filter(|l| !l.is_empty())
        .map(str::to_string)
        .collect();
    lines.extend(entries().map(|e| format!("{}\t{}", e.code, e.class)));
    lines.sort_unstable();
    lines.dedup();
    lines.into_iter().map(|l| l + "\n").collect()
}
