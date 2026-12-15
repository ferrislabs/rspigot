use std::num::NonZeroU8;

use rspigot_data::variants::VariantFamily;
use rspigot_domain::entity::species;
use rspigot_domain::entity::{Entity, EntityBase};
use rspigot_domain::item::ItemStack;
use rspigot_domain::jukebox;
use rspigot_domain::{BlockPos, EntityId};
use rspigot_entities::EntityKind;
use rspigot_items::ItemId;

use rspigot_domain::player::PlayerId;

use crate::advancements::AdvancementEvent;
use crate::loot::LootEntity;
use crate::ports::ClientLink;
use crate::server::Server;

const JUKEBOX_PLAYABLE: &str = "minecraft:jukebox_playable";
const SONG: &str = "song";

fn variant_component(base: &EntityBase) -> Option<(&'static str, &'static str)> {
    let family = match base.kind {
        EntityKind::Cat => VariantFamily::Cat,
        EntityKind::Wolf => VariantFamily::Wolf,
        _ => return None,
    };
    let key = match family {
        VariantFamily::Cat => "minecraft:cat/variant",
        _ => "minecraft:wolf/variant",
    };
    Some((
        key,
        species::variant_name(family, species::variant(base, family)),
    ))
}

pub(crate) fn unplaced_entity(entity: &Entity) -> LootEntity {
    let mut facts = crate::mobs::loot_facts_of(entity);
    facts
        .components
        .extend(variant_component(&entity.base).map(|(key, value)| (key, value.to_owned())));
    facts
}

pub(crate) fn with_defaults(mut stack: ItemStack) -> ItemStack {
    if !stack.components.contains_key(JUKEBOX_PLAYABLE)
        && let Some(song) = jukebox::song_of(&stack)
    {
        stack.components.insert(
            JUKEBOX_PLAYABLE,
            rspigot_nbt::Compound::new().with(SONG, song.name),
        );
    }
    stack
}

pub(crate) fn stack_of(item: u16) -> ItemStack {
    with_defaults(ItemStack::new(ItemId(item), NonZeroU8::MIN))
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn event_entity(&self, id: EntityId) -> Option<LootEntity> {
        let mut facts = self.live_loot_facts(id)?;
        if let Some(entity) = self.entities.store.get(id) {
            facts.components.extend(
                variant_component(&entity.base).map(|(key, value)| (key, value.to_owned())),
            );
        }
        Some(facts)
    }

    pub(crate) fn item_used_on_block(
        &mut self,
        id: PlayerId,
        stack: Option<&ItemStack>,
        pos: BlockPos,
    ) {
        let mut event = AdvancementEvent::named("minecraft:item_used_on_block");
        event.item = stack.map(|stack| stack.item.0);
        event.tool = stack.cloned();
        event.at = Some(pos);
        self.trigger_event(id, event);
    }
}
