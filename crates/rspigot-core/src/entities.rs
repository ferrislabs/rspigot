use std::sync::Arc;

use rand::Rng;
use rspigot_domain::damage::DamageType;
use rspigot_domain::effect::EffectInstance;
use rspigot_domain::entity::living::{self, EQUIPMENT_SLOTS};
use rspigot_domain::entity::tracker::{TrackerUpdate, unpack_degrees};
use rspigot_domain::entity::view_anchor::{ViewAnchor, scan_radius_chunks};
use rspigot_domain::entity::{
    Entities, Entity, EntityBase, EntityState, EntityTracker, RemovalReason, SyncedValue, air,
    current, fluid, item, save, tracking_range,
};
use rspigot_domain::game_event::GameEvent;
use rspigot_domain::{BlockPos, ChunkPos, EntityId, Rotation, Vec3};

use crate::game_events::GameEventContext;
use rspigot_entities::EntityKind as Kind;
use rspigot_items::EquipmentSlot as ItemSlot;
use rspigot_nbt::Compound;
use rustc_hash::{FxHashMap, FxHashSet};
use uuid::Uuid;

use crate::chunks::{ChunkJob, ChunkResult, Priority};
use crate::events::{
    ClientEvent, EntityKind, EntityStatus, EquipmentSlot, MetadataEntry, MetadataValue,
};
use crate::health::DamageSource;
use crate::player::Player;
use crate::plugins::events::{EntityAirChange, EntityPotionEffectCause, EntityRemoveCause};
use crate::plugins::steps::AirStep;
use crate::plugins::{Continuation, EventKind, EventPayload, Holder, Lane, Potion};
use crate::ports::ClientLink;
use crate::server::{Audience, Server};

#[derive(Debug)]
pub(crate) struct TrackedEntity {
    pub tracker: EntityTracker,
    pub range: i32,
    pub section: (i32, i32, i32),
}

#[derive(Debug, Default)]
pub(crate) struct EntityWorld {
    pub store: Entities,
    pub rides: rspigot_domain::entity::riding::Rides,
    pub tracked: FxHashMap<EntityId, TrackedEntity>,
    pub viewers: FxHashMap<EntityId, FxHashSet<rspigot_domain::player::PlayerId>>,
    pub npcs: crate::npc::Npcs,
    pub mobs: crate::mobs::MobTable,
    pub boss_bars: FxHashMap<EntityId, rspigot_domain::boss_event::ServerBossEvent>,
    pub dragons: FxHashMap<EntityId, crate::dragon::DragonRuntime>,
    pub fight: Option<crate::dragon::DragonFight>,
    pub gateways: FxHashMap<rspigot_domain::BlockPos, rspigot_domain::dragon::gateway::Gateway>,
    pub poses: FxHashMap<EntityId, rspigot_domain::entity::Pose>,
    pub leash_spin: FxHashMap<EntityId, f64>,
    pub leash_links: FxHashMap<EntityId, EntityId>,
    pub(crate) max_range: i32,
    pub(crate) view_scratch: Vec<EntityId>,
    pub(crate) tick_scratch: Vec<EntityId>,
    pub(crate) chunk_scratch: Vec<ChunkPos>,
    pub(crate) view_full_scans: u64,
    pending_saves: FxHashMap<ChunkPos, (u64, Arc<Vec<Compound>>)>,
    stored_empty: FxHashSet<ChunkPos>,
    generation: u64,
}

fn section_of(position: Vec3) -> (i32, i32, i32) {
    let block = position.block();
    (block.x >> 4, block.y >> 4, block.z >> 4)
}

pub(crate) fn wire_kind(kind: Kind) -> EntityKind {
    match kind {
        Kind::Player => EntityKind::Player,
        Kind::Item => EntityKind::Item,
        Kind::FallingBlock => EntityKind::FallingBlock,
        other => EntityKind::Other(other.id().0),
    }
}

