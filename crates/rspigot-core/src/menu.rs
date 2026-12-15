use rspigot_domain::game_event::GameEvent;
use rspigot_domain::item::{OFFHAND_SLOT, Slot, same_item_same_components, stacks_match};
use rspigot_domain::menu::{Clicker, MenuEffect, RESULT_SLOT, RemoteUpdate};
use rspigot_domain::player::{GameMode, PlayerId};
use rspigot_domain::stack_components;
use rspigot_entities::SoundSource;
use rspigot_items::EquipmentSlot as ItemSlot;

use crate::events::{ClientEvent, ContainerClick, EquipmentSlot};
use crate::game_events::GameEventContext;
use crate::player::Player;
use crate::ports::ClientLink;
use crate::server::{Audience, Server};

pub(crate) const MENU_SLOTS: i16 = 46;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Move {
    Click,
    Once(usize),
}

const EQUIPMENT: [EquipmentSlot; 6] = [
    EquipmentSlot::MainHand,
    EquipmentSlot::OffHand,
    EquipmentSlot::Feet,
    EquipmentSlot::Legs,
    EquipmentSlot::Chest,
    EquipmentSlot::Head,
];

pub(crate) type Equipment = [Slot; 6];

const ARMOR_FROM: usize = 2;

fn same_stack(old: &Slot, new: &Slot) -> bool {
    match (old, new) {
        (None, None) => true,
        (Some(old), Some(new)) => same_item_same_components(old, new),
        _ => false,
    }
}

const fn is_slot_of(wire: EquipmentSlot, item: ItemSlot) -> bool {
    matches!(
        (wire, item),
        (EquipmentSlot::Feet, ItemSlot::Feet)
            | (EquipmentSlot::Legs, ItemSlot::Legs)
            | (EquipmentSlot::Chest, ItemSlot::Chest)
            | (EquipmentSlot::Head, ItemSlot::Head)
    )
}

