use rspigot_entities::{EntityKind, EntityTypeId};
use rspigot_items::EquipmentSlot;

use crate::item::ItemStack;
use crate::stack_components::{self, EntityTypes};

const WORDS: usize = 4;
const ENTRIES: usize = 4;

const _: () = assert!(EntityKind::ALL.len() <= WORDS * 64);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct EntityKindSet([u64; WORDS]);

impl EntityKindSet {
    pub fn insert(&mut self, kind: EntityKind) {
        let index = kind as usize;
        self.0[index / 64] |= 1 << (index % 64);
    }

    pub fn contains(&self, kind: EntityKind) -> bool {
        let index = kind as usize;
        self.0[index / 64] & (1 << (index % 64)) != 0
    }

    pub fn of(types: &EntityTypes) -> Self {
        let mut set = Self::default();
        match types {
            EntityTypes::Ids(ids) => {
                for kind in ids.iter().filter_map(|id| EntityKind::from_name(id)) {
                    set.insert(kind);
                }
            }
            EntityTypes::Tag(name) => {
                let ids = rspigot_data::tags::tag("minecraft:entity_type", name).unwrap_or(&[]);
                for kind in ids
                    .iter()
                    .filter_map(|id| u16::try_from(*id).ok())
                    .filter_map(|id| EntityKind::from_id(EntityTypeId(id)))
                {
                    set.insert(kind);
                }
            }
        }
        set
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Concealment {
    entries: [(EntityKindSet, f32); ENTRIES],
    len: u8,
}

impl Concealment {
    pub fn of<'a>(equipment: impl Iterator<Item = (EquipmentSlot, &'a ItemStack)>) -> Self {
        let mut concealment = Self::default();
        for (slot, stack) in equipment {
            if usize::from(concealment.len) == ENTRIES {
                break;
            }
            let Some(visibility) = stack_components::mob_visibility(stack) else {
                continue;
            };
            if stack_components::equippable(stack).is_none_or(|equippable| equippable.slot != slot)
            {
                continue;
            }
            concealment.entries[usize::from(concealment.len)] = (
                EntityKindSet::of(&visibility.targets),
                visibility.visibility,
            );
            concealment.len += 1;
        }
        concealment
    }

    pub fn factor(&self, looker: EntityKind) -> f64 {
        self.entries[..usize::from(self.len)]
            .iter()
            .filter(|(set, _)| set.contains(looker))
            .fold(1.0, |factor, (_, visibility)| {
                factor * f64::from(*visibility)
            })
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU8;

    use rspigot_items::ItemKind;
    use rspigot_nbt::Compound;

    use super::*;

    fn stack(kind: ItemKind) -> ItemStack {
        ItemStack::new(kind.id(), NonZeroU8::MIN)
    }

    fn worn(stack: &ItemStack, slot: EquipmentSlot) -> Concealment {
        Concealment::of(std::iter::once((slot, stack)))
    }

    #[test]
    fn a_zombie_head_on_the_head_halves_the_range_for_zombies_only() {
        let head = stack(ItemKind::ZombieHead);
        let concealment = worn(&head, EquipmentSlot::Head);
        assert_eq!(concealment.factor(EntityKind::Zombie), 0.5);
        assert_eq!(concealment.factor(EntityKind::Skeleton), 1.0);
    }

    #[test]
    fn a_head_in_the_main_hand_hides_nothing() {
        let head = stack(ItemKind::ZombieHead);
        assert_eq!(
            worn(&head, EquipmentSlot::Mainhand).factor(EntityKind::Zombie),
            1.0
        );
    }

    #[test]
    fn a_removed_component_hides_nothing() {
        let mut head = stack(ItemKind::ZombieHead);
        head.components
            .insert(stack_components::MOB_VISIBILITY.removed, Compound::new());
        assert_eq!(
            worn(&head, EquipmentSlot::Head).factor(EntityKind::Zombie),
            1.0
        );
    }

    #[test]
    fn a_set_component_on_a_helmet_targets_a_tag_or_an_id() {
        let mut helmet = stack(ItemKind::IronHelmet);
        helmet.components.insert(
            stack_components::MOB_VISIBILITY.name,
            Compound::new()
                .with("targeting_entity_types", "minecraft:skeleton")
                .with("visibility", 0.25f32),
        );
        let concealment = worn(&helmet, EquipmentSlot::Head);
        assert_eq!(concealment.factor(EntityKind::Skeleton), 0.25);
        assert_eq!(concealment.factor(EntityKind::Zombie), 1.0);
        helmet.components.insert(
            stack_components::MOB_VISIBILITY.name,
            Compound::new()
                .with("targeting_entity_types", "#minecraft:skeletons")
                .with("visibility", 0.25f32),
        );
        let concealment = worn(&helmet, EquipmentSlot::Head);
        assert_eq!(concealment.factor(EntityKind::Skeleton), 0.25);
        assert_eq!(concealment.factor(EntityKind::Zombie), 1.0);
    }

    #[test]
    fn several_pieces_multiply() {
        let head = stack(ItemKind::ZombieHead);
        let mut helmet = stack(ItemKind::IronHelmet);
        helmet.components.insert(
            stack_components::MOB_VISIBILITY.name,
            Compound::new()
                .with("targeting_entity_types", "minecraft:zombie")
                .with("visibility", 0.5f32),
        );
        let concealment = Concealment::of(
            [(EquipmentSlot::Head, &head), (EquipmentSlot::Head, &helmet)].into_iter(),
        );
        assert_eq!(concealment.factor(EntityKind::Zombie), 0.25);
    }

    #[test]
    fn an_empty_concealment_is_neutral() {
        assert_eq!(Concealment::default().factor(EntityKind::Zombie), 1.0);
    }
}
