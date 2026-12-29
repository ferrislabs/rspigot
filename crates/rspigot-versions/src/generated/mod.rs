mod metadata;
mod plan;
mod registries;
mod tables;

pub(crate) use metadata::{absent, metadata};
pub(crate) use plan::{gaps, plan};
pub(crate) use registries::{BLOCK_STATE_COUNT, ENTRY_COUNTS};
pub use registries::{REFERENCE, StaticRegistry};
pub(crate) use tables::{bed_block_entity_type, tables};
