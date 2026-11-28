//! Export (sub-project 6E; spec §9): what a `media.render` job produces and what is refused before
//! one is submitted. Pure: no I/O, no clocks; builds for `wasm32-unknown-unknown`.
//!
//! The submodules arrive with their tasks (6E plan, Batch A–B):
//! - `template`: format templates as data (`FormatTemplate`, spec §9.2), the first-party
//!   templates in `templates/*.json` and `parse`, the one entry a content-pack template also
//!   goes through (Decision 2, Task 2b);
//! - `severity`: every skip code a frame can carry, refusing or warning (Decision 11);
//! - `fit`: the output size, the letterbox viewport, bitrates and H.264 levels, integer maths
//!   only (Decisions 3, 7; `scripts/check-eval-floats.mjs` holds it);
//! - `choose`: the export encoder choice over the capability answer (Decision 5);
//! - `facts`: the pre-submit facts `fin-node`'s `renderFacts` reads (Decision 9, Task 7a);
//! - `preflight`: one pure function over the pre-submit facts (Decision 9);
//! - `template_sides`: the size class each Lottie template is checked at before an export
//!   (Task 19, #238).

pub mod choose;
pub mod facts;
pub mod fit;
pub mod preflight;
pub mod severity;
pub mod template;
pub mod template_sides;

pub use template::FormatTemplate;