pub(crate) fn metadata(values: &[(u8, SyncedValue)]) -> Vec<MetadataEntry> {
    values
        .iter()
        .map(|(index, value)| MetadataEntry {
            index: *index,
            value: match value {
                SyncedValue::Byte(v) => MetadataValue::Byte(*v),
                SyncedValue::Int(v) => MetadataValue::VarInt(*v),
                SyncedValue::Float(v) => MetadataValue::Float(*v),
                SyncedValue::OptionalComponent(c) => MetadataValue::OptionalComponent(c.clone()),
                SyncedValue::Component(c) => MetadataValue::Component(c.clone()),
                SyncedValue::Boolean(v) => MetadataValue::Boolean(*v),
                SyncedValue::Pose(p) => MetadataValue::Pose(*p),
                SyncedValue::Item(stack) => MetadataValue::Item(stack.clone()),
                SyncedValue::BlockPos(pos) => MetadataValue::BlockPos(*pos),
                SyncedValue::OptionalBlockPos(pos) => MetadataValue::OptionalBlockPos(*pos),
                SyncedValue::Particle(particle) => MetadataValue::Particle(particle.clone()),
                SyncedValue::Particles(list) => MetadataValue::Particles(list.clone()),
                SyncedValue::Variant(kind, id) => MetadataValue::Variant(*kind, *id),
                SyncedValue::Long(v) => MetadataValue::Long(*v),
                SyncedValue::Direction(face) => MetadataValue::Direction(*face as u8),
                SyncedValue::State(kind, id) => MetadataValue::State(*kind, *id),
                SyncedValue::OptionalUnsignedInt(v) => MetadataValue::OptionalUnsignedInt(*v),
                SyncedValue::OptionalEntity(v) => MetadataValue::OptionalEntity(*v),
                SyncedValue::OptionalBlockState(v) => {
                    MetadataValue::OptionalBlockState(v.map(|state| u32::from(state.0)))
                }
                SyncedValue::VillagerData {
                    kind,
                    profession,
                    level,
                } => MetadataValue::VillagerData {
                    kind: *kind,
                    profession: *profession,
                    level: *level,
                },
                SyncedValue::Rotations(x, y, z) => MetadataValue::Rotations(*x, *y, *z),
                SyncedValue::PaintingVariant(id) => MetadataValue::PaintingVariant(*id),
                SyncedValue::Vector3(v) => MetadataValue::Vector3(*v),
                SyncedValue::Quaternion(v) => MetadataValue::Quaternion(*v),
                SyncedValue::BlockState(state) => MetadataValue::BlockState(u32::from(state.0)),
                SyncedValue::Profile(tag) => MetadataValue::Profile(tag.clone()),
            },
        })
        .collect()
}

pub(crate) fn wire_slot(slot: ItemSlot) -> EquipmentSlot {
    match slot {
        ItemSlot::Mainhand => EquipmentSlot::MainHand,
        ItemSlot::Offhand => EquipmentSlot::OffHand,
        ItemSlot::Feet => EquipmentSlot::Feet,
        ItemSlot::Legs => EquipmentSlot::Legs,
        ItemSlot::Chest => EquipmentSlot::Chest,
        ItemSlot::Head => EquipmentSlot::Head,
        ItemSlot::Body => EquipmentSlot::Body,
        ItemSlot::Saddle => EquipmentSlot::Saddle,
    }
}

fn pairing_events(entity: &Entity, tracker: &EntityTracker, data: i32) -> Vec<ClientEvent> {
    let pairing = tracker.pairing();
    let id = entity.base.id;
    let (position, movement) = match &entity.state {
        EntityState::Hanging(state) => (
            Vec3::new(
                f64::from(state.pos.x),
                f64::from(state.pos.y),
                f64::from(state.pos.z),
            ),
            Vec3::ZERO,
        ),
        _ => (pairing.position, pairing.movement),
    };
    let mut events = vec![
        ClientEvent::BundleDelimiter,
        ClientEvent::SpawnEntity {
            entity: id,
            uuid: entity.base.uuid,
            kind: wire_kind(entity.base.kind),
            position,
            rotation: Rotation::new(pairing.yaw, pairing.pitch),
            head_yaw: pairing.head_yaw,
            data,
            velocity: movement,
        },
    ];
    if !pairing.data.is_empty() {
        events.push(ClientEvent::EntityMetadata {
            entity: id,
            kind: wire_kind(entity.base.kind),
            entries: metadata(&pairing.data),
        });
    }
    if let EntityState::Hurting(state) = &entity.state {
        events.push(ClientEvent::ProjectilePower {
            entity: id,
            power: state.acceleration_power,
        });
    }
    if let EntityState::Stand(state) = &entity.state {
        let slots: Vec<(EquipmentSlot, rspigot_domain::item::Slot)> = EQUIPMENT_SLOTS
            .iter()
            .filter_map(|slot| {
                state.equipment[living::slot_index(*slot)]
                    .clone()
                    .map(|stack| (wire_slot(*slot), Some(stack)))
            })
            .collect();
        if !slots.is_empty() {
            events.push(ClientEvent::EntityEquipment { entity: id, slots });
        }
    }
    if let EntityState::Living(state) = &entity.state {
        let attributes = state.attributes.syncable(&state.effects);
        if !attributes.is_empty() {
            events.push(ClientEvent::Attributes {
                entity: id,
                attributes,
            });
        }
        let slots: Vec<(EquipmentSlot, rspigot_domain::item::Slot)> = EQUIPMENT_SLOTS
            .iter()
            .filter_map(|slot| {
                state
                    .equipment(*slot)
                    .map(|stack| (wire_slot(*slot), Some(stack.clone())))
            })
            .collect();
        if !slots.is_empty() {
            events.push(ClientEvent::EntityEquipment { entity: id, slots });
        }
    }
    events.push(ClientEvent::BundleDelimiter);
    events
}

fn is_player_pearl(entity: &Entity) -> bool {
    entity.base.kind == Kind::EnderPearl
        && matches!(&entity.state, EntityState::Thrown(state) if state.owner.is_some())
}

