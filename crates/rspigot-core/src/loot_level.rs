use rspigot_domain::{BlockPos, BlockStateId, EntityId, Vec3};
use rspigot_nbt::Compound;

use rspigot_blocks::BlockKind;
use rspigot_data::loot::EquipmentSlotName;
use rspigot_domain::entity::raycast::{clip_blocks, clip_box};
use rspigot_domain::item::ItemStack;
use rspigot_domain::mth;
use rspigot_domain::player::GameMode;
use rspigot_entities::EntityKind;

use crate::commands::Target;
use crate::commands::slots::{BODY, CHEST, FEET, HEAD, LEGS, MAINHAND, OFFHAND, SlotHolder};
use crate::loot::{LightningFacts, LiveEffect, LiveEntity, LootEntity, LootLevel, PlayerFacts};
use crate::ports::ClientLink;
use crate::server::Server;

impl<L: ClientLink> LootLevel for Server<L> {
    fn dimension(&self) -> &str {
        self.world.dimension.key.as_str()
    }

    fn is_loaded(&self, pos: BlockPos) -> bool {
        self.world.chunks.is_loaded(pos.chunk())
    }

    fn block(&self, pos: BlockPos) -> Option<BlockStateId> {
        self.world.chunks.block(pos)
    }

    fn block_entity(&self, pos: BlockPos) -> Option<Compound> {
        self.block_entity_nbt(pos)
    }

    fn biome(&self, pos: BlockPos) -> Option<&'static str> {
        rspigot_data::registries::biome_name(self.biome_at(pos).0)
    }

    fn structures(&self, pos: BlockPos) -> Vec<String> {
        self.structures_at(pos)
    }

    fn smokey(&self, pos: BlockPos) -> bool {
        self.is_smokey_pos(pos)
    }

    fn light(&self, pos: BlockPos) -> i32 {
        self.raw_brightness(pos)
    }

    fn can_see_sky(&self, pos: BlockPos) -> bool {
        self.chunk_view().can_see_sky_at(pos)
    }

    fn live(&self, id: EntityId) -> Option<LiveEntity> {
        self.live_entity(id)
    }

    fn nbt(&self, id: EntityId) -> Option<Compound> {
        self.entity_tag_to_compare(id)
    }

    fn loot_facts(&self, id: EntityId) -> Option<LootEntity> {
        self.live_loot_facts(id)
    }

    fn player(&self, id: EntityId) -> Option<PlayerFacts> {
        self.player_facts(id)
    }

    fn looking_at(&self, id: EntityId) -> Option<EntityId> {
        self.entity_in_sight(self.player_by_entity(id)?)
    }
}

const EQUIPMENT_SLOTS: [(i32, EquipmentSlotName); 7] = [
    (MAINHAND, EquipmentSlotName::Mainhand),
    (OFFHAND, EquipmentSlotName::Offhand),
    (HEAD, EquipmentSlotName::Head),
    (CHEST, EquipmentSlotName::Chest),
    (LEGS, EquipmentSlotName::Legs),
    (FEET, EquipmentSlotName::Feet),
    (BODY, EquipmentSlotName::Body),
];
const LOOK_RANGE: f64 = 100.0;
const GROUND_OFFSET: f64 = 1.0e-5;
const MOVEMENT_OFFSET: f64 = 0.500001;
const FLAG_SNEAKING: u8 = 0x02;
const FLAG_SPRINTING: u8 = 0x08;
const FLAG_SWIMMING: u8 = 0x10;
const FLAG_FALL_FLYING: u8 = 0x80;

fn live_effects<'a>(
    effects: impl Iterator<Item = &'a rspigot_domain::effect::EffectInstance>,
) -> Vec<LiveEffect> {
    effects
        .filter_map(|instance| {
            Some(LiveEffect {
                effect: instance.effect.name()?,
                amplifier: i32::from(instance.amplifier),
                duration: instance.duration.wire_ticks(),
                ambient: instance.ambient,
                visible: instance.visible,
            })
        })
        .collect()
}

fn equipment_of(inventory: &[(i32, ItemStack)]) -> Vec<(EquipmentSlotName, ItemStack)> {
    EQUIPMENT_SLOTS
        .iter()
        .filter_map(|(slot, name)| {
            inventory
                .iter()
                .find(|(held, _)| held == slot)
                .map(|(_, stack)| (*name, stack.clone()))
        })
        .collect()
}

fn floor(value: f64) -> i32 {
    value.floor() as i32
}

impl<L: ClientLink> Server<L> {
    fn on_pos_at(&self, position: Vec3, supporting: Option<BlockPos>, offset: f64) -> BlockPos {
        let Some(support) = supporting else {
            return BlockPos::new(
                floor(position.x),
                floor(position.y - offset),
                floor(position.z),
            );
        };
        if offset <= GROUND_OFFSET {
            return support;
        }
        let name = self
            .world
            .chunks
            .block(support)
            .and_then(|state| state.kind())
            .map_or("", BlockKind::name);
        let keeps = (offset <= 0.5 && name.ends_with("_fence"))
            || name.ends_with("_wall")
            || name.ends_with("_fence_gate");
        if keeps {
            support
        } else {
            BlockPos::new(support.x, floor(position.y - offset), support.z)
        }
    }

