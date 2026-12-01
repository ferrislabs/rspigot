use std::num::NonZeroU8;

use rspigot_blocks::BlockKind;
use rspigot_domain::entity::{Aabb, Entity, EntityState};
use rspigot_domain::entity::{cushion, hanging};
use rspigot_domain::item::ItemStack;
use rspigot_domain::player::{GameMode, PlayerId};
use rspigot_domain::{BlockPos, EntityId, ItemId};
use rspigot_entities::EntityKind as Kind;
use rspigot_items::ItemKind;

use crate::commands::surface_commands::profile_component;
use crate::events::ClientEvent;
use crate::interact::box_distance_squared;
use crate::ports::ClientLink;
use crate::server::{Audience, Server};
use crate::vehicles::drop_item_of;
use rspigot_domain::text::Component;

const PICK_BLOCK_BUFFER: f64 = 1.0;

fn single(item: ItemId) -> ItemStack {
    ItemStack::new(item, NonZeroU8::MIN)
}

fn pick_result(entity: &Entity) -> Option<ItemStack> {
    let kind = entity.base.kind;
    if matches!(entity.state, EntityState::Cushion(_)) {
        let name = cushion::cushion_item_name(cushion::color(&entity.base));
        return ItemKind::from_name(&name).map(|item| single(item.id()));
    }
    if hanging::is_frame(kind) {
        return Some(hanging::item(&entity.base).map_or_else(
            || {
                single(
                    if kind == Kind::GlowItemFrame {
                        ItemKind::GlowItemFrame
                    } else {
                        ItemKind::ItemFrame
                    }
                    .id(),
                )
            },
            Clone::clone,
        ));
    }
    let item = match kind {
        Kind::Painting => ItemKind::Painting,
        Kind::ArmorStand => ItemKind::ArmorStand,
        Kind::LeashKnot => ItemKind::Lead,
        Kind::EndCrystal => ItemKind::EndCrystal,
        Kind::SpawnerMinecart => ItemKind::Minecart,
        Kind::CommandBlockMinecart => ItemKind::CommandBlockMinecart,
        other if other.extends("AbstractMinecart") || other.extends("AbstractBoat") => {
            drop_item_of(other)?
        }
        other => return other.spawn_egg().map(|egg| single(ItemId(egg))),
    };
    Some(single(item.id()))
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn handle_pick_block(&mut self, id: PlayerId, pos: BlockPos, include_data: bool) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let reach = crate::health::block_interaction_range(player) + PICK_BLOCK_BUFFER;
        let cube = Aabb::new(
            f64::from(pos.x),
            f64::from(pos.y),
            f64::from(pos.z),
            f64::from(pos.x) + 1.0,
            f64::from(pos.y) + 1.0,
            f64::from(pos.z) + 1.0,
        );
        if box_distance_squared(&cube, player.eye_position()) >= reach * reach {
            return;
        }
        let Some(state) = self.world.chunks.block(pos) else {
            return;
        };
        let Some(item) = state.kind().and_then(BlockKind::item) else {
            return;
        };
        let mut stack = single(ItemId(item));
        if include_data
            && player.game_mode == GameMode::Creative
            && player.operator
            && let Some(entity) = self
                .world
                .chunks
                .get(pos.chunk())
                .and_then(|chunk| chunk.block_entity(pos))
        {
            stack.components =
                crate::block_components::pick_data(&entity.data, &entity.kind.to_string());
        }
        self.try_pick_item(id, stack);
    }

    pub(crate) fn handle_pick_entity(
        &mut self,
        id: PlayerId,
        target: EntityId,
        include_data: bool,
    ) {
        if !self.within_entity_reach(id, target) {
            return;
        }
        if include_data && self.can_use_game_master_blocks(id) {
            self.send_fetched_profile(id, target);
        }
        let Some(stack) = self.entities.store.get(target).and_then(pick_result) else {
            return;
        };
        self.try_pick_item(id, stack);
    }

    fn send_fetched_profile(&mut self, id: PlayerId, target: EntityId) {
        let found = self
            .players
            .values()
            .find(|player| player.entity_id == target)
            .map(|player| player.profile.clone())
            .or_else(|| {
                self.entities
                    .npcs
                    .get(target)
                    .map(|npc| npc.list_entry().profile)
            });
        let Some(profile) = found else {
            return;
        };
        let shown = self
            .holder_display_name(&profile.name)
            .unwrap_or_else(|| Component::text(profile.name.clone()));
        self.push(
            Audience::One(id),
            ClientEvent::system(Component::translatable(
                "commands.fetchprofile.entity.success",
                vec![shown, profile_component(&profile)],
            )),
        );
    }

    fn try_pick_item(&mut self, id: PlayerId, stack: ItemStack) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let infinite = player.game_mode == GameMode::Creative;
        match player.inventory.find_matching(&stack) {
            None if infinite => player.inventory.add_and_pick(stack),
            None => {}
            Some(slot) if slot < 9 => player.inventory.selected_hotbar = slot as u8,
            Some(slot) => player.inventory.pick_slot(slot),
        }
        let selected = player.inventory.selected_hotbar;
        player.link.send(ClientEvent::HeldSlot(selected));
        self.sync_inventory(id);
        self.broadcast_held_item(id);
    }
}
