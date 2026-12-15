use rspigot_domain::entity::knot;
use rspigot_domain::entity::save::uuid_tag;
use rspigot_domain::entity::{Aabb, Entity, EntityState, RemovalReason};
use rspigot_domain::game_event::GameEvent;
use rspigot_domain::item::OFFHAND_SLOT;
use rspigot_domain::player::{GameMode, PlayerId};
use rspigot_domain::{BlockPos, EntityId, Vec3};
use rspigot_entities::{EntityKind as Kind, SoundSource};
use rspigot_items::ItemKind;
use rspigot_nbt::Compound;

use crate::bucket::slot_of;
use crate::events::Hand;
use crate::game_events::GameEventContext;
use crate::interact::Interaction;
use crate::leash::{holder_block, holder_uuid};
use crate::plugins::events::{
    EntityRemoveCause, EntityUnleashReason, Face, HangingBreak, HangingBreakByEntity,
    HangingBreakRemoveCause, HangingPlace, PlayerLeashEntity, PlayerUnleashEntity,
};
use crate::plugins::steps::{LeashStep, UseOnStep};
use crate::plugins::{Continuation, EventKind, EventPayload, Lane};
use crate::ports::ClientLink;
use crate::server::Server;
use crate::spawning::LEASH;

impl<L: ClientLink> Server<L> {
    pub(crate) fn knot_at(&self, pos: BlockPos) -> Option<EntityId> {
        let (x, y, z) = (f64::from(pos.x), f64::from(pos.y), f64::from(pos.z));
        let area = Aabb::new(x - 1.0, y - 1.0, z - 1.0, x + 1.0, y + 1.0, z + 1.0);
        self.entities
            .store
            .touching(area)
            .find(|entity| {
                knot::is_knot(entity.base.kind)
                    && !entity.base.is_removed()
                    && knot::block_of(&entity.base) == pos
            })
            .map(|entity| entity.base.id)
    }

    pub(crate) fn create_knot(&mut self, pos: BlockPos) -> Option<EntityId> {
        let mut base = self.new_entity_base(Kind::LeashKnot);
        let state = knot::define(&mut base, pos);
        let entity = Entity::new(base, EntityState::Decor(Box::new(state)));
        self.place_entity(entity).ok()
    }

    fn knot_for(&mut self, pos: BlockPos) -> Option<(EntityId, bool)> {
        match self.knot_at(pos) {
            Some(existing) => Some((existing, false)),
            None => self.create_knot(pos).map(|created| (created, true)),
        }
    }

    fn entity_center(&self, id: EntityId) -> Option<Vec3> {
        self.entities
            .store
            .get(id)
            .map(|entity| entity.base.bounding_box().center())
    }

    fn player_center(&self, player: PlayerId) -> Option<Vec3> {
        let owner = self.players.get(&player)?;
        Some(Vec3::new(
            owner.position.x,
            owner.position.y + owner.height() / 2.0,
            owner.position.z,
        ))
    }

    fn leashed_mobs_around(
        &self,
        center: Vec3,
        held_by: impl Fn(&Compound) -> bool,
    ) -> Vec<EntityId> {
        self.entities
            .store
            .touching(knot::area_around(center))
            .filter(|entity| entity.extra.contains_key(LEASH) && held_by(&entity.extra))
            .map(|entity| entity.base.id)
            .collect()
    }

    pub(crate) fn mobs_leashed_to_pos(&self, pos: BlockPos) -> Vec<EntityId> {
        self.leashed_mobs_around(knot::position_of(pos), |extra| {
            holder_block(extra) == Some(pos)
        })
    }

    fn mobs_leashed_to_player(&self, player: PlayerId, center: Vec3) -> Vec<EntityId> {
        self.leashed_mobs_around(center, |extra| holder_uuid(extra) == Some(player.0))
            .into_iter()
            .filter(|mob| self.leash_target_alive(*mob))
            .collect()
    }

