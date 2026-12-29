use rspigot_domain::player::PlayerId;
use rspigot_domain::text::Component;
use rspigot_nbt::Compound;

use crate::commands::Target;
use crate::commands::source::{DataTarget, Relation};
use crate::ports::ClientLink;
use crate::server::Server;

fn invalid(key: &str) -> Component {
    Component::translatable(key, Vec::new())
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn command_data(&self, target: &DataTarget) -> Result<Compound, Component> {
        match target {
            DataTarget::Storage(id) => {
                Ok(self.command_storage.get(id).cloned().unwrap_or_default())
            }
            DataTarget::Block(pos) => self
                .block_entity_nbt(*pos)
                .ok_or_else(|| invalid("commands.data.block.invalid")),
            DataTarget::Entity(Target::Player(id)) => self
                .players
                .get(id)
                .map(|player| crate::player_data::PlayerSave::capture(player).to_nbt())
                .ok_or_else(|| invalid("commands.data.entity.invalid")),
            DataTarget::Entity(Target::Entity(id)) => self
                .saved_entity(*id)
                .ok_or_else(|| invalid("commands.data.entity.invalid")),
        }
    }

    pub(crate) fn set_command_data(
        &mut self,
        target: &DataTarget,
        data: Compound,
    ) -> Result<(), Component> {
        match target {
            DataTarget::Storage(id) => {
                self.command_storage_dirty.insert(id.namespace().to_owned());
                self.command_storage.insert(id.clone(), data);
                Ok(())
            }
            DataTarget::Block(pos) => {
                let chunk = self
                    .world
                    .chunks
                    .chunk_mut(pos.chunk())
                    .ok_or_else(|| invalid("commands.data.block.invalid"))?;
                let mut entity = chunk
                    .block_entity(*pos)
                    .cloned()
                    .ok_or_else(|| invalid("commands.data.block.invalid"))?;
                entity.data = data;
                chunk.set_block_entity(entity);
                Ok(())
            }
            DataTarget::Entity(Target::Entity(id)) => self.replace_entity_data(*id, data),
            DataTarget::Entity(Target::Player(_)) => Err(invalid("commands.data.entity.invalid")),
        }
    }

    fn replace_entity_data(
        &mut self,
        id: rspigot_domain::EntityId,
        mut data: Compound,
    ) -> Result<(), Component> {
        let (uuid, kind) = self
            .entities
            .store
            .get(id)
            .map(|entity| (entity.base.uuid, entity.base.kind))
            .ok_or_else(|| invalid("commands.data.entity.invalid"))?;
        data.insert("UUID", rspigot_domain::entity::save::uuid_tag(uuid));
        data.insert("id", kind.name());
        let entity = rspigot_domain::entity::save::load_entity(&data, id, uuid)
            .map_err(|_| invalid("commands.data.entity.invalid"))?;
        let slot = self
            .entities
            .store
            .get_mut(id)
            .ok_or_else(|| invalid("commands.data.entity.invalid"))?;
        *slot = entity;
        Ok(())
    }

    pub(crate) fn target_of_entity(&self, id: rspigot_domain::EntityId) -> Option<Target> {
        if let Some(player) = self.player_by_entity(id) {
            return Some(Target::Player(player.id));
        }
        self.entities.store.get(id).map(|_| Target::Entity(id))
    }

    pub(crate) fn entity_id_of(&self, target: Target) -> Option<rspigot_domain::EntityId> {
        match target {
            Target::Player(id) => self.players.get(&id).map(|p| p.entity_id),
            Target::Entity(id) => Some(id),
        }
    }

    fn saved_owner_of(&self, entity: rspigot_domain::EntityId) -> Option<uuid::Uuid> {
        let saved = self.saved_entity(entity)?;
        ["Owner", "owner"]
            .into_iter()
            .find_map(|key| saved.get(key))
            .and_then(rspigot_domain::entity::save::read_uuid)
    }

    pub(crate) fn relations_of(&self, target: Target, relation: Relation) -> Vec<Target> {
        let Some(entity) = self.entity_id_of(target) else {
            return Vec::new();
        };
        let rides = &self.entities.rides;
        let found: Vec<rspigot_domain::EntityId> = match relation {
            Relation::Vehicle => rides.vehicle_of(entity).into_iter().collect(),
            Relation::Passengers => rides.passengers_of(entity).to_vec(),
            Relation::Controller => rides
                .passengers_of(entity)
                .iter()
                .copied()
                .find(|passenger| self.player_by_entity(*passenger).is_some())
                .into_iter()
                .collect(),
            Relation::Leasher => self
                .entities
                .store
                .get(entity)
                .and_then(|e| self.leash_holder_of(e))
                .into_iter()
                .collect(),
            Relation::Owner => self
                .entities
                .store
                .get(entity)
                .and_then(|e| rspigot_domain::entity::tamable::owner(&e.base))
                .or_else(|| self.saved_owner_of(entity))
                .and_then(|uuid| {
                    self.entities
                        .store
                        .by_uuid(uuid)
                        .or_else(|| self.players.get(&PlayerId(uuid)).map(|p| p.entity_id))
                })
                .into_iter()
                .collect(),
            Relation::Origin => self
                .saved_owner_of(entity)
                .and_then(|uuid| {
                    self.entities
                        .store
                        .by_uuid(uuid)
                        .or_else(|| self.players.get(&PlayerId(uuid)).map(|p| p.entity_id))
                })
                .into_iter()
                .collect(),
            Relation::Target => self.mob_target(entity).into_iter().collect(),
            Relation::Attacker => self
                .entities
                .store
                .get(entity)
                .and_then(|e| e.living())
                .and_then(|living| living.damage.last_hurt_by_mob)
                .into_iter()
                .collect(),
        };
        found
            .into_iter()
            .filter_map(|id| self.target_of_entity(id))
            .collect()
    }
}
