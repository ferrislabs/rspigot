use rspigot_domain::EntityId;
use rspigot_domain::entity::EntityState;
use rspigot_domain::game_event::GameEvent;
use rspigot_entities::EntityKind;
use uuid::Uuid;

use crate::game_events::GameEventContext;
use crate::ports::ClientLink;
use crate::server::Server;

impl<L: ClientLink> Server<L> {
    pub(crate) fn announce_first_shot(&mut self, id: EntityId) {
        let Some(entity) = self.entities.store.get_mut(id) else {
            return;
        };
        let kind = entity.base.kind;
        let first_tick = entity.base.tick_count == 0;
        let (owner, pending): (Option<Uuid>, bool) = match &mut entity.state {
            EntityState::Arrow(state) => (
                state.owner,
                !std::mem::replace(&mut state.has_been_shot, true),
            ),
            EntityState::Thrown(state) if kind != EntityKind::EyeOfEnder => (
                state.owner,
                !std::mem::replace(&mut state.has_been_shot, true),
            ),
            EntityState::Hurting(state) => (
                state.owner,
                !std::mem::replace(&mut state.has_been_shot, true),
            ),
            EntityState::Bullet(state) => (
                state.owner,
                !std::mem::replace(&mut state.has_been_shot, true),
            ),
            EntityState::Firework(state) => (state.owner, state.life == 0),
            EntityState::Hook(state) => (state.owner, first_tick),
            _ => return,
        };
        if !pending {
            return;
        }
        let at = entity.base.position;
        let actor = self.owner_entity(owner);
        self.game_event(GameEvent::ProjectileShoot, at, GameEventContext::of(actor));
    }
}
