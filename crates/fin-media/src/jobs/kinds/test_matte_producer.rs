//! `media.testMatteProducer` v1 (6D Task 17): the matte producer the worker runs in test-hooks
//! builds only; its params are known to every build.

use schemars::SchemaGenerator;

use crate::jobs::{MediaKind, MediaParams, TestMatteProducerParams, TestMatteProducerResult};

pub const NAME: &str = "media.testMatteProducer";
pub const VERSION: u32 = 1;
pub const ORDER: u32 = 180;
pub const KIND: MediaKind<TestMatteProducerParams> = MediaKind::new(NAME, VERSION);

impl MediaParams for TestMatteProducerParams {}

pub fn register_schemas(g: &mut SchemaGenerator) {
    g.subschema_for::<TestMatteProducerParams>();
    g.subschema_for::<TestMatteProducerResult>();
}