    pub(crate) fn use_fence_lead(&mut self, step: &UseOnStep) -> bool {
        if !knot::is_fence(step.clicked) {
            return false;
        }
        let Some(player) = self.players.get(&step.player) else {
            return false;
        };
        if player.game_mode == GameMode::Spectator {
            return false;
        }
        let holding =
            player.inventory.held().is_some() || player.inventory.get(OFFHAND_SLOT).is_some();
        let lead_in_hand = player
            .inventory
            .get(step.slot)
            .is_some_and(|stack| stack.item == ItemKind::Lead.id());
        let by_block = !(player.sneaking && holding);
        let by_item = lead_in_hand && player.game_mode != GameMode::Adventure;
        if !by_block && !by_item {
            return false;
        }
        let center = Vec3::new(
            f64::from(step.pos.x) + knot::CENTER_OFFSET,
            f64::from(step.pos.y) + knot::CENTER_OFFSET,
            f64::from(step.pos.z) + knot::CENTER_OFFSET,
        );
        let candidates = self.mobs_leashed_to_player(step.player, center);
        if candidates.is_empty() {
            return false;
        }
        let Some((knot_id, created)) = self.knot_for(step.pos) else {
            return false;
        };
        if created {
            self.notify_hanging_place(step.player, knot_id, step.pos, step.hand);
        }
        let Some(holder_center) = self.entity_center(knot_id) else {
            return false;
        };
        let eligible: Vec<EntityId> = candidates
            .into_iter()
            .filter(|mob| self.can_have_leash_attached_to(*mob, knot_id, holder_center))
            .collect();
        if eligible.is_empty() {
            if created {
                self.discard_empty_knot(step.pos);
            }
            return false;
        }
        self.start_knot_ties(step.player, step.hand, knot_id, &eligible);
        true
    }

    fn notify_hanging_place(
        &mut self,
        player: PlayerId,
        knot_id: EntityId,
        pos: BlockPos,
        hand: Hand,
    ) {
        let lane = self.lane_for(Some(player), knot_id);
        self.fire(
            lane,
            Continuation::Notice(EventKind::HangingPlace),
            move |server: &Self| {
                Some(EventPayload::HangingPlace(HangingPlace {
                    block: pos,
                    block_face: Face::Itself,
                    entity: server.entity_view(knot_id)?,
                    hand: Some(slot_of(hand)),
                    item_stack: None,
                    player: server.snapshot_of(player),
                }))
            },
        );
    }

    fn start_knot_ties(
        &mut self,
        player: PlayerId,
        hand: Hand,
        knot_id: EntityId,
        mobs: &[EntityId],
    ) -> bool {
        if let Some(entity) = self.entities.store.get_mut(knot_id) {
            for mob in mobs {
                knot::add_pending(&mut entity.extra, mob.0);
            }
        }
        self.ask_each(mobs, |server, mob| {
            server.ask_knot_leash(player, mob, hand, knot_id)
        })
    }

    fn ask_knot_leash(
        &mut self,
        player: PlayerId,
        mob: EntityId,
        hand: Hand,
        knot_id: EntityId,
    ) -> bool {
        let mut then = Continuation::Leash(Box::new(LeashStep {
            player,
            target: mob,
            hand,
            stack: None,
            parked: false,
        }));
        let parked = self.parks(Lane::Player(player), &then);
        if let Continuation::Leash(step) = &mut then {
            step.parked = parked;
        }
        self.fire(player, then, move |server| {
            Some(EventPayload::PlayerLeashEntity(PlayerLeashEntity {
                entity: server.entity_view(mob)?,
                hand: slot_of(hand),
                leash_holder: server.subject_view(knot_id)?,
                player: server.snapshot_of(player)?,
            }))
        });
        parked
    }

    fn ask_leash_back(&mut self, player: PlayerId, mob: EntityId, hand: Hand) -> bool {
        let holder = self.players.get(&player).map(|owner| owner.entity_id);
        let mut then = Continuation::Leash(Box::new(LeashStep {
            player,
            target: mob,
            hand,
            stack: None,
            parked: false,
        }));
        let parked = self.parks(Lane::Player(player), &then);
        if let Continuation::Leash(step) = &mut then {
            step.parked = parked;
        }
        self.fire(player, then, move |server| {
            Some(EventPayload::PlayerLeashEntity(PlayerLeashEntity {
                entity: server.entity_view(mob)?,
                hand: slot_of(hand),
                leash_holder: server.subject_view(holder?)?,
                player: server.snapshot_of(player)?,
            }))
        });
        parked
    }

    fn ask_knot_unleash(&mut self, player: PlayerId, mob: EntityId, hand: Hand) -> bool {
        let mut then = Continuation::Unleash(Box::new(LeashStep {
            player,
            target: mob,
            hand,
            stack: None,
            parked: false,
        }));
        let parked = self.parks(Lane::Player(player), &then);
        if let Continuation::Unleash(step) = &mut then {
            step.parked = parked;
        }
        self.fire(player, then, move |server| {
            let entity = server.entity_view(mob)?;
            Some(EventPayload::PlayerUnleashEntity(PlayerUnleashEntity {
                entity_type: entity.kind.clone(),
                entity,
                hand: slot_of(hand),
                player: server.snapshot_of(player)?,
                reason: EntityUnleashReason::PlayerUnleash,
            }))
        });
        parked
    }

