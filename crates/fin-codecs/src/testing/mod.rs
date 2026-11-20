//! Test doubles for backend choice and `ENCODER_HUNG` (feature `testing`, never shipped), the AV1
//! test stream writer and the stateless decoders' fuzz bodies.

pub mod av1_streams;
pub mod av1w;
pub mod fake;
pub mod fuzz;
