use rspigot_domain::EntityId;
use rspigot_domain::entity::EntityState;

use crate::ports::ClientLink;
use crate::server::Server;

impl<L: ClientLink> Server<L> {
    fn carries_player(&self, vehicle: EntityId) -> bool {
        self.entities
            .rides
            .passengers_of(vehicle)
            .iter()
            .any(|&passenger| self.is_player_entity(passenger) || self.carries_player(passenger))
    }

    pub(crate) fn tick_frozen_vehicles(&mut self) {
        let mut ids = std::mem::take(&mut self.entities.tick_scratch);
        ids.clear();
        self.ticking_entities_into(&mut ids);
        for &id in &ids {
            let Some(entity) = self.entities.store.get(id) else {
                continue;
            };
            if self.is_passenger(id)
                || self.is_player_entity(id)
                || !self.entity_ticking(entity.base.chunk())
                || !self.carries_player(id)
            {
                continue;
            }
            match &entity.state {
                EntityState::Living(_) => self.tick_living_entity(id),
                EntityState::Boat(_) => self.tick_boat(id),
                EntityState::Minecart(_) => self.tick_minecart(id),
                _ => continue,
            }
            self.tick_passengers(id);
            self.entities.store.reindex(id);
        }
        ids.clear();
        self.entities.tick_scratch = ids;
    }
}
