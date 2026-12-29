use rspigot_data::registries::{static_entries, static_index};
use rspigot_versions::{Ids, StaticRegistry};

pub(crate) const UNKNOWN_ID: i32 = -1;

pub(crate) fn reference_index(registry: StaticRegistry, name: &str) -> Option<i32> {
    i32::try_from(static_index(registry.name(), name)?).ok()
}

pub(crate) fn client_index(ids: Ids, registry: StaticRegistry, name: &str) -> Option<i32> {
    ids.to_client(registry, reference_index(registry, name)?)
}

pub(crate) fn client_id(ids: Ids, registry: StaticRegistry, reference: i32) -> i32 {
    ids.to_client(registry, reference).unwrap_or(reference)
}

pub(crate) fn client_state(ids: Ids, reference: i32) -> i32 {
    u32::try_from(reference).map_or(reference, |state| ids.block_state(state) as i32)
}

pub(crate) fn reference_name(
    ids: Ids,
    registry: StaticRegistry,
    client: i32,
) -> Option<&'static str> {
    let reference = usize::try_from(ids.to_reference(registry, client)?).ok()?;
    static_entries(registry.name())?.get(reference).copied()
}

#[cfg(test)]
mod tests {
    use rspigot_protocol::Protocol;

    use super::*;

    const ITEMS: &str = "minecraft:item";

    fn ids() -> Ids {
        Ids::of(Protocol::V26_3)
    }

    fn item_count() -> i32 {
        rspigot_data::registries::static_entries(ITEMS)
            .unwrap()
            .len() as i32
    }

    #[test]
    fn a_name_gives_its_index_for_the_reference() {
        let stone = rspigot_data::registries::static_index(ITEMS, "minecraft:stone").unwrap();
        assert_eq!(
            client_index(ids(), StaticRegistry::Item, "minecraft:stone"),
            Some(stone as i32)
        );
        assert_eq!(
            client_index(ids(), StaticRegistry::Item, "minecraft:nothing"),
            None
        );
    }

    #[test]
    fn an_id_without_image_is_written_unchanged() {
        for n in [0, item_count(), -1, i32::MAX] {
            assert_eq!(client_id(ids(), StaticRegistry::Item, n), n);
        }
    }

    #[test]
    fn a_client_id_names_its_reference_entry() {
        let second = rspigot_data::registries::static_entries(ITEMS).unwrap()[1];
        assert_eq!(reference_name(ids(), StaticRegistry::Item, 1), Some(second));
        for n in [item_count(), -1, i32::MAX] {
            assert_eq!(reference_name(ids(), StaticRegistry::Item, n), None);
        }
    }

    #[test]
    fn a_negative_state_is_left_alone() {
        assert_eq!(client_state(ids(), -1), -1);
        assert_eq!(client_state(ids(), 5), 5);
    }
}