fn minecart_events(id: EntityId, entity: &Entity, updates: Vec<TrackerUpdate>) -> Vec<ClientEvent> {
    let mut moved = false;
    let mut rest = Vec::new();
    for update in updates {
        match update {
            TrackerUpdate::Move(_) => moved = true,
            other => rest.push(other),
        }
    }
    let mut events = Vec::new();
    if moved {
        events.push(ClientEvent::MinecartMove {
            entity: id,
            steps: vec![crate::events::MinecartStep {
                position: entity.base.position,
                movement: entity.base.velocity,
                rotation: Rotation::new(entity.base.yaw, entity.base.pitch),
                weight: 1.0,
            }],
        });
    }
    events.extend(update_events(id, wire_kind(entity.base.kind), rest));
    events
}

fn update_events(id: EntityId, kind: EntityKind, updates: Vec<TrackerUpdate>) -> Vec<ClientEvent> {
    updates
        .into_iter()
        .map(|update| match update {
            TrackerUpdate::Motion(velocity) | TrackerUpdate::SelfMotion(velocity) => {
                ClientEvent::EntityVelocity {
                    entity: id,
                    velocity,
                }
            }
            TrackerUpdate::Move(movement) => ClientEvent::EntityMove {
                entity: id,
                movement,
            },
            TrackerUpdate::Data(values) => ClientEvent::EntityMetadata {
                entity: id,
                kind,
                entries: metadata(&values),
            },
            TrackerUpdate::Attributes(attributes) => ClientEvent::Attributes {
                entity: id,
                attributes,
            },
            TrackerUpdate::HeadRotation(packed) => ClientEvent::EntityHeadRotation {
                entity: id,
                yaw: unpack_degrees(packed),
            },
        })
        .collect()
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn random_uuid(&mut self) -> Uuid {
        uuid::Builder::from_random_bytes(self.rng.random()).into_uuid()
    }

    pub(crate) fn new_entity_base(&mut self, kind: Kind) -> EntityBase {
        let id = self.allocate_entity_id();
        let uuid = self.random_uuid();
        EntityBase::new(id, uuid, kind)
    }

    pub(crate) fn place_entity(&mut self, mut entity: Entity) -> Result<EntityId, Box<Entity>> {
        if entity.base.kind == Kind::Fireball
            && let EntityState::Hurting(state) = &mut entity.state
        {
            state.incendiary = self.config.rules.mob_griefing;
        }
        let simulated = entity.is_simulated();
        let kind = entity.base.kind;
        let section = section_of(entity.base.position);
        let tracker = EntityTracker::new(&entity);
        let id = match self.entities.store.insert(entity) {
            Ok(id) => id,
            Err(rejected) => return Err(Box::new(rejected.1)),
        };
        let range = tracking_range(kind, &self.config.tracking);
        if simulated && range > 0 {
            self.entities.max_range = self.entities.max_range.max(range);
            self.entities.tracked.insert(
                id,
                TrackedEntity {
                    tracker,
                    range,
                    section,
                },
            );
            self.update_entity_viewers(id);
        }
        self.register_mob(id);
        self.place_passengers(id);
        self.run_jockey(id);
        Ok(id)
    }

    pub(crate) fn remove_entity(
        &mut self,
        id: EntityId,
        reason: RemovalReason,
        cause: Option<EntityRemoveCause>,
    ) -> Option<Entity> {
        self.deliver();
        if let Some(cause) = cause {
            self.notify_removal(id, cause);
        }
        self.stop_mob_brain(id);
        self.llama_removed(id);
        self.release_riding(id, reason);
        let mut entity = self.entities.store.remove(id)?;
        entity.base.removal = Some(reason);
        self.entities.tracked.remove(&id);
        self.entities.leash_links.remove(&id);
        self.entities.leash_spin.remove(&id);
        self.remove_boss_bar(id);
        self.entities.dragons.remove(&id);
        self.entities.mobs.entries.remove(&id);
        self.entities.mobs.initial_targets.remove(&id);
        self.entities.viewers.remove(&id);
        for player in self.players.values_mut() {
            player.view.edge.remove(&id);
            if player.tracked.remove(&id) {
                player.link.send(ClientEvent::RemoveEntities(vec![id]));
            }
        }
        Some(entity)
    }

    pub(crate) fn view_distance_blocks(&self, player: &Player<L>) -> i32 {
        player
            .streamer
            .view_distance()
            .clamp(2, i32::from(self.config.view_distance))
            * 16
    }

    pub(crate) fn sees(&self, player: &Player<L>, entity: &Entity, range: i32) -> bool {
        if player.dim != self.world.dimension.key {
            return false;
        }
        let range = f64::from(range.min(self.view_distance_blocks(player)));
        let dx = player.position.x - entity.base.position.x;
        let dz = player.position.z - entity.base.position.z;
        dx * dx + dz * dz <= range * range
            && player.streamer.has_sent(entity.base.chunk())
            && !self
                .plugins
                .viewer_state
                .hides_entity(player.id, entity.base.id)
    }

    pub(crate) fn update_viewer(
        &mut self,
        id: EntityId,
        player_id: rspigot_domain::player::PlayerId,
    ) {
        let (Some(entity), Some(tracked), Some(player)) = (
            self.entities.store.get(id),
            self.entities.tracked.get(&id),
            self.players.get(&player_id),
        ) else {
            return;
        };
        let visible = self.sees(player, entity, tracked.range);
        let tracking = player.tracked.contains(&id);
        let near_edge = player.view.anchor.is_some_and(|anchor| {
            let range = tracked.range.min(self.view_distance_blocks(player));
            anchor.near_edge(
                entity.base.position.x,
                entity.base.position.z,
                f64::from(range),
            )
        });
        if near_edge && let Some(player) = self.players.get_mut(&player_id) {
            player.view.edge.insert(id);
        }
        if visible && !tracking {
            let data = self.projectile_owner_id(entity);
            let mut events = pairing_events(entity, &tracked.tracker, data);
            let rides = &self.entities.rides;
            if rides.is_vehicle(id) {
                events.push(ClientEvent::Passengers {
                    vehicle: id,
                    passengers: rides.passengers_of(id).to_vec(),
                });
            }
            if let Some(holder) = self.entities.leash_links.get(&id) {
                events.push(ClientEvent::EntityLink {
                    entity: id,
                    holder: Some(*holder),
                });
            }
            if let Some(vehicle) = rides.vehicle_of(id) {
                events.push(ClientEvent::Passengers {
                    vehicle,
                    passengers: rides.passengers_of(vehicle).to_vec(),
                });
            }
            if let Some(player) = self.players.get_mut(&player_id) {
                player.tracked.insert(id);
                self.entities
                    .viewers
                    .entry(id)
                    .or_default()
                    .insert(player_id);
                for event in events {
                    player.link.send(event);
                }
            }
        } else if !visible
            && tracking
            && let Some(player) = self.players.get_mut(&player_id)
        {
            player.tracked.remove(&id);
            if let Some(viewers) = self.entities.viewers.get_mut(&id) {
                viewers.remove(&player_id);
            }
            player.link.send(ClientEvent::RemoveEntities(vec![id]));
        }
    }

    pub(crate) fn update_entity_viewers(&mut self, id: EntityId) {
        let players: Vec<rspigot_domain::player::PlayerId> = self.players.keys().copied().collect();
        for player in players {
            self.update_viewer(id, player);
        }
    }

    pub(crate) fn update_player_view(&mut self, player: rspigot_domain::player::PlayerId) {
        self.entities.view_full_scans += 1;
        let mut ids = std::mem::take(&mut self.entities.view_scratch);
        ids.clear();
        let Some(view_blocks) = self
            .players
            .get(&player)
            .map(|p| self.view_distance_blocks(p))
        else {
            self.entities.view_scratch = ids;
            return;
        };
        let radius = scan_radius_chunks(self.entities.max_range.min(view_blocks));
        if let Some(found) = self.players.get_mut(&player) {
            found.view.anchor = Some(ViewAnchor {
                x: found.position.x,
                z: found.position.z,
                view_blocks,
                dropped: found.streamer.dropped(),
            });
            found.view.dim = Some(found.dim.clone());
            found.view.edge.clear();
            found.streamer.clear_fresh();
            ids.extend(found.tracked.iter().copied());
            let center = found.position.chunk();
            for x in -radius..=radius {
                for z in -radius..=radius {
                    let pos = ChunkPos::new(center.x + x, center.z + z);
                    ids.extend(
                        self.entities
                            .store
                            .in_chunk(pos)
                            .iter()
                            .copied()
                            .filter(|id| self.entities.tracked.contains_key(id)),
                    );
                }
            }
        }
        for id in ids.iter().copied() {
            self.update_viewer(id, player);
        }
        ids.clear();
        self.entities.view_scratch = ids;
    }

    pub(crate) fn send_entity_changes(&mut self) {
        self.sync_boss_bars();
        let ids: Vec<EntityId> = self.entities.tracked.keys().copied().collect();
        for id in ids {
            let Some(position) = self.entities.store.get(id).map(|e| e.base.position) else {
                continue;
            };
            let section = section_of(position);
            let changed = self.entities.tracked.get_mut(&id).is_some_and(|tracked| {
                let changed = tracked.section != section;
                tracked.section = section;
                changed
            });
            if changed {
                self.update_entity_viewers(id);
            }
            let ticking = self.entity_ticking(position.chunk());
            let riding = self.entities.rides.is_passenger(id);
            let (Some(entity), Some(tracked)) = (
                self.entities.store.get_mut(id),
                self.entities.tracked.get_mut(&id),
            ) else {
                continue;
            };
            if changed || entity.base.needs_sync || ticking {
                let updates = tracked.tracker.send_changes(entity, riding);
                let events = if matches!(entity.state, EntityState::Minecart(_)) {
                    minecart_events(id, entity, updates)
                } else {
                    update_events(id, wire_kind(entity.base.kind), updates)
                };
                for event in events {
                    self.outbox.push((Audience::Trackers(id), event));
                }
            }
        }
    }

    pub(crate) fn tick_entities(&mut self) {
        self.refresh_mob_players();
        self.activate_entities();
        let mut ids = std::mem::take(&mut self.entities.tick_scratch);
        ids.clear();
        self.ticking_entities_into(&mut ids);
        for &id in &ids {
            let Some(entity) = self.entities.store.get(id) else {
                continue;
            };
            if self.entities.rides.is_passenger(id) {
                continue;
            }
            if !entity.is_simulated() || !self.entity_ticking(entity.base.chunk()) {
                continue;
            }
            match &entity.state {
                EntityState::Item(_) if !self.passive_active(id) => self.passive_inactive_tick(id),
                EntityState::Arrow(_) if !self.passive_active(id) => self.passive_inactive_tick(id),
                EntityState::Item(_) => self.tick_item_entity(id),
                EntityState::Falling(_) => self.tick_falling_entity(id),
                EntityState::Living(_) => {
                    if self.check_mob_despawn(id) {
                        continue;
                    }
                    self.tick_living_entity(id);
                }
                EntityState::Orb(_) => self.tick_orb(id),
                EntityState::Arrow(_) => {
                    self.announce_first_shot(id);
                    self.tick_arrow(id);
                }
                EntityState::Thrown(_) => {
                    self.announce_first_shot(id);
                    self.tick_thrown(id);
                }
                EntityState::Hurting(_) => {
                    self.announce_first_shot(id);
                    self.tick_hurting(id);
                }
                EntityState::Bullet(_) => {
                    self.announce_first_shot(id);
                    self.tick_bullet(id);
                }
                EntityState::Fangs(_) => self.tick_fangs(id),
                EntityState::Lightning(_) => self.tick_lightning(id),
                EntityState::Crystal(_) => self.tick_crystal(id),
                EntityState::Tnt(_) => self.tick_tnt(id),
                EntityState::Hanging(_) => self.tick_hanging(id),
                EntityState::Cushion(_) => self.tick_cushion(id),
                EntityState::Hook(_) => {
                    self.announce_first_shot(id);
                    self.tick_hook(id);
                }
                EntityState::Firework(_) => {
                    self.announce_first_shot(id);
                    self.tick_firework(id);
                }
                EntityState::Stand(_) => self.tick_stand(id),
                EntityState::Boat(_) => self.tick_boat(id),
                EntityState::Minecart(_) => self.tick_minecart(id),
                EntityState::Cloud(_) => self.tick_cloud(id),
                EntityState::Decor(_) => self.tick_decor(id),
                EntityState::Inert(_) => {}
            }
            self.tick_passengers(id);
            self.entities.store.reindex(id);
        }
        ids.clear();
        self.entities.tick_scratch = ids;
    }

    fn ask_air_change(&mut self, id: EntityId, before: i32, drown: bool) -> bool {
        let Some(after) = self
            .entities
            .store
            .get(id)
            .map(|entity| entity.base.air_supply())
        else {
            return drown;
        };
        if after == before || !self.listened(EventKind::EntityAirChange) {
            return drown;
        }
        if let Some(entity) = self.entities.store.get_mut(id) {
            entity.base.set_air_supply(before);
        }
        let lane = self.lane_for(None, id);
        let step = AirStep {
            entity: id,
            amount: after,
            drown,
        };
        self.fire(lane, Continuation::Air(step), move |server| {
            let entity = server.entity_view(id)?;
            Some(EventPayload::EntityAirChange(EntityAirChange {
                amount: after,
                entity_type: entity.kind.clone(),
                entity,
            }))
        });
        false
    }

    fn push_drown_event(&mut self, id: EntityId) {
        self.push(
            Audience::Trackers(id),
            ClientEvent::EntityStatus {
                entity: id,
                status: EntityStatus::Event(air::DROWN_ENTITY_EVENT),
            },
        );
    }

    pub(crate) fn finish_air_change(
        &mut self,
        step: AirStep,
        cancelled: bool,
        patched: Option<i32>,
    ) {
        if cancelled {
            return;
        }
        let amount = patched.unwrap_or(step.amount);
        if let Some(player) = self.player_by_entity(step.entity).map(|p| p.id) {
            let drown = step.drown && patched.is_none_or(|p| p == step.amount);
            self.apply_player_air(player, amount, drown);
            return;
        }
        let Some(entity) = self.entities.store.get_mut(step.entity) else {
            return;
        };
        entity.base.set_air_supply(amount);
        if step.drown && amount == step.amount {
            if living::drowning_event_kind(entity.base.kind) {
                self.push_drown_event(step.entity);
            }
            self.hurt_mob(
                step.entity,
                &DamageSource::new(DamageType::Drown),
                air::DROWN_DAMAGE,
            );
        }
    }

    pub(crate) fn tick_living_entity(&mut self, id: EntityId) {
        if !self.mob_active(id) {
            self.inactive_tick(id);
            return;
        }
        let (controlled, splashed) = self
            .with_borrowed_entity(id, |server, entity| {
                let base = &mut entity.base;
                base.old_position = base.position;
                base.tick_count = base.tick_count.wrapping_add(1);
                base.was_in_powder_snow = base.in_powder_snow;
                let was_in_water = base.fluid.in_water;
                fluid::update(base, &server.world.chunks);
                let splashed = !was_in_water && base.fluid.in_water && base.tick_count != 1;
                current::apply(base, &server.world.chunks, server.fast_lava());
                let controlled = server.controlling_player_of(entity).is_some();
                let carrying = server.entities.rides.is_vehicle(entity.base.id);
                if let Some(state) = entity.living_mut() {
                    state.client_controlled = controlled;
                    state.carries_passenger = carrying;
                }
                (controlled, splashed)
            })
            .unwrap_or((false, false));
        if splashed {
            let at = self
                .entities
                .store
                .get(id)
                .map(|entity| entity.base.position);
            if let Some(at) = at {
                self.mob_splash_sound(id);
                self.game_event(GameEvent::Splash, at, GameEventContext::of(Some(id)));
            }
        }
        if controlled {
            self.tick_ridden(id);
        }
        if !self.species_pre_tick(id) {
            return;
        }
        self.void_check(id);
        let Some((eye_in_water, mut outcome, alive, in_bubble, water_creature)) = self
            .with_borrowed_entity(id, |server, entity| {
                let Entity {
                    base,
                    state: EntityState::Living(state),
                    ..
                } = entity
                else {
                    return None;
                };
                let (eye_in_water, eye_pos) = (
                    base.eye_in_water,
                    Vec3::new(base.position.x, base.eye_y(), base.position.z),
                );
                let in_bubble = server.block_or_air(eye_pos.block()).kind()
                    == Some(rspigot_blocks::BlockKind::BubbleColumn);
                let rng = &mut server.rng;
                let outcome =
                    living::base_tick_in(base, state, in_bubble, &mut || rng.random::<f64>());
                let alive = !living::is_dead_or_dying(base, state);
                let water_creature = matches!(
                    base.kind,
                    Kind::Axolotl | Kind::Nautilus | Kind::ZombieNautilus
                );
                Some((eye_in_water, outcome, alive, in_bubble, water_creature))
            })
            .flatten()
        else {
            return;
        };
        self.dismount_if_underwater(id, alive && eye_in_water, in_bubble);
        if water_creature {
            self.water_creature_air(id, outcome.air_before);
        }
        outcome.drown = self.ask_air_change(id, outcome.air_before, outcome.drown);
        self.tick_mob_effects(id);
        let Some((spent, restored)) = self
            .with_borrowed_entity(id, |_, entity| {
                let EntityState::Living(state) = &mut entity.state else {
                    return None;
                };
                let spent = state.effects.countdown();
                let restored: Vec<EffectInstance> = state
                    .effects
                    .take_restored()
                    .into_iter()
                    .filter_map(|effect| state.effects.get(effect).copied())
                    .collect();
                Some((spent, restored))
            })
            .flatten()
        else {
            return;
        };
        for effect in restored {
            self.push(
                Audience::Trackers(id),
                ClientEvent::EffectApplied {
                    entity: id,
                    effect,
                    blend: false,
                },
            );
        }
        for effect in spent {
            self.potion(
                Holder::Mob(id),
                Potion::Expire(effect),
                EntityPotionEffectCause::Expiration,
            );
        }
        if outcome.burn {
            self.burn_damage(id);
        }
        if outcome.drown {
            if outcome.drown_event {
                self.push_drown_event(id);
            }
            self.hurt_mob(id, &DamageSource::new(DamageType::Drown), air::DROWN_DAMAGE);
        }
        if outcome.removed && self.creaking_is_twitching(id) {
            self.creaking_tear_down(id);
            return;
        }
        if outcome.removed {
            self.push(
                Audience::Trackers(id),
                ClientEvent::EntityStatus {
                    entity: id,
                    status: EntityStatus::Poof,
                },
            );
            if self.cube_splits(id) {
                return;
            }
            self.remove_entity(id, RemovalReason::Killed, Some(EntityRemoveCause::Death));
            return;
        }
        self.mob_ambient_tick(id);
        self.forget_dead_attackers(id);
        self.kind_ai_step(id);
        if self.kind_of(id) == Some(Kind::EnderDragon) {
            self.dragon_step(id);
            return;
        }
        self.crossbow_use_tick(id);
        self.mob_spear_tick(id);
        let shed_arrow = self
            .with_borrowed_entity(id, |_, entity| {
                let Entity {
                    base,
                    state: EntityState::Living(state),
                    ..
                } = entity
                else {
                    return 0;
                };
                living::tick_using_item(base, state);
                let arrows = living::arrow_count(base);
                living::tick_arrows(base, state);
                let shed = living::arrow_count(base) - arrows;
                living::set_arrow_count(base, arrows);
                living::begin_ai_step(base, state);
                shed
            })
            .unwrap_or(0);
        if shed_arrow != 0 {
            self.ask_arrow_count(id, shed_arrow);
        }
        self.trader_item_use_tick(id);
        self.mob_server_ai_step(id);
        let can_float = self.mob_can_float(id);
        let landing = self
            .with_borrowed_entity(id, |server, entity| {
                let Entity {
                    base,
                    state: EntityState::Living(state),
                    ..
                } = entity
                else {
                    return None;
                };
                living::finish_ai_step(base, state, &server.world.chunks, can_float)
            })
            .flatten();
        if let Some(landing) = landing {
            self.mob_landed(id, landing);
            let at = self
                .entities
                .store
                .get(id)
                .map(|entity| entity.base.position);
            if let Some(at) = at {
                self.game_event(
                    GameEvent::HitGround,
                    at,
                    GameEventContext::entity_in(Some(id), landing.state),
                );
            }
        }
        self.mob_movement_emission(id);
        self.apply_fire_inside(id);
        if self.entities.store.get(id).is_none() {
            return;
        }
        self.mob_ai_step_after(id);
        self.mob_after_tick(id);
    }

    fn inactive_tick(&mut self, id: EntityId) {
        if let Some(Entity {
            base,
            state: EntityState::Living(state),
            ..
        }) = self.entities.store.get_mut(id)
            && let Some(ageable) = state.mob.as_mut().and_then(|mob| mob.ageable.as_mut())
        {
            rspigot_domain::entity::ageable::inactive_tick(base, ageable);
        }
    }

    pub(crate) fn handle_chunk_events(&mut self) {
        self.drain_startup();
        let events = self.world.chunks.take_events();
        for (pos, generation) in events.entities_saved {
            if self
                .entities
                .pending_saves
                .get(&pos)
                .is_some_and(|(pending, _)| *pending == generation)
            {
                self.entities.pending_saves.remove(&pos);
            }
        }
        for (pos, new_chunk) in events.loaded {
            self.restore_scheduled_ticks(pos);
            self.chunk_loaded(pos, new_chunk);
        }
        for (pos, entities) in events.entity_loads {
            self.load_chunk_entities(pos, entities);
            self.entities_loaded(pos);
        }
        for pos in events.unloaded {
            self.save_chunk_entities(pos, true);
        }
        if events.autosaved && self.saving_enabled {
            self.world_saving();
            self.store_scheduled_ticks();
            let decisions = &self.decisions;
            self.world.chunks.save_dirty_except(&self.workers, |pos| {
                decisions.in_flight(Lane::Chunk(pos), |then| {
                    matches!(then, Continuation::ChunkUnload(_))
                })
            });
            self.save_all_entities();
            self.save_world_data();
            self.persist_all_players();
        }
        self.spawn_pending_pearls();
    }

    fn load_chunk_entities(&mut self, pos: ChunkPos, entities: Vec<Compound>) {
        let entities = match self.entities.pending_saves.get(&pos) {
            Some((_, pending)) => pending.as_ref().clone(),
            None => entities,
        };
        if entities.is_empty() {
            self.entities.stored_empty.insert(pos);
        } else {
            self.entities.stored_empty.remove(&pos);
        }
        for nbt in entities {
            let id = match nbt.get_str("id").and_then(Kind::from_name) {
                Some(kind) => self.allocate_entity_id_for(kind),
                None => self.allocate_entity_id(),
            };
            let uuid = self.random_uuid();
            match save::load_entity(&nbt, id, uuid) {
                Ok(entity) => {
                    let uuid = entity.base.uuid;
                    if self.entities.store.by_uuid(uuid).is_some() {
                        tracing::warn!("UUID of added entity already exists: {uuid}");
                        continue;
                    }
                    let _ = self.place_entity(entity);
                }
                Err(error) => {
                    tracing::warn!(?pos, %error, "Skipping entity that failed to load");
                }
            }
        }
    }

    fn save_chunk_entities(&mut self, pos: ChunkPos, unload: bool) {
        let world_uuid = self.world.level.uuid;
        let ids = self.entities.store.in_chunk(pos).to_vec();
        let (kept, saved): (Vec<EntityId>, Vec<Compound>) = ids
            .iter()
            .filter(|id| !self.entities.rides.is_passenger(**id))
            .filter_map(|id| self.entities.store.get(*id))
            .filter(|entity| !is_player_pearl(entity))
            .filter_map(|entity| Some((entity.base.id, self.entity_nbt(entity, world_uuid)?)))
            .unzip();
        let merge = !unload && !self.world.chunks.is_loaded(pos);
        if unload {
            self.entities_unloading(pos, &kept);
            for id in ids {
                self.remove_entity(
                    id,
                    RemovalReason::UnloadedToChunk,
                    Some(EntityRemoveCause::Unload),
                );
            }
        }
        if saved.is_empty() {
            if merge || !self.entities.stored_empty.insert(pos) {
                return;
            }
        } else {
            self.entities.stored_empty.remove(&pos);
        }
        self.entities.generation += 1;
        let generation = self.entities.generation;
        let data = Arc::new(saved);
        if !merge {
            self.entities
                .pending_saves
                .insert(pos, (generation, Arc::clone(&data)));
        }
        self.workers.submit(
            Priority::BACKGROUND,
            ChunkJob::SaveEntities {
                dimension: Arc::clone(&self.world.dimension),
                pos,
                entities: data,
                merge,
                generation,
            },
        );
    }

    pub(crate) fn save_all_entities(&mut self) {
        let mut chunks: Vec<ChunkPos> = self.world.chunks.loaded_positions().collect();
        chunks.extend(self.entities.store.chunks());
        chunks.sort_unstable();
        chunks.dedup();
        for pos in chunks {
            self.save_chunk_entities(pos, false);
        }
    }

    pub(crate) fn entity_name(&self, id: EntityId) -> Option<rspigot_domain::text::Component> {
        let entity = self.entities.store.get(id)?;
        Some(match entity.base.custom_name() {
            Some(name) => name.clone(),
            None => rspigot_domain::text::Component::translatable(
                entity_translation_key(entity.base.kind),
                Vec::new(),
            ),
        })
    }

    pub(crate) fn item_stack_of(&self, id: EntityId) -> Option<rspigot_domain::item::ItemStack> {
        self.entities
            .store
            .get(id)
            .and_then(|e| item::stack(&e.base).cloned())
    }

    pub fn entity_count(&self) -> usize {
        self.entities.store.len()
    }

    pub fn wait_for_entity_saves(&mut self) {
        while !self.entities.pending_saves.is_empty() {
            let Ok(result) = self.workers.results().recv() else {
                return;
            };
            let failed = matches!(
                &result,
                ChunkResult::Failed { pos, .. } if self.entities.pending_saves.contains_key(pos)
            );
            self.world.chunks.accept(result);
            self.handle_chunk_events();
            if failed {
                return;
            }
        }
    }

    pub fn saved_entity(&self, id: EntityId) -> Option<Compound> {
        self.entity_nbt(self.entities.store.get(id)?, None)
    }

    pub fn block_entity_nbt(&self, pos: BlockPos) -> Option<Compound> {
        self.world
            .chunks
            .get(pos.chunk())?
            .block_entity(pos)
            .map(|entity| entity.data.clone())
    }

    pub fn block_state_at(&self, pos: BlockPos) -> Option<rspigot_domain::BlockStateId> {
        self.world.chunks.block(pos)
    }

    pub fn dragon_parts(
        &self,
        id: EntityId,
    ) -> Option<[Vec3; rspigot_domain::dragon::parts::PART_COUNT]> {
        self.entities.dragons.get(&id).map(|runtime| runtime.parts)
    }

    pub fn dragon_phase_of(
        &self,
        id: EntityId,
    ) -> Option<rspigot_domain::dragon::phase::DragonPhase> {
        self.entities
            .dragons
            .get(&id)
            .map(|runtime| runtime.phases.current())
    }

    pub fn level_snapshot(&self) -> crate::config::LevelData {
        let mut level = self.world.level.clone();
        level.rules = Some(self.config.rules);
        level.pvp = Some(self.config.pvp);
        if let Some(fight) = &self.entities.fight {
            level.dragon_fight = Some(fight.data.to_nbt());
        }
        let end = rspigot_domain::Identifier::minecraft("the_end");
        let end_level = if self.world.dimension.key == end {
            Some(&self.world.level)
        } else {
            self.dormant.get(&end).map(|state| &state.world.level)
        };
        if let Some(end_level) = end_level {
            level.end_clock = Some((end_level.day_time, end_level.clock));
        }
        level
    }

    pub fn dragon_fight_data(&self) -> Option<rspigot_domain::dragon::fight::FightData> {
        self.entities.fight.as_ref().map(|fight| fight.data.clone())
    }

    pub fn cargo_of(&self, id: EntityId) -> Vec<rspigot_domain::item::Slot> {
        self.entities
            .store
            .get(id)
            .and_then(crate::vehicles::cargo_of)
            .map_or_else(Vec::new, |cargo| cargo.items.clone())
    }

    pub fn entities_of(&self, kind: Kind) -> Vec<EntitySnapshot> {
        self.entities
            .store
            .iter()
            .filter(|e| e.base.kind == kind)
            .map(|e| EntitySnapshot {
                id: e.base.id,
                uuid: e.base.uuid,
                position: e.base.position,
                velocity: e.base.velocity,
                yaw: e.base.yaw,
                on_ground: e.base.on_ground,
                health: e.living().map(|_| living::health(&e.base)),
                simulated: e.is_simulated(),
                no_ai: living::is_no_ai(&e.base),
            })
            .collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EntitySnapshot {
    pub id: EntityId,
    pub uuid: Uuid,
    pub position: Vec3,
    pub velocity: Vec3,
    pub yaw: f32,
    pub on_ground: bool,
    pub health: Option<f32>,
    pub simulated: bool,
    pub no_ai: bool,
}

pub(crate) fn entity_translation_key(kind: Kind) -> String {
    let name = kind.name();
    let path = name.strip_prefix("minecraft:").unwrap_or(name);
    format!("entity.minecraft.{path}")
}
