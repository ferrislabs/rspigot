use rspigot_domain::bed;
use rspigot_domain::entity::{RemovalReason, save};
use rspigot_domain::player::GameProfile;
use rspigot_domain::{BlockPos, EntityId};
use rspigot_entities::EntityKind;

use crate::advancements::PlayerAdvancements;
use crate::player::Player;
use crate::player_data::{PlayerSave, SavedVehicle};
use crate::player_io::PlayerIo;
use crate::ports::{ClientLink, ProgressFile};
use crate::server::Server;
use crate::stats::{PlayerStats, StatKind};
use rspigot_domain::player::PlayerId;

impl<L: ClientLink> Server<L> {
    pub(crate) fn load_saved_player(&self, profile: &GameProfile) -> Option<PlayerSave> {
        let io: &PlayerIo = self.player_io.as_ref()?;
        let data = match io.load(profile.id) {
            Ok(data) => data?,
            Err(error) => {
                tracing::warn!("Failed to load player data for {}: {error}", profile.name);
                return None;
            }
        };
        match PlayerSave::from_nbt(&data) {
            Ok(save) => Some(save),
            Err(error) => {
                tracing::warn!("Ignoring player data for {}: {error}", profile.name);
                None
            }
        }
    }

    pub(crate) fn load_stats(&self, id: PlayerId) -> PlayerStats {
        let mut stats = self.read_stats(id);
        for (key, value) in &self.config.forced_stats {
            let current = stats.get(StatKind::Custom, key);
            stats.add(StatKind::Custom, key, value.saturating_sub(current));
        }
        stats
    }

    fn read_stats(&self, id: PlayerId) -> PlayerStats {
        let Some(io) = &self.player_io else {
            return PlayerStats::default();
        };
        match io.load_progress(id, ProgressFile::Stats) {
            Ok(text) => {
                text.map_or_else(PlayerStats::default, |text| PlayerStats::from_json(&text))
            }
            Err(error) => {
                tracing::warn!("Failed to load statistics for {id}: {error}");
                PlayerStats::default()
            }
        }
    }

    pub(crate) fn load_advancements(&self, id: PlayerId) -> PlayerAdvancements {
        let Some(io) = &self.player_io else {
            return PlayerAdvancements::default();
        };
        match io.load_progress(id, ProgressFile::Advancements) {
            Ok(text) => text.map_or_else(PlayerAdvancements::default, |text| {
                PlayerAdvancements::from_json(&text)
            }),
            Err(error) => {
                tracing::warn!("Failed to load advancements for {id}: {error}");
                PlayerAdvancements::default()
            }
        }
    }

    pub(crate) fn persist_player(&self, player: &Player<L>, vehicle: Option<SavedVehicle>) {
        if let Some(io) = &self.player_io {
            if self.config.save_players {
                let mut save = PlayerSave::capture(player);
                save.ender_pearls = self.pearl_saves(player.profile.id.0);
                save.raid_omen_position = self.omen_position_of(player.id);
                save.root_vehicle = vehicle;
                io.save(player.id, save.to_nbt());
            }
            if self.config.save_stats {
                io.save_progress(player.id, ProgressFile::Stats, player.stats.to_json());
            }
            if self.config.save_advancements {
                io.save_progress(
                    player.id,
                    ProgressFile::Advancements,
                    player.advancements.to_json(),
                );
            }
        }
    }

    pub(crate) fn persist_all_players(&mut self) {
        let riders: Vec<(PlayerId, EntityId, crate::world_state::DimensionKey)> = self
            .players
            .values()
            .map(|player| (player.id, player.entity_id, player.dim.clone()))
            .collect();
        for (id, entity, dimension) in riders {
            let vehicle = self.in_dimension(&dimension, |server| server.saved_vehicle_of(entity));
            if let Some(player) = self.players.get(&id) {
                self.persist_player(player, vehicle);
            }
        }
        self.save_maps();
        self.save_command_storage();
        self.save_random_sequences();
        self.save_stopwatches();
        self.save_trader_data();
    }

    pub(crate) fn announce_restored(&mut self, id: PlayerId, save: &PlayerSave) {
        self.send_inventory(id);
        for effect in &save.effects {
            self.apply_effect(id, *effect, None);
        }
    }

