mod generated;
mod metadata;
mod plan;
mod table;

use rspigot_protocol::Protocol;

use generated::{BLOCK_STATE_COUNT, ENTRY_COUNTS};
pub use generated::{REFERENCE, StaticRegistry};
pub use plan::{
    ConfigPlan, ExtraTag, ExtraTags, RegistryGaps, SyncedData, SyncedEntries, TagEntries,
};
use table::{Tables, image, image_of_id};

const AIR_STATE: u32 = 0;

#[derive(Debug, Clone, Copy)]
pub struct Ids {
    protocol: Protocol,
    tables: Option<&'static Tables>,
}

impl Ids {
    pub fn of(protocol: Protocol) -> Ids {
        Ids {
            protocol,
            tables: generated::tables(protocol),
        }
    }

    pub fn protocol(self) -> Protocol {
        self.protocol
    }

    pub fn bed_block_entity_type(self) -> Option<i32> {
        generated::bed_block_entity_type(self.protocol)
    }

    pub fn config_plan(self) -> &'static ConfigPlan {
        generated::plan(self.protocol)
    }

    pub fn registry_gaps(self) -> &'static RegistryGaps {
        generated::gaps(self.protocol)
    }

    pub fn metadata_index(self, entity_type: i32, reference: u8) -> Option<u8> {
        if generated::absent(self.protocol).contains(&entity_type) {
            return None;
        }
        metadata::client_index(generated::metadata(self.protocol), entity_type, reference)
    }

    #[inline]
    pub fn block_state(self, reference: u32) -> u32 {
        match self.tables {
            Some(tables) => image(tables.block_states, reference).unwrap_or(AIR_STATE),
            None => reference,
        }
    }

    pub fn block_state_count(self) -> u32 {
        match self.tables {
            Some(tables) => tables.block_state_count,
            None => BLOCK_STATE_COUNT,
        }
    }

    pub fn to_client(self, registry: StaticRegistry, reference: i32) -> Option<i32> {
        match self.tables {
            Some(tables) => image_of_id(tables.registries[registry as usize]?.to_client, reference),
            None => known_in_reference(registry, reference),
        }
    }

    pub fn native_image(self, registry: StaticRegistry, reference: i32) -> Option<i32> {
        self.to_client(registry, reference)
            .filter(|client| self.to_reference(registry, *client) == Some(reference))
    }

    pub fn to_reference(self, registry: StaticRegistry, client: i32) -> Option<i32> {
        match self.tables {
            Some(tables) => image_of_id(tables.registries[registry as usize]?.to_reference, client),
            None => known_in_reference(registry, client),
        }
    }
}

fn known_in_reference(registry: StaticRegistry, id: i32) -> Option<i32> {
    (0..ENTRY_COUNTS[registry as usize])
        .contains(&id)
        .then_some(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use table::{Range, RegistryTables};

    const TABLES: Tables = {
        let mut registries = [None; generated::ENTRY_COUNTS.len()];
        registries[StaticRegistry::Item as usize] = Some(RegistryTables {
            to_client: &[Range::new(0, 2, 7), Range::new(5, 1, i32::MAX)],
            to_reference: &[Range::new(7, 2, -7)],
        });
        Tables {
            registries,
            block_states: &[Range::new(1, 2, 3)],
            block_state_count: 9,
        }
    };

    fn other() -> Ids {
        Ids {
            protocol: REFERENCE,
            tables: Some(&TABLES),
        }
    }

    #[test]
    fn a_table_converts_ids_in_each_direction() {
        let ids = other();
        assert_eq!(ids.to_client(StaticRegistry::Item, 1), Some(8));
        assert_eq!(ids.to_reference(StaticRegistry::Item, 8), Some(1));
        assert_eq!(ids.to_client(StaticRegistry::Item, 2), None);
        assert_eq!(ids.to_reference(StaticRegistry::Item, 1), None);
    }

    #[test]
    fn a_negative_or_oversized_id_has_no_image() {
        let ids = other();
        for id in [-1, i32::MIN, i32::MAX] {
            assert_eq!(ids.to_client(StaticRegistry::Item, id), None);
            assert_eq!(ids.to_reference(StaticRegistry::Item, id), None);
        }
        assert_eq!(ids.to_client(StaticRegistry::Item, 5), None);
    }

    #[test]
    fn a_registry_without_a_table_has_no_image() {
        assert_eq!(other().to_client(StaticRegistry::Block, 0), None);
        assert_eq!(other().to_reference(StaticRegistry::Block, 0), None);
    }

    #[test]
    fn a_block_state_without_an_image_is_air() {
        let ids = other();
        assert_eq!(ids.block_state(2), 5);
        assert_eq!(ids.block_state(3), 0);
        assert_eq!(ids.block_state(u32::MAX), 0);
        assert_eq!(ids.block_state_count(), 9);
    }
}