    pub(crate) fn knot_interact(
        &mut self,
        player: PlayerId,
        target: EntityId,
        hand: Hand,
    ) -> Option<Interaction> {
        let entity = self.entities.store.get(target)?;
        if !knot::is_knot(entity.base.kind) || entity.base.is_removed() {
            return None;
        }
        let pos = knot::block_of(&entity.base);
        let knot_center = entity.base.bounding_box().center();
        let player_center = self.player_center(player)?;
        let held: Vec<EntityId> = self
            .mobs_leashed_to_player(player, player_center)
            .into_iter()
            .filter(|mob| self.can_have_leash_attached_to(*mob, target, knot_center))
            .collect();
        if !held.is_empty() {
            let parked = self.start_knot_ties(player, hand, target, &held);
            return Some(Self::knot_result(parked));
        }
        if self.players.get(&player)?.sneaking {
            return None;
        }
        let tied: Vec<EntityId> = self
            .mobs_leashed_to_pos(pos)
            .into_iter()
            .filter(|mob| {
                let owner = self.players.get(&player).map(|owner| owner.entity_id);
                owner.is_some_and(|owner| {
                    self.can_have_leash_attached_to(*mob, owner, player_center)
                })
            })
            .collect();
        if tied.is_empty() {
            return None;
        }
        let parked = self.ask_each(&tied, |server, mob| {
            server.ask_knot_unleash(player, mob, hand)
        });
        Some(Self::knot_result(parked))
    }

    fn ask_each(
        &mut self,
        mobs: &[EntityId],
        mut ask: impl FnMut(&mut Self, EntityId) -> bool,
    ) -> bool {
        let mut parked = false;
        for mob in mobs {
            parked |= ask(self, *mob);
        }
        parked
    }

    fn knot_result(parked: bool) -> Interaction {
        if parked {
            Interaction::Consume
        } else {
            Interaction::ServerOnly
        }
    }

    pub(crate) fn knot_attack(&mut self, player: PlayerId, target: EntityId) -> bool {
        let Some(entity) = self.entities.store.get(target) else {
            return false;
        };
        if !knot::is_knot(entity.base.kind) {
            return false;
        }
        if entity.base.is_removed() {
            return true;
        }
        let pos = knot::block_of(&entity.base);
        if self.is_protected(player, pos) {
            return true;
        }
        let Some(remover) = self.players.get(&player).map(|owner| owner.entity_id) else {
            return true;
        };
        let lane = self.lane_for(Some(player), target);
        self.fire(
            lane,
            Continuation::Notice(EventKind::HangingBreakByEntity),
            move |server: &Self| {
                Some(EventPayload::HangingBreakByEntity(HangingBreakByEntity {
                    cause: HangingBreakRemoveCause::Entity,
                    entity: server.entity_view(target)?,
                    remover: server.subject_view(remover),
                }))
            },
        );
        self.break_knot(target, RemovalReason::Killed, EntityRemoveCause::Death);
        true
    }

    pub(crate) fn break_knot(
        &mut self,
        knot_id: EntityId,
        reason: RemovalReason,
        cause: EntityRemoveCause,
    ) {
        let Some(entity) = self.entities.store.get(knot_id) else {
            return;
        };
        let pos = knot::block_of(&entity.base);
        let at = entity.base.position;
        let mobs = self.mobs_leashed_to_pos(pos);
        self.remove_entity(knot_id, reason, Some(cause));
        if reason == RemovalReason::Killed {
            self.game_event(GameEvent::EntityDie, at, GameEventContext::of(None));
        }
        self.play_sound(
            None,
            at,
            knot::LEAD_UNTIED_SOUND,
            SoundSource::Neutral,
            1.0,
            1.0,
        );
        for mob in mobs {
            self.drop_leash(mob, EntityUnleashReason::HolderGone);
        }
    }

    pub(crate) fn discard_empty_knot(&mut self, pos: BlockPos) {
        let Some(knot_id) = self.knot_at(pos) else {
            return;
        };
        let pending = self
            .entities
            .store
            .get(knot_id)
            .is_some_and(|entity| !knot::pending(&entity.extra).is_empty());
        if pending || !self.mobs_leashed_to_pos(pos).is_empty() {
            return;
        }
        self.remove_entity(
            knot_id,
            RemovalReason::Discarded,
            Some(EntityRemoveCause::Drop),
        );
    }