    fn sole_player_aboard(&self, root: EntityId) -> bool {
        self.entities
            .rides
            .indirect_passengers(root)
            .iter()
            .filter(|passenger| self.player_by_entity.contains_key(passenger))
            .count()
            == 1
    }

    pub(crate) fn saved_vehicle_of(&self, rider: EntityId) -> Option<SavedVehicle> {
        let rides = &self.entities.rides;
        let vehicle = rides.vehicle_of(rider)?;
        let root = rides.root_vehicle(rider);
        let mut link = Some(vehicle);
        while let Some(current) = link {
            if !self.entities.store.get(current)?.base.persist {
                return None;
            }
            link = rides.vehicle_of(current);
        }
        if root == rider || !self.sole_player_aboard(root) {
            return None;
        }
        let attach = self.entities.store.get(vehicle)?.base.uuid;
        let entity = self.entity_nbt(self.entities.store.get(root)?, self.world.level.uuid)?;
        Some(SavedVehicle { attach, entity })
    }

    pub(crate) fn leave_vehicle_for_logout(&mut self, rider: EntityId) -> Option<SavedVehicle> {
        let saved = self.saved_vehicle_of(rider);
        if self.is_passenger(rider) {
            let root = self.entities.rides.root_vehicle(rider);
            if self.sole_player_aboard(root) {
                let tree = self.entities.rides.self_and_passengers(root);
                self.stop_riding_forced(rider);
                for id in tree.into_iter().rev() {
                    if !self.is_player_entity(id) {
                        self.remove_entity(id, RemovalReason::UnloadedWithPlayer, None);
                    }
                }
            }
        }
        self.unride(rider);
        saved
    }

    pub(crate) fn restore_live_state(&mut self, id: PlayerId, save: &PlayerSave) {
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        save.restore_progress(player);
        let dimension = player.dim.clone();
        let rider = player.entity_id;
        self.in_dimension(&dimension, |server| {
            if let Some(pos) = save.raid_omen_position {
                server.restore_omen_position(id, pos);
            }
            if let Some(pos) = save.sleeping_pos {
                server.wake_saved_sleeper(pos);
            }
            if let Some(vehicle) = &save.root_vehicle {
                server.reattach_vehicle(rider, vehicle);
            }
        });
    }

    fn wake_saved_sleeper(&mut self, pos: BlockPos) {
        let state = self.block_or_air(pos);
        if bed::bed_of(state).is_some() && bed::is_occupied(state) {
            self.set_block(pos, bed::with_occupied(state, false));
        }
    }

    fn reattach_vehicle(&mut self, rider: EntityId, saved: &SavedVehicle) {
        let kind = saved.entity.get_str("id").and_then(EntityKind::from_name);
        let id = match kind {
            Some(kind) => self.allocate_entity_id_for(kind),
            None => self.allocate_entity_id(),
        };
        let uuid = self.random_uuid();
        let root = match save::load_entity(&saved.entity, id, uuid) {
            Ok(root) => root,
            Err(error) => {
                tracing::warn!(%error, "Skipping the vehicle of a player that failed to load");
                return;
            }
        };
        if self.entities.store.by_uuid(root.base.uuid).is_some() {
            tracing::warn!("UUID of added entity already exists: {}", root.base.uuid);
            return;
        }
        let Ok(root) = self.place_entity(root) else {
            return;
        };
        let target = std::iter::once(root)
            .chain(self.entities.rides.indirect_passengers(root))
            .find(|candidate| {
                self.entities
                    .store
                    .get(*candidate)
                    .is_some_and(|entity| entity.base.uuid == saved.attach)
            });
        let Some(vehicle) = target else {
            tracing::warn!("Couldn't reattach entity to player");
            let tree = self.entities.rides.self_and_passengers(root);
            for id in tree.into_iter().rev() {
                self.remove_entity(id, RemovalReason::Discarded, None);
            }
            return;
        };
        let was_vehicle = self.entities.rides.is_vehicle(vehicle);
        let players = &self.player_by_entity;
        self.entities
            .rides
            .attach(vehicle, rider, |candidate| players.contains_key(&candidate));
        if self.kind_of(vehicle) == Some(EntityKind::HappyGhast) {
            self.happy_ghast_passenger_added(vehicle, was_vehicle);
        }
        self.position_rider(vehicle, rider);
        self.send_passengers(vehicle);
    }
}