fn equip_event_of(new: &Slot) -> GameEvent {
    if new
        .as_ref()
        .is_some_and(|stack| stack_components::equippable(stack).is_some())
    {
        GameEvent::Equip
    } else {
        GameEvent::Unequip
    }
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn equipment_of(player: &Player<L>) -> Equipment {
        let inventory = &player.inventory;
        [
            inventory.held(),
            inventory.get(OFFHAND_SLOT),
            inventory.get(8),
            inventory.get(7),
            inventory.get(6),
            inventory.get(5),
        ]
        .map(|stack| stack.cloned())
    }

    fn play_equip_sounds(&mut self, id: PlayerId, before: &Equipment) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        if player.game_mode == GameMode::Spectator {
            return;
        }
        let position = player.position;
        let after = Self::equipment_of(player);
        let sounds: Vec<String> = EQUIPMENT
            .iter()
            .zip(before.iter().zip(&after))
            .skip(ARMOR_FROM)
            .filter(|(_, (old, new))| !same_stack(old, new))
            .filter_map(|(slot, (_, new))| {
                let equippable = stack_components::equippable(new.as_ref()?)?;
                is_slot_of(*slot, equippable.slot).then(|| equippable.equip_sound.to_owned())
            })
            .collect();
        for sound in sounds {
            self.play_named_sound(None, position, &sound, SoundSource::Players, 1.0, 1.0);
        }
    }

    pub(crate) fn broadcast_equipment_changes(&mut self, id: PlayerId, before: Equipment) {
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let entity = player.entity_id;
        let position = player.position;
        let after = Self::equipment_of(player);
        let armor_events: Vec<GameEvent> = before
            .iter()
            .zip(&after)
            .skip(ARMOR_FROM)
            .filter(|(old, new)| !same_stack(old, new))
            .map(|(_, new)| equip_event_of(new))
            .collect();
        let slots: Vec<(EquipmentSlot, Slot)> = EQUIPMENT
            .iter()
            .zip(before.iter().zip(after))
            .filter(|(_, (old, new))| !stacks_match(old, new))
            .map(|(slot, (_, new))| (*slot, new))
            .collect();
        if !slots.is_empty() {
            self.push(
                Audience::Trackers(entity),
                ClientEvent::EntityEquipment { entity, slots },
            );
        }
        for event in armor_events {
            self.game_event(event, position, GameEventContext::of(Some(entity)));
        }
    }

    pub(crate) fn apply_inventory_click(
        &mut self,
        id: PlayerId,
        click: &ContainerClick,
        act: Option<Move>,
        full: bool,
    ) -> Slot {
        let player = self.players.get_mut(&id)?;
        let full = full || click.state_id != player.inventory_state;
        player.menu.suppress_remote_updates();
        let before = Self::equipment_of(player);
        let clicker = Clicker {
            infinite_materials: player.game_mode == GameMode::Creative,
            experience_level: player.vitals.experience.level,
        };
        let (moved, effects) = match act {
            Some(Move::Click) => (
                None,
                player.menu.click(
                    &mut player.inventory,
                    click.slot,
                    click.button,
                    click.input,
                    clicker,
                ),
            ),
            Some(Move::Once(slot)) => {
                player
                    .menu
                    .quick_move_once(&mut player.inventory, slot, clicker)
            }
            None => (None, Vec::new()),
        };
        self.apply_menu_effects(id, effects);
        let Some(player) = self.players.get_mut(&id) else {
            return moved;
        };
        for (slot, hash) in &click.changed {
            if !player.menu.receive_remote(*slot, hash.clone()) {
                tracing::debug!("Incorrect slot index: {slot} available slots: {MENU_SLOTS}");
            }
        }
        player.menu.receive_remote_carried(click.carried.clone());
        player.menu.resume_remote_updates();
        if full {
            self.send_inventory(id);
        } else {
            self.sync_inventory(id);
        }
        self.play_equip_sounds(id, &before);
        self.broadcast_equipment_changes(id, before);
        moved
    }

    pub(crate) fn close_inventory_menu(&mut self, id: PlayerId) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let before = Self::equipment_of(player);
        let effects = player.menu.close(&mut player.inventory);
        self.apply_menu_effects(id, effects);
        self.play_equip_sounds(id, &before);
        self.broadcast_equipment_changes(id, before);
    }

    pub(crate) fn set_slot_by_player(&mut self, id: PlayerId, slot: usize, stack: Slot) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let before = Self::equipment_of(player);
        let effects = player
            .menu
            .set_by_player(&mut player.inventory, slot, stack.clone());
        player.menu.set_remote(slot, stack);
        self.apply_menu_effects(id, effects);
        self.sync_inventory(id);
        self.play_equip_sounds(id, &before);
        self.broadcast_equipment_changes(id, before);
    }

    pub(crate) fn apply_menu_effects(&mut self, id: PlayerId, effects: Vec<MenuEffect>) {
        if effects.contains(&MenuEffect::ResultUpdated) {
            self.gate_crafting_result(id);
        }
        for effect in effects {
            match effect {
                MenuEffect::Drop {
                    stack,
                    thrower,
                    predicted,
                } => self.drop_from_player(id, stack, thrower, predicted),
                MenuEffect::ResultUpdated => {
                    if let Some(player) = self
                        .players
                        .get_mut(&id)
                        .filter(|player| !player.menu.result_held())
                    {
                        let result = player.inventory.get(RESULT_SLOT).cloned();
                        player.menu.set_remote(RESULT_SLOT, result.clone());
                        Self::send_slot(player, RESULT_SLOT, result);
                    }
                }
                MenuEffect::SlotResent(slot) => {
                    if let Some(player) = self.players.get_mut(&id) {
                        for index in [slot, RESULT_SLOT] {
                            let stack = player.inventory.get(index).cloned();
                            Self::send_slot(player, index, stack);
                        }
                    }
                }
                MenuEffect::Crafted {
                    item,
                    amount,
                    recipe,
                    ingredients,
                } => {
                    self.count_crafted(id, item, amount);
                    self.trigger_recipe_crafted(id, recipe, &ingredients);
                }
                MenuEffect::SmithingTaken { recipe } => {
                    self.trigger_recipe_crafted(id, recipe, &[])
                }
                MenuEffect::FurnaceOutputTaken { .. }
                | MenuEffect::StonecutterTaken
                | MenuEffect::LoomTaken
                | MenuEffect::AnvilTaken { .. }
                | MenuEffect::GrindstoneTaken { .. }
                | MenuEffect::Traded { .. }
                | MenuEffect::TradeUpdated { .. } => {}
                MenuEffect::Bundle(sound) => self.play_bundle_sound(id, sound),
                MenuEffect::FullResync => self.send_inventory(id),
                MenuEffect::PlacedBack { slot, stack } => {
                    if let Some(player) = self.players.get(&id) {
                        player.link.send(ClientEvent::PlayerInventorySlot {
                            slot: slot as i32,
                            stack: Some(stack),
                        });
                    }
                }
            }
        }
    }

    fn send_slot(player: &mut Player<L>, slot: usize, stack: Slot) {
        let state_id = player.next_inventory_state();
        player.link.send(ClientEvent::InventorySlot {
            state_id,
            slot: slot as i16,
            stack,
        });
    }

    pub(crate) fn sync_inventory(&mut self, id: PlayerId) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        for update in player.menu.changes(&player.inventory) {
            match update {
                RemoteUpdate::Slot(slot, stack) => Self::send_slot(player, slot, stack),
                RemoteUpdate::Carried(stack) => player.link.send(ClientEvent::CursorItem(stack)),
            }
        }
    }

    pub(crate) fn tick_inventories(&mut self) {
        let ids: Vec<PlayerId> = self.players.keys().copied().collect();
        for id in ids {
            if let Some(player) = self.players.get_mut(&id) {
                player.drops.tick();
            }
            self.tick_lodestone_compasses(id);
            self.sync_inventory(id);
        }
    }
}