    fn shared_flag(&self, id: EntityId, mask: u8) -> bool {
        if let Some(player) = self.player_by_entity(id) {
            return player.shared_flags() as u8 & mask != 0;
        }
        self.entities
            .store
            .get(id)
            .is_some_and(|entity| entity.base.shared_flag(mask))
    }

    fn live_entity(&self, id: EntityId) -> Option<LiveEntity> {
        let target = self.target_of_entity(id)?;
        let inventory = self.loot_inventory(SlotHolder::Entity(target));
        let equipment = equipment_of(&inventory);
        let (position, velocity, fall_distance, on_ground, supporting) =
            match self.player_by_entity(id) {
                Some(player) => (
                    player.position,
                    player.known_movement,
                    player.vitals.fall_distance,
                    player.on_ground,
                    None,
                ),
                None => {
                    let base = &self.entities.store.get(id)?.base;
                    (
                        base.position,
                        base.velocity,
                        base.fall_distance,
                        base.on_ground,
                        base.supporting_block,
                    )
                }
            };
        let (team, tags, effects, flying, in_water, tick_count) = match self.player_by_entity(id) {
            Some(player) => (
                self.team_of_player(player.id).map(|team| team.name.clone()),
                player.tags.clone(),
                live_effects(player.effects.iter()),
                player.abilities().flying,
                self.in_water(position),
                i32::try_from(player.vitals.tick_count).unwrap_or(i32::MAX),
            ),
            None => {
                let entity = self.entities.store.get(id)?;
                (
                    self.team_of_entity(id).map(|team| team.name.clone()),
                    entity.base.tags.clone(),
                    entity
                        .living()
                        .map_or_else(Vec::new, |living| live_effects(living.effects.iter())),
                    false,
                    entity.base.fluid.in_water,
                    entity.base.tick_count,
                )
            }
        };
        Some(LiveEntity {
            position,
            velocity,
            fall_distance,
            on_ground,
            crouching: self.shared_flag(id, FLAG_SNEAKING),
            sprinting: self.shared_flag(id, FLAG_SPRINTING),
            swimming: self.shared_flag(id, FLAG_SWIMMING),
            flying,
            fall_flying: self.shared_flag(id, FLAG_FALL_FLYING),
            in_water,
            tick_count,
            team,
            tags,
            effects,
            equipment,
            vehicle: self.entities.rides.vehicle_of(id),
            passengers: self.entities.rides.passengers_of(id).to_vec(),
            target: self.mob_target(id),
            on_pos: self.on_pos_at(position, supporting, GROUND_OFFSET),
            movement_pos: self.on_pos_at(position, supporting, MOVEMENT_OFFSET),
            inventory,
            player: None,
            lightning: self.lightning_facts(id),
        })
    }

    fn player_facts(&self, id: EntityId) -> Option<PlayerFacts> {
        let player = self.player_by_entity(id)?;
        Some(PlayerFacts {
            gamemode: player.game_mode.name(),
            level: player.vitals.experience.level,
            food_level: player.vitals.food.food,
            food_saturation: player.vitals.food.saturation,
            stats: player.stats.clone(),
            recipes: player.recipe_book.known().collect(),
            advancements: player.advancements.clone(),
            input: player.last_input,
            looking_at: None,
        })
    }

    fn entity_in_sight(&self, player: &crate::player::Player<L>) -> Option<EntityId> {
        let from = player.eye_position();
        let look = mth::view_vector(player.rotation.pitch, player.rotation.yaw);
        let to = from + look.scale(LOOK_RANGE);
        self.entities
            .store
            .iter()
            .filter(|entity| entity.base.id != player.entity_id)
            .filter(|entity| {
                self.player_by_entity(entity.base.id)
                    .is_none_or(|other| other.game_mode != GameMode::Spectator)
            })
            .filter_map(|entity| {
                let hit = clip_box(&entity.base.bounding_box(), from, to)?;
                Some((hit.distance_squared(from), entity))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .map(|(_, seen)| seen)
            .filter(|seen| {
                let eye = Vec3::new(
                    seen.base.position.x,
                    seen.base.eye_y(),
                    seen.base.position.z,
                );
                clip_blocks(self, from, eye).is_none()
            })
            .map(|seen| seen.base.id)
    }

    fn lightning_facts(&self, id: EntityId) -> Option<LightningFacts> {
        let entity = self.entities.store.get(id)?;
        (entity.base.kind == EntityKind::LightningBolt).then(LightningFacts::default)
    }

    fn entity_tag_to_compare(&self, id: EntityId) -> Option<Compound> {
        let target = self.target_of_entity(id)?;
        let mut data = self
            .command_data(&crate::commands::source::DataTarget::Entity(target))
            .ok()?;
        if let Some(player) = self.player_by_entity(id)
            && let Some(held) = player.inventory.held()
        {
            data.insert(
                "SelectedItem",
                rspigot_domain::entity::save::item_stack_to_nbt(held),
            );
        }
        Some(data)
    }

    pub(crate) fn live_loot_facts(&self, id: EntityId) -> Option<LootEntity> {
        let mut facts = self.entity_loot_facts(id)?;
        facts.id = Some(id);
        Some(facts)
    }

    pub fn evaluate_predicate(
        &self,
        id: &str,
        this: Option<EntityId>,
        origin: Vec3,
    ) -> Option<bool> {
        let target = this.map(|entity| match self.player_by_entity(entity) {
            Some(player) => Target::Player(player.id),
            None => Target::Entity(entity),
        });
        self.predicate_result(id, target, origin)
    }
}