    pub(crate) fn live_knot_for(&mut self, mob: EntityId, pos: BlockPos) -> Option<EntityId> {
        let linked = self.entities.leash_links.contains_key(&mob);
        let Some(knot_id) = self.knot_at(pos) else {
            if linked {
                self.drop_leash(mob, EntityUnleashReason::HolderGone);
                return None;
            }
            return self.create_knot(pos);
        };
        let interval = self.config.world_keys.hanging_tick_frequency;
        let due = self
            .entities
            .store
            .get(knot_id)
            .is_some_and(|entity| knot::check_due(entity.base.tick_count, interval));
        if due && !self.world.chunks.block(pos).is_some_and(knot::is_fence) {
            self.break_unsupported_knot(knot_id, pos);
            return None;
        }
        Some(knot_id)
    }

    fn break_unsupported_knot(&mut self, knot_id: EntityId, pos: BlockPos) {
        let cause = if self
            .world
            .chunks
            .block(pos)
            .is_some_and(|state| state.is_air())
        {
            HangingBreakRemoveCause::Physics
        } else {
            HangingBreakRemoveCause::Obstruction
        };
        let lane = self.lane_for(None, knot_id);
        self.fire(
            lane,
            Continuation::Notice(EventKind::HangingBreak),
            move |server: &Self| {
                Some(EventPayload::HangingBreak(HangingBreak {
                    cause,
                    entity: server.entity_view(knot_id)?,
                }))
            },
        );
        self.break_knot(knot_id, RemovalReason::Discarded, EntityRemoveCause::Drop);
    }

    fn take_pending_knot(&mut self, mob: EntityId) -> Option<EntityId> {
        let knot_id = self
            .entities
            .store
            .iter()
            .find(|entity| {
                knot::is_knot(entity.base.kind) && knot::pending(&entity.extra).contains(&mob.0)
            })
            .map(|entity| entity.base.id)?;
        let entity = self.entities.store.get_mut(knot_id)?;
        knot::take_pending(&mut entity.extra, mob.0);
        Some(knot_id)
    }

    fn knot_tied_effects(&mut self, pos: BlockPos, player: PlayerId) {
        let now = self.current_tick() as i64;
        let at = knot::position_of(pos);
        if let Some(knot_id) = self.knot_at(pos) {
            let Some(entity) = self.entities.store.get_mut(knot_id) else {
                return;
            };
            if entity.extra.get_i64(knot::TIED_AT) == Some(now) {
                return;
            }
            entity.extra.insert(knot::TIED_AT, now);
        }
        self.play_sound(
            None,
            at,
            knot::LEAD_TIED_SOUND,
            SoundSource::Neutral,
            1.0,
            1.0,
        );
        let owner = self.players.get(&player).map(|owner| owner.entity_id);
        self.game_event(GameEvent::BlockAttach, at, GameEventContext::of(owner));
    }

    pub(crate) fn finish_knot_leash(&mut self, step: LeashStep, cancelled: bool) {
        let held_on_block = self
            .entities
            .store
            .get(step.target)
            .and_then(|entity| holder_block(&entity.extra));
        match held_on_block {
            Some(pos) => self.finish_knot_to_player(&step, pos, cancelled),
            None => self.finish_player_to_knot(&step, cancelled),
        }
    }

    fn finish_player_to_knot(&mut self, step: &LeashStep, cancelled: bool) {
        let LeashStep {
            player,
            target,
            hand,
            parked,
            ..
        } = *step;
        let Some(knot_id) = self.take_pending_knot(target) else {
            return;
        };
        let Some(pos) = self
            .entities
            .store
            .get(knot_id)
            .map(|entity| knot::block_of(&entity.base))
        else {
            return;
        };
        if cancelled {
            self.resend_link(player, target);
            self.discard_empty_knot(pos);
            return;
        }
        let still = self.leash_target_alive(target)
            && self
                .entities
                .store
                .get(target)
                .is_some_and(|entity| holder_uuid(&entity.extra) == Some(player.0));
        if !still {
            self.discard_empty_knot(pos);
            return;
        }
        if let Some(entity) = self.entities.store.get_mut(target) {
            entity.extra.insert(LEASH, knot::holder_tag(pos));
        }
        self.announce_leash(target, knot_id);
        self.knot_tied_effects(pos, player);
        if parked {
            self.player_swing(player, hand, true);
        }
    }

