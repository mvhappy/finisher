//! The error catalogue (arch D51, #323): every error code Finisher raises, with its class and
//! the type of its details, declared once as Rust rows in per-feature modules (`codes/`).

mod class;
pub mod codes;

pub use class::Class;

/// One row of the catalogue.
#[derive(Debug, Clone, Copy)]
pub struct Entry {
    pub code: &'static str,
    pub class: Class,
    /// The feature module the row is declared in.
    pub feature: &'static str,
}

impl Entry {
    /// A row whose details are not typed yet (any JSON object).
    pub const fn open(feature: &'static str, code: &'static str, class: Class) -> Entry {
        Entry { code, class, feature }
    }
}

/// Every row, feature by feature.
pub fn entries() -> impl Iterator<Item = &'static Entry> {
    codes::ALL.iter().flat_map(|f| f.iter())
}