    fn finish_knot_to_player(&mut self, step: &LeashStep, pos: BlockPos, cancelled: bool) {
        let LeashStep {
            player,
            target,
            hand,
            parked,
            ..
        } = *step;
        if cancelled {
            self.resend_link(player, target);
            return;
        }
        let Some(holder) = self.players.get(&player).map(|owner| owner.entity_id) else {
            return;
        };
        if !self.leash_target_alive(target) {
            return;
        }
        if let Some(entity) = self.entities.store.get_mut(target) {
            let mut link = Compound::new();
            link.insert("UUID", uuid_tag(player.0));
            entity.extra.insert(LEASH, link);
        }
        self.announce_leash(target, holder);
        self.knot_tied_effects(pos, player);
        self.discard_empty_knot(pos);
        if parked {
            self.player_swing(player, hand, true);
        }
    }

    pub(crate) fn finish_knot_unleash(&mut self, player: PlayerId, target: EntityId, hand: Hand) {
        if !self.leash_target_alive(target) {
            return;
        }
        self.ask_leash_back(player, target, hand);
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use rspigot_blocks::BlockKind;
    use rspigot_domain::entity::save::load_entity;
    use rspigot_domain::player::{ClientSettings, GameProfile};
    use rspigot_domain::text::Component;
    use rspigot_nbt::Tag;
    use uuid::Uuid;

    use super::*;
    use crate::config::{GameConfig, LevelData};
    use crate::events::{ClientEvent, Direction, Inbound};
    use crate::mob_actions::new_mob;
    use crate::plugins::events::EntityUnleashReason;
    use crate::status::StatusBoard;
    use crate::world_state::tests::Quiet;

    const FENCE: BlockPos = BlockPos::new(3, 63, 3);

    #[derive(Clone, Default)]
    struct Record(Arc<Mutex<Vec<ClientEvent>>>);

    impl ClientLink for Record {
        fn send(&self, event: ClientEvent) {
            self.0.lock().unwrap().push(event);
        }

        fn disconnect(&self, _: Component) {}

        fn is_connected(&self) -> bool {
            true
        }
    }

    fn arrive() -> (Server<Record>, PlayerId, Record) {
        let config = GameConfig {
            chunk_workers: 1,
            spawn_chunk_radius: 1,
            ..GameConfig::default()
        };
        let mut server = Server::new(
            config,
            LevelData::default(),
            Arc::new(Quiet),
            Arc::new(Quiet),
            StatusBoard::new(1),
        )
        .with_rng_seed(5);
        server.wait_for_spawn(Duration::from_secs(10));
        let id = PlayerId::offline("Alice");
        let link = Record::default();
        server.handle(Inbound::Join {
            profile: GameProfile {
                id,
                name: "Alice".to_owned(),
                properties: Vec::new(),
            },
            settings: ClientSettings::default(),
            link: link.clone(),
            address: [127, 0, 0, 1].into(),
            session: 1,
        });
        server.deliver();
        let player = server.players.get_mut(&id).unwrap();
        player.position = Vec3::new(0.5, 63.0, 0.5);
        player.vitals.load_timeout = 0;
        server
            .world
            .chunks
            .set_block(FENCE, BlockKind::OakFence.default_state());
        (server, id, link)
    }

    fn cow_at(server: &mut Server<Record>, x: f64, z: f64) -> EntityId {
        let mut base = server.new_entity_base(Kind::Cow);
        base.position = Vec3::new(x, 63.0, z);
        server
            .place_entity(new_mob(base))
            .expect("the cow is placed")
    }

    fn led_cow(server: &mut Server<Record>, id: PlayerId, x: f64, z: f64) -> EntityId {
        let cow = cow_at(server, x, z);
        let holder = server.players.get(&id).unwrap().entity_id;
        server.tie_leash(cow, holder).expect("the cow is tied");
        cow
    }

    fn click_fence(server: &mut Server<Record>, id: PlayerId) -> bool {
        let step = UseOnStep {
            player: id,
            hand: Hand::Main,
            slot: 36,
            pos: FENCE,
            face: Direction::Up,
            cursor: Vec3::new(0.5, 1.0, 0.5),
            sequence: 0,
            stack: None,
            clicked: server.world.chunks.block(FENCE).unwrap(),
            game_mode: GameMode::Survival,
            block_denied: false,
        };
        server.use_fence_lead(&step)
    }

    fn knots(server: &Server<Record>) -> Vec<EntityId> {
        server
            .entities_of(Kind::LeashKnot)
            .iter()
            .map(|knot| knot.id)
            .collect()
    }

    fn leash_of(server: &Server<Record>, id: EntityId) -> Option<Tag> {
        server.entities.store.get(id)?.extra.get(LEASH).cloned()
    }

    fn held_by_player(server: &Server<Record>, id: EntityId, player: PlayerId) -> bool {
        server
            .entities
            .store
            .get(id)
            .is_some_and(|entity| holder_uuid(&entity.extra) == Some(player.0))
    }

    fn sounds(link: &Record, name: &str) -> usize {
        link.0
            .lock()
            .unwrap()
            .iter()
            .filter(|event| matches!(event, ClientEvent::Sound { sound, .. } if *sound == name))
            .count()
    }

    fn knot_tag() -> Tag {
        Tag::IntArray(vec![FENCE.x, FENCE.y, FENCE.z])
    }

    #[test]
    fn a_fence_click_ties_every_led_mob_to_one_new_knot_and_plays_the_tied_sound() {
        let (mut server, id, link) = arrive();
        let first = led_cow(&mut server, id, 2.5, 2.5);
        let second = led_cow(&mut server, id, 4.5, 2.5);
        assert!(click_fence(&mut server, id));
        server.deliver();
        let all = knots(&server);
        assert_eq!(all.len(), 1);
        assert_eq!(leash_of(&server, first), Some(knot_tag()));
        assert_eq!(leash_of(&server, second), Some(knot_tag()));
        assert_eq!(server.entities.leash_links.get(&first), Some(&all[0]));
        assert_eq!(server.entities.leash_links.get(&second), Some(&all[0]));
        assert_eq!(
            server
                .entities
                .store
                .get(first)
                .and_then(|entity| server.leash_holder_of(entity)),
            Some(all[0])
        );
        assert_eq!(sounds(&link, "minecraft:item.lead.tied"), 1);
    }

    #[test]
    fn the_knot_stands_on_the_fence_and_is_sent_to_clients_as_a_leash_knot() {
        let (mut server, id, link) = arrive();
        for _ in 0..5 {
            server.tick();
        }
        led_cow(&mut server, id, 2.5, 2.5);
        assert!(click_fence(&mut server, id));
        server.deliver();
        let knot = knots(&server)[0];
        let position = server.entities.store.get(knot).unwrap().base.position;
        assert_eq!(position, Vec3::new(3.5, 63.375, 3.5));
        let spawned = link.0.lock().unwrap().iter().any(|event| {
            matches!(
                event,
                ClientEvent::SpawnEntity { entity, kind: crate::events::EntityKind::Other(raw), data: 0, .. }
                    if *entity == knot && *raw == Kind::LeashKnot.id().0
            )
        });
        assert!(spawned);
    }

    #[test]
    fn a_fence_click_without_a_led_mob_does_nothing() {
        let (mut server, id, _) = arrive();
        cow_at(&mut server, 2.5, 2.5);
        assert!(!click_fence(&mut server, id));
        assert!(knots(&server).is_empty());
    }

    #[test]
    fn a_click_on_a_block_that_is_not_a_fence_does_nothing() {
        let (mut server, id, _) = arrive();
        led_cow(&mut server, id, 2.5, 2.5);
        server
            .world
            .chunks
            .set_block(FENCE, BlockKind::OakFenceGate.default_state());
        assert!(!click_fence(&mut server, id));
        assert!(knots(&server).is_empty());
    }

    #[test]
    fn a_second_click_ties_new_mobs_to_the_same_knot() {
        let (mut server, id, _) = arrive();
        let first = led_cow(&mut server, id, 2.5, 2.5);
        assert!(click_fence(&mut server, id));
        let second = led_cow(&mut server, id, 4.5, 2.5);
        assert!(click_fence(&mut server, id));
        assert_eq!(knots(&server).len(), 1);
        assert_eq!(leash_of(&server, first), Some(knot_tag()));
        assert_eq!(leash_of(&server, second), Some(knot_tag()));
    }

    #[test]
    fn a_mob_that_cannot_be_leashed_stays_on_the_player_and_leaves_no_knot() {
        let (mut server, id, _) = arrive();
        let mut base = server.new_entity_base(Kind::Zombie);
        base.position = Vec3::new(2.5, 63.0, 2.5);
        let zombie = server.place_entity(new_mob(base)).unwrap();
        let holder = server.players.get(&id).unwrap().entity_id;
        server.tie_leash(zombie, holder).unwrap();
        assert!(!click_fence(&mut server, id));
        assert!(held_by_player(&server, zombie, id));
        assert!(knots(&server).is_empty());
    }

    #[test]
    fn a_mob_too_far_for_the_lead_stays_on_the_player() {
        let (mut server, id, _) = arrive();
        let cow = led_cow(&mut server, id, 2.5, 2.5);
        server.entities.store.get_mut(cow).unwrap().base.position = Vec3::new(18.5, 63.0, 3.5);
        assert!(!click_fence(&mut server, id));
        assert!(held_by_player(&server, cow, id));
        assert!(knots(&server).is_empty());
    }

    #[test]
    fn a_cancelled_leash_event_keeps_the_mob_on_the_player_and_drops_the_empty_knot() {
        let (mut server, id, link) = arrive();
        let cow = led_cow(&mut server, id, 2.5, 2.5);
        let knot = server.create_knot(FENCE).unwrap();
        knot::add_pending(
            &mut server.entities.store.get_mut(knot).unwrap().extra,
            cow.0,
        );
        let step = LeashStep {
            player: id,
            target: cow,
            hand: Hand::Main,
            stack: None,
            parked: false,
        };
        server.finish_knot_leash(step, true);
        server.deliver();
        assert!(held_by_player(&server, cow, id));
        assert!(knots(&server).is_empty());
        assert_eq!(sounds(&link, "minecraft:item.lead.tied"), 0);
    }

    #[test]
    fn one_cancelled_tie_leaves_the_other_mob_on_the_knot() {
        let (mut server, id, _) = arrive();
        let first = led_cow(&mut server, id, 2.5, 2.5);
        let second = led_cow(&mut server, id, 4.5, 2.5);
        let knot = server.create_knot(FENCE).unwrap();
        for cow in [first, second] {
            knot::add_pending(
                &mut server.entities.store.get_mut(knot).unwrap().extra,
                cow.0,
            );
        }
        let step = |target| LeashStep {
            player: id,
            target,
            hand: Hand::Main,
            stack: None,
            parked: false,
        };
        server.finish_knot_leash(step(first), true);
        server.finish_knot_leash(step(second), false);
        assert!(held_by_player(&server, first, id));
        assert_eq!(leash_of(&server, second), Some(knot_tag()));
        assert_eq!(knots(&server), vec![knot]);
    }

    #[test]
    fn clicking_the_knot_takes_every_mob_back_and_removes_the_knot() {
        let (mut server, id, _) = arrive();
        let first = led_cow(&mut server, id, 2.5, 2.5);
        let second = led_cow(&mut server, id, 4.5, 2.5);
        assert!(click_fence(&mut server, id));
        let knot = knots(&server)[0];
        let result = server.knot_interact(id, knot, Hand::Main);
        assert!(result.is_some());
        assert!(held_by_player(&server, first, id));
        assert!(held_by_player(&server, second, id));
        assert!(knots(&server).is_empty());
        assert_eq!(
            server.entities.leash_links.get(&first).copied(),
            server.players.get(&id).map(|p| p.entity_id)
        );
    }

    #[test]
    fn a_sneaking_click_on_the_knot_leaves_the_mobs_tied() {
        let (mut server, id, _) = arrive();
        let cow = led_cow(&mut server, id, 2.5, 2.5);
        assert!(click_fence(&mut server, id));
        let knot = knots(&server)[0];
        server.players.get_mut(&id).unwrap().sneaking = true;
        assert!(server.knot_interact(id, knot, Hand::Main).is_none());
        assert_eq!(leash_of(&server, cow), Some(knot_tag()));
    }

    #[test]
    fn clicking_the_knot_while_leading_a_mob_ties_it_there_and_keeps_the_others() {
        let (mut server, id, _) = arrive();
        let tied = led_cow(&mut server, id, 2.5, 2.5);
        assert!(click_fence(&mut server, id));
        let knot = knots(&server)[0];
        let led = led_cow(&mut server, id, 4.5, 2.5);
        assert!(server.knot_interact(id, knot, Hand::Main).is_some());
        assert_eq!(leash_of(&server, tied), Some(knot_tag()));
        assert_eq!(leash_of(&server, led), Some(knot_tag()));
        assert_eq!(knots(&server), vec![knot]);
    }

    #[test]
    fn punching_the_knot_frees_the_mobs_and_drops_a_lead_for_each() {
        let (mut server, id, link) = arrive();
        let first = led_cow(&mut server, id, 2.5, 2.5);
        let second = led_cow(&mut server, id, 4.5, 2.5);
        assert!(click_fence(&mut server, id));
        let knot = knots(&server)[0];
        let before = server.items_on_ground();
        assert!(server.knot_attack(id, knot));
        server.deliver();
        assert!(knots(&server).is_empty());
        assert_eq!(leash_of(&server, first), None);
        assert_eq!(leash_of(&server, second), None);
        assert_eq!(server.items_on_ground(), before + 2);
        assert_eq!(sounds(&link, "minecraft:item.lead.untied"), 1);
    }

    #[test]
    fn a_broken_fence_removes_the_knot_at_the_next_check_and_drops_the_leads() {
        let (mut server, id, _) = arrive();
        let first = led_cow(&mut server, id, 2.5, 2.5);
        let second = led_cow(&mut server, id, 4.5, 2.5);
        assert!(click_fence(&mut server, id));
        let knot = knots(&server)[0];
        server
            .world
            .chunks
            .set_block(FENCE, BlockKind::Air.default_state());
        server.tick_leash(first);
        assert_eq!(knots(&server), vec![knot]);
        server.entities.store.get_mut(knot).unwrap().base.tick_count = 101;
        let before = server.items_on_ground();
        server.tick_leash(first);
        assert!(knots(&server).is_empty());
        assert_eq!(leash_of(&server, first), None);
        assert_eq!(leash_of(&server, second), None);
        assert_eq!(server.items_on_ground(), before + 2);
    }

    #[test]
    fn a_standing_fence_keeps_the_knot_through_the_check() {
        let (mut server, id, _) = arrive();
        let cow = led_cow(&mut server, id, 2.5, 2.5);
        assert!(click_fence(&mut server, id));
        let knot = knots(&server)[0];
        server.entities.store.get_mut(knot).unwrap().base.tick_count = 101;
        server.tick_leash(cow);
        assert_eq!(knots(&server), vec![knot]);
        assert_eq!(leash_of(&server, cow), Some(knot_tag()));
    }

    #[test]
    fn a_mob_dying_free_of_its_knot_lets_the_empty_knot_go() {
        let (mut server, id, _) = arrive();
        let cow = led_cow(&mut server, id, 2.5, 2.5);
        assert!(click_fence(&mut server, id));
        server.drop_leash(cow, EntityUnleashReason::Unknown);
        assert!(knots(&server).is_empty());
    }

    #[test]
    fn a_mob_tied_to_a_knot_is_saved_with_the_block_position_and_tied_again_after_a_reload() {
        let (mut server, id, _) = arrive();
        let cow = led_cow(&mut server, id, 2.5, 2.5);
        assert!(click_fence(&mut server, id));
        let saved = server.saved_entity(cow).expect("a saved cow");
        assert_eq!(saved.get("leash"), Some(&knot_tag()));
        let knot = knots(&server)[0];
        server.remove_entity(cow, RemovalReason::UnloadedToChunk, None);
        server.remove_entity(knot, RemovalReason::UnloadedToChunk, None);
        assert!(knots(&server).is_empty());
        let reloaded = server.new_entity_base(Kind::Cow).id;
        let mut entity = load_entity(&saved, reloaded, Uuid::from_u128(77)).expect("a cow");
        entity.base.id = reloaded;
        let placed = server.place_entity(entity).expect("the cow is placed");
        server.tick_leash(placed);
        let again = knots(&server);
        assert_eq!(again.len(), 1);
        assert_eq!(leash_of(&server, placed), Some(knot_tag()));
        assert_eq!(server.entities.leash_links.get(&placed), Some(&again[0]));
        assert_eq!(
            server.entities.store.get(again[0]).unwrap().base.position,
            Vec3::new(3.5, 63.375, 3.5)
        );
    }

    #[test]
    fn a_world_saved_by_vanilla_with_a_knot_holder_loads_and_recreates_the_knot() {
        let (mut server, _, _) = arrive();
        let cow = cow_at(&mut server, 2.5, 2.5);
        let mut nbt = server.saved_entity(cow).expect("a saved cow");
        server.remove_entity(cow, RemovalReason::Discarded, None);
        nbt.insert("leash", knot_tag());
        let id = server.new_entity_base(Kind::Cow).id;
        let entity = load_entity(&nbt, id, Uuid::from_u128(78)).expect("a cow");
        let placed = server.place_entity(entity).expect("the cow is placed");
        server.tick_leash(placed);
        assert_eq!(knots(&server).len(), 1);
        assert_eq!(leash_of(&server, placed), Some(knot_tag()));
    }
}
