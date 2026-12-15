use rand::Rng;
use rspigot_domain::entity::Entity;
use rspigot_domain::entity::species::{Species, ravager};
use rspigot_domain::item::ItemStack;
use rspigot_domain::mth::view_vector;
use rspigot_domain::player::PlayerId;
use rspigot_domain::stack_components::{self, BlocksAttacks};
use rspigot_domain::{EntityId, Vec3};
use rspigot_entities::EntityKind as Kind;
use rspigot_entities::SoundSource;
use rspigot_items::EquipmentSlot;

use crate::bow::{UsingItem, hand_slot};
use crate::commands::Target;
use crate::events::{ClientEvent, EntityStatus, Hand};
use crate::health::{DamageSource, SourceEntity};
use crate::player::Player;
use crate::plugins::Holder;
use crate::plugins::events::EntityKnockbackCause;
use crate::ports::ClientLink;
use crate::server::{Audience, Server};

const BLOCK_KNOCKBACK: f64 = 0.5;
const IS_PROJECTILE: &str = "minecraft:is_projectile";
const COLLISION_PUSH_MIN: f64 = 0.009_999_999_776_482_582;
const COLLISION_PUSH: f64 = 0.050_000_000_745_058_06;
const BLOCK_EVENT: i8 = 29;
const BREAK_EVENT: i8 = 30;
const NO_SOURCE_ANGLE: f64 = 3.141_592_741_012_573;
const NORMALIZE_EPSILON: f64 = 1.0e-5;

pub(crate) fn is_shield(stack: &ItemStack) -> bool {
    stack_components::blocks_attacks(stack).is_some()
}

pub(crate) fn starts_raising<L>(player: &Player<L>, hand: Hand, since: u64) -> Option<UsingItem> {
    let stack = player.inventory.get(hand_slot(player, hand))?;
    is_shield(stack).then_some(UsingItem { hand, since })
}

fn collision_push(this: Vec3, other: Vec3) -> Option<(f64, f64)> {
    let dx = other.x - this.x;
    let dz = other.z - this.z;
    let widest = if dx.abs() > dz.abs() { dx } else { dz }.abs();
    if widest < COLLISION_PUSH_MIN {
        return None;
    }
    let root = widest.sqrt();
    let scale = (1.0 / root).min(1.0);
    Some((
        dx / root * scale * COLLISION_PUSH,
        dz / root * scale * COLLISION_PUSH,
    ))
}

pub(crate) fn blocking_angle(yaw: f32, victim: Vec3, source: Option<Vec3>) -> f64 {
    let Some(source) = source else {
        return NO_SOURCE_ANGLE;
    };
    let look = view_vector(0.0, yaw);
    let dx = source.x - victim.x;
    let dz = source.z - victim.z;
    let length = (dx * dx + dz * dz).sqrt();
    if length < NORMALIZE_EPSILON {
        return std::f64::consts::FRAC_PI_2;
    }
    ((dx * look.x + dz * look.z) / length)
        .clamp(-1.0, 1.0)
        .acos()
}

impl<L: ClientLink> Server<L> {
    fn raised_shield(&self, id: PlayerId) -> Option<(Hand, ItemStack, BlocksAttacks)> {
        let player = self.players.get(&id)?;
        let using = player.using_item?;
        let stack = player.inventory.get(hand_slot(player, using.hand))?;
        let blocking = stack_components::blocks_attacks(stack)?;
        let raised = self.current_tick().saturating_sub(using.since) >= blocking.block_delay_ticks;
        raised.then(|| (using.hand, stack.clone(), blocking))
    }

    fn melee_weapon(&self, direct: &SourceEntity) -> Option<ItemStack> {
        match direct.player {
            Some(player) => self.players.get(&player)?.inventory.held().cloned(),
            None => self
                .entities
                .store
                .get(direct.entity)?
                .living()?
                .equipment(EquipmentSlot::Mainhand)
                .cloned(),
        }
    }

    pub(crate) fn block_with_shield(
        &mut self,
        id: PlayerId,
        source: &DamageSource,
        amount: f32,
    ) -> f32 {
        if amount <= 0.0 {
            return 0.0;
        }
        let Some((hand, shield, blocking)) = self.raised_shield(id) else {
            return 0.0;
        };
        if blocking
            .bypassed_by
            .as_deref()
            .is_some_and(|tag| source.kind.in_tag(tag))
        {
            return 0.0;
        }
        let Some(player) = self.players.get(&id) else {
            return 0.0;
        };
        let (entity, position, yaw) = (player.entity_id, player.position, player.rotation.yaw);
        let angle = blocking_angle(yaw, position, source.source_position());
        let blocked = blocking.blocked_amount(source.kind, amount, angle);
        if blocked <= 0.0 {
            return 0.0;
        }
        let pitch = 0.8 + self.rng.random::<f32>() * 0.4;
        if let Some(sound) = &blocking.block_sound {
            self.play_named_sound(None, position, sound, SoundSource::Players, 1.0, pitch);
        }
        self.shield_event(id, entity, BLOCK_EVENT);
        self.count_shield_block(id, blocked);
        let cost = blocking.item_damage(blocked);
        if cost > 0 {
            self.wear(id, hand, cost);
        }
        if !source.kind.in_tag(IS_PROJECTILE)
            && let Some(direct) = source.direct.as_ref().filter(|d| d.kind.living())
        {
            if !self.blocked_by_special_attacker(direct, id) {
                let holder = direct
                    .player
                    .map_or(Holder::Mob(direct.entity), Holder::Player);
                let away = (
                    position.x - direct.position.x,
                    position.z - direct.position.z,
                );
                self.knock(
                    holder,
                    BLOCK_KNOCKBACK,
                    away,
                    EntityKnockbackCause::ShieldBlock,
                    Some(entity),
                );
            }
            let disable = self
                .melee_weapon(direct)
                .and_then(|stack| stack_components::weapon(&stack))
                .map_or(0.0, |weapon| weapon.disable_blocking_seconds);
            let ticks = blocking.disable_ticks(disable);
            if ticks > 0 {
                self.disable_shield(id, &shield, &blocking, ticks);
            }
        }
        blocked
    }

    fn blocked_by_special_attacker(&mut self, attacker: &SourceEntity, blocker: PlayerId) -> bool {
        match attacker.kind {
            Kind::Ravager => {
                let roll = self.rng.random::<f64>();
                self.ravager_blocked(attacker.entity, blocker, roll);
                true
            }
            Kind::Hoglin | Kind::Zoglin => {
                let adult = self
                    .entities
                    .store
                    .get(attacker.entity)
                    .is_some_and(|entity| !entity.is_baby());
                if adult {
                    self.hoglin_throw_target(attacker.entity, Target::Player(blocker));
                }
                true
            }
            _ => false,
        }
    }

    pub(crate) fn ravager_blocked(&mut self, ravager: EntityId, blocker: PlayerId, roll: f64) {
        let Some(entity) = self.entities.store.get(ravager) else {
            return;
        };
        let origin = entity.base.position;
        let roaring = matches!(
            entity.living().and_then(|state| state.mob.as_ref()).map(|mob| mob.species),
            Some(Species::Ravager(state)) if state.roar_tick != 0
        );
        if roaring {
            return;
        }
        let Some(target) = self.players.get(&blocker).map(|player| player.position) else {
            return;
        };
        let push = if roll < ravager::STUN_CHANCE {
            self.stun_ravager(ravager);
            let (dx, dz) = collision_push(target, origin).unwrap_or((0.0, 0.0));
            Vec3::new(-dx, 0.0, -dz)
        } else {
            ravager::strong_knockback(origin, target)
        };
        if let Some(player) = self.players.get_mut(&blocker) {
            player.vitals.velocity = player.vitals.velocity + push;
            player.vitals.sync_velocity = true;
        }
    }

    fn stun_ravager(&mut self, id: EntityId) {
        if let Some(Species::Ravager(state)) = self
            .entities
            .store
            .get_mut(id)
            .and_then(Entity::living_mut)
            .and_then(|state| state.mob.as_mut())
            .map(|mob| &mut mob.species)
        {
            state.stunned_tick = ravager::STUN_TICKS;
        }
        self.entity_sound(id, ravager::STUNNED_SOUND, 1.0, 1.0);
        self.push(
            Audience::Trackers(id),
            ClientEvent::EntityStatus {
                entity: id,
                status: EntityStatus::Event(ravager::STUN_EVENT),
            },
        );
    }

    fn disable_shield(
        &mut self,
        id: PlayerId,
        shield: &ItemStack,
        blocking: &BlocksAttacks,
        ticks: i32,
    ) {
        if let Some(group) = stack_components::cooldown_group(shield) {
            self.start_group_cooldown(id, group, ticks);
        }
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        player.using_item = None;
        let (entity, position) = (player.entity_id, player.position);
        if let Some(sound) = &blocking.disabled_sound {
            self.play_named_sound(None, position, sound, SoundSource::Players, 0.8, 0.8);
        }
        self.shield_event(id, entity, BREAK_EVENT);
    }

    fn shield_event(&mut self, id: PlayerId, entity: rspigot_domain::EntityId, status: i8) {
        let event = ClientEvent::EntityStatus {
            entity,
            status: EntityStatus::Event(status),
        };
        self.push(Audience::One(id), event.clone());
        self.push(Audience::Trackers(entity), event);
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU8;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use rspigot_domain::EntityId;
    use rspigot_domain::damage::DamageType;
    use rspigot_domain::entity::reward::damage_value;
    use rspigot_domain::item::HOTBAR_START;
    use rspigot_domain::player::{ClientSettings, GameProfile};
    use rspigot_domain::text::Component;
    use rspigot_domain::world::Difficulty;
    use rspigot_entities::EntityKind as Kind;
    use rspigot_items::ItemKind;

    use super::*;
    use crate::config::{GameConfig, LevelData};
    use crate::events::{ClientEvent, EntityStatus, Inbound};
    use crate::health::SourceEntity;
    use crate::status::StatusBoard;
    use crate::world_state::tests::Quiet;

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
        server.world.difficulty = Difficulty::Normal;
        let player = server.players.get_mut(&id).unwrap();
        player.position = Vec3::new(0.5, 64.0, 0.5);
        player.rotation.yaw = 0.0;
        player.vitals.damage_cooldown = 0;
        player.vitals.load_timeout = 0;
        (server, id, link)
    }

    fn shield_stack() -> ItemStack {
        ItemStack::new(ItemKind::Shield.id(), NonZeroU8::MIN)
    }

    fn give_shield(server: &mut Server<Record>, id: PlayerId) {
        let player = server.players.get_mut(&id).unwrap();
        let slot = HOTBAR_START + usize::from(player.inventory.selected_hotbar);
        player.inventory.set(slot, Some(shield_stack()));
    }

    fn raise(server: &mut Server<Record>, id: PlayerId, ticks: usize) {
        give_shield(server, id);
        server.start_using_item(id, Hand::Main);
        for _ in 0..ticks {
            server.tick();
        }
        let player = server.players.get_mut(&id).unwrap();
        player.vitals.damage_cooldown = 0;
        player.position = Vec3::new(0.5, 64.0, 0.5);
    }

    fn mob_source(kind: Kind, kind_damage: DamageType, at: Vec3) -> DamageSource {
        DamageSource::by(
            kind_damage,
            SourceEntity {
                entity: EntityId(900),
                player: None,
                kind,
                creative: false,
                name: Component::text("Zombie"),
                position: at,
            },
        )
    }

    fn zombie(z: f64) -> DamageSource {
        mob_source(Kind::Zombie, DamageType::MobAttack, Vec3::new(0.5, 64.0, z))
    }

    fn shield_damage(server: &Server<Record>, id: PlayerId) -> i32 {
        let player = server.players.get(&id).unwrap();
        let slot = HOTBAR_START + usize::from(player.inventory.selected_hotbar);
        player.inventory.get(slot).map_or(-1, damage_value)
    }

    fn events(link: &Record) -> Vec<ClientEvent> {
        link.0.lock().unwrap().clone()
    }

    #[test]
    fn a_raised_shield_blocks_a_melee_hit_from_the_front() {
        let (mut server, id, link) = arrive();
        raise(&mut server, id, 5);
        let before = server.player_health(id).unwrap();
        assert!(!server.hurt(id, &zombie(2.5), 4.0));
        assert_eq!(server.player_health(id), Some(before));
        server.deliver();
        let log = events(&link);
        assert!(log.iter().any(|e| matches!(
            e,
            ClientEvent::Sound { sound, .. } if *sound == "minecraft:item.shield.block"
        )));
        assert!(log.iter().any(|e| matches!(
            e,
            ClientEvent::EntityStatus {
                status: EntityStatus::Event(29),
                ..
            }
        )));
    }

    #[test]
    fn the_same_hit_from_behind_hurts() {
        let (mut server, id, _) = arrive();
        raise(&mut server, id, 5);
        assert!(server.hurt(id, &zombie(-1.5), 4.0));
        assert_eq!(server.player_health(id), Some(16.0));
    }

    #[test]
    fn a_shield_raised_for_fewer_than_five_ticks_does_not_block() {
        let (mut server, id, _) = arrive();
        raise(&mut server, id, 4);
        assert!(server.hurt(id, &zombie(2.5), 4.0));
        assert_eq!(server.player_health(id), Some(16.0));
    }

    #[test]
    fn a_lowered_shield_does_not_block() {
        let (mut server, id, _) = arrive();
        give_shield(&mut server, id);
        for _ in 0..8 {
            server.tick();
        }
        assert!(server.hurt(id, &zombie(2.5), 4.0));
    }

    #[test]
    fn fall_and_drowning_bypass_the_shield() {
        let (mut server, id, _) = arrive();
        raise(&mut server, id, 5);
        assert!(server.hurt(id, &DamageSource::new(DamageType::Fall), 2.0));
        assert_eq!(server.player_health(id), Some(18.0));
        server.players.get_mut(&id).unwrap().vitals.damage_cooldown = 0;
        assert!(server.hurt(id, &DamageSource::new(DamageType::Drown), 2.0));
        assert_eq!(server.player_health(id), Some(16.0));
    }

    #[test]
    fn an_axe_hit_disables_the_shield_for_a_hundred_ticks() {
        let (mut server, id, link) = arrive();
        raise(&mut server, id, 5);
        let bob = PlayerId::offline("Bob");
        server.handle(Inbound::Join {
            profile: GameProfile {
                id: bob,
                name: "Bob".to_owned(),
                properties: Vec::new(),
            },
            settings: ClientSettings::default(),
            link: Record::default(),
            address: [127, 0, 0, 1].into(),
            session: 2,
        });
        server.deliver();
        let player = server.players.get_mut(&bob).unwrap();
        player.position = Vec3::new(0.5, 64.0, 2.5);
        player.vitals.load_timeout = 0;
        let slot = HOTBAR_START + usize::from(player.inventory.selected_hotbar);
        player.inventory.set(
            slot,
            Some(ItemStack::new(ItemKind::IronAxe.id(), NonZeroU8::MIN)),
        );
        let source = DamageSource::by(DamageType::PlayerAttack, server.source_of(bob).unwrap());
        assert!(!server.hurt(id, &source, 5.0));
        assert!(server.is_on_cooldown(id, ItemKind::Shield.id()));
        assert!(server.players.get(&id).unwrap().using_item.is_none());
        server.deliver();
        let log = events(&link);
        assert!(log.iter().any(|e| matches!(
            e,
            ClientEvent::Cooldown { group, ticks: 100 } if group == "minecraft:shield"
        )));
        assert!(log.iter().any(|e| matches!(
            e,
            ClientEvent::Sound { sound, .. } if *sound == "minecraft:item.shield.break"
        )));
        assert!(log.iter().any(|e| matches!(
            e,
            ClientEvent::EntityStatus {
                status: EntityStatus::Event(30),
                ..
            }
        )));
        for _ in 0..99 {
            server.tick();
        }
        assert!(server.is_on_cooldown(id, ItemKind::Shield.id()));
        server.tick();
        assert!(!server.is_on_cooldown(id, ItemKind::Shield.id()));
    }

    #[test]
    fn a_disabled_shield_cannot_be_raised() {
        let (mut server, id, _) = arrive();
        give_shield(&mut server, id);
        server.start_cooldown(id, ItemKind::Shield.id(), 100);
        assert!(server.held_on_cooldown(id, Hand::Main));
    }

    #[test]
    fn six_blocked_damage_costs_seven_durability() {
        let (mut server, id, _) = arrive();
        raise(&mut server, id, 5);
        assert!(!server.hurt(id, &zombie(2.5), 6.0));
        assert_eq!(shield_damage(&server, id), 7);
    }

    #[test]
    fn blocked_damage_under_three_costs_nothing() {
        let (mut server, id, _) = arrive();
        raise(&mut server, id, 5);
        assert!(!server.hurt(id, &zombie(2.5), 2.5));
        assert_eq!(shield_damage(&server, id), 0);
    }

    #[test]
    fn an_arrow_from_the_front_is_blocked() {
        let (mut server, id, _) = arrive();
        raise(&mut server, id, 5);
        let mut source = mob_source(Kind::Arrow, DamageType::Arrow, Vec3::new(0.5, 65.0, 2.0));
        source.causing = None;
        assert!(!server.hurt(id, &source, 4.0));
        assert_eq!(server.player_health(id), Some(20.0));
    }

    #[test]
    fn an_off_hand_shield_blocks_too() {
        let (mut server, id, _) = arrive();
        let player = server.players.get_mut(&id).unwrap();
        player
            .inventory
            .set(rspigot_domain::item::OFFHAND_SLOT, Some(shield_stack()));
        server.start_using_item(id, Hand::Off);
        for _ in 0..5 {
            server.tick();
        }
        server.players.get_mut(&id).unwrap().position = Vec3::new(0.5, 64.0, 0.5);
        assert!(!server.hurt(id, &zombie(2.5), 4.0));
    }

    fn blocker(seconds: f32, base: f32, factor: f32) -> ItemStack {
        use rspigot_nbt::Compound;
        let mut stack = ItemStack::new(ItemKind::Stick.id(), NonZeroU8::MIN);
        stack.components.insert(
            "minecraft:blocks_attacks",
            Compound::new().with("block_delay_seconds", seconds).with(
                "item_damage",
                Compound::new()
                    .with("threshold", 1.0f32)
                    .with("base", base)
                    .with("factor", factor),
            ),
        );
        stack
    }

    fn hold(server: &mut Server<Record>, id: PlayerId, stack: ItemStack) {
        let player = server.players.get_mut(&id).unwrap();
        let slot = HOTBAR_START + usize::from(player.inventory.selected_hotbar);
        player.inventory.set(slot, Some(stack));
        server.start_using_item(id, Hand::Main);
    }

    #[test]
    fn a_blocks_attacks_component_makes_any_item_a_shield_with_its_own_delay() {
        let (mut server, id, _) = arrive();
        hold(&mut server, id, blocker(0.5, 1.0, 1.0));
        for _ in 0..5 {
            server.tick();
        }
        server.players.get_mut(&id).unwrap().vitals.damage_cooldown = 0;
        server.players.get_mut(&id).unwrap().position = Vec3::new(0.5, 64.0, 0.5);
        assert!(server.hurt(id, &zombie(2.5), 4.0));
        for _ in 0..6 {
            server.tick();
        }
        let player = server.players.get_mut(&id).unwrap();
        player.vitals.damage_cooldown = 0;
        player.position = Vec3::new(0.5, 64.0, 0.5);
        let before = server.player_health(id).unwrap();
        assert!(!server.hurt(id, &zombie(2.5), 4.0));
        assert_eq!(server.player_health(id), Some(before));
    }

    #[test]
    fn the_item_damage_of_blocks_attacks_is_base_plus_factor_times_damage() {
        let (mut server, id, _) = arrive();
        hold(&mut server, id, blocker(0.0, 2.0, 0.0));
        for _ in 0..2 {
            server.tick();
        }
        let player = server.players.get_mut(&id).unwrap();
        player.vitals.damage_cooldown = 0;
        player.position = Vec3::new(0.5, 64.0, 0.5);
        let mut stack = blocker(0.0, 2.0, 0.0);
        stack.components.insert("minecraft:max_damage", 100);
        let slot = HOTBAR_START + usize::from(player.inventory.selected_hotbar);
        player.inventory.set(slot, Some(stack));
        assert!(!server.hurt(id, &zombie(2.5), 6.0));
        assert_eq!(shield_damage(&server, id), 2);
    }

    #[test]
    fn a_weapon_component_sets_how_long_a_blocked_shield_is_disabled() {
        let (mut server, id, _) = arrive();
        raise(&mut server, id, 5);
        let bob = PlayerId::offline("Bob");
        server.handle(Inbound::Join {
            profile: GameProfile {
                id: bob,
                name: "Bob".to_owned(),
                properties: Vec::new(),
            },
            settings: ClientSettings::default(),
            link: Record::default(),
            address: [127, 0, 0, 1].into(),
            session: 2,
        });
        server.deliver();
        let player = server.players.get_mut(&bob).unwrap();
        player.position = Vec3::new(0.5, 64.0, 2.5);
        player.vitals.load_timeout = 0;
        let slot = HOTBAR_START + usize::from(player.inventory.selected_hotbar);
        let mut club = ItemStack::new(ItemKind::Stick.id(), NonZeroU8::MIN);
        club.components.insert(
            "minecraft:weapon",
            rspigot_nbt::Compound::new().with("disable_blocking_for_seconds", 2.0f32),
        );
        player.inventory.set(slot, Some(club));
        let source = DamageSource::by(DamageType::PlayerAttack, server.source_of(bob).unwrap());
        assert!(!server.hurt(id, &source, 5.0));
        for _ in 0..39 {
            server.tick();
        }
        assert!(server.is_on_cooldown(id, ItemKind::Shield.id()));
        server.tick();
        server.tick();
        assert!(!server.is_on_cooldown(id, ItemKind::Shield.id()));
    }

    fn place_mob(server: &mut Server<Record>, kind: Kind, at: Vec3) -> EntityId {
        let mut base = server.new_entity_base(kind);
        base.position = at;
        server
            .place_entity(crate::mob_actions::new_mob(base))
            .expect("the mob is placed")
    }

    fn attack_of(entity: EntityId, kind: Kind, at: Vec3) -> DamageSource {
        mob_source_of(entity, kind, DamageType::MobAttack, at)
    }

    fn mob_source_of(entity: EntityId, kind: Kind, damage: DamageType, at: Vec3) -> DamageSource {
        DamageSource::by(
            damage,
            SourceEntity {
                entity,
                player: None,
                kind,
                creative: false,
                name: Component::text("Mob"),
                position: at,
            },
        )
    }

    fn ravager_state(server: &Server<Record>, id: EntityId) -> ravager::RavagerState {
        match server
            .entities
            .store
            .get(id)
            .and_then(Entity::living)
            .and_then(|state| state.mob.as_ref())
            .map(|mob| mob.species)
        {
            Some(Species::Ravager(state)) => state,
            other => panic!("not a ravager: {other:?}"),
        }
    }

    fn velocity_of(server: &Server<Record>, id: PlayerId) -> Vec3 {
        server.players.get(&id).unwrap().vitals.velocity
    }

    fn blocked_by(server: &mut Server<Record>, id: PlayerId, kind: Kind, at: Vec3) -> EntityId {
        raise(server, id, 5);
        let attacker = place_mob(server, kind, at);
        let before = server.player_health(id).unwrap();
        assert!(!server.hurt(id, &attack_of(attacker, kind, at), 6.0));
        assert_eq!(server.player_health(id), Some(before));
        attacker
    }

    #[test]
    fn a_ravager_blocked_with_probability_below_one_half_is_stunned_for_forty_ticks() {
        let (mut server, id, link) = arrive();
        raise(&mut server, id, 5);
        let at = Vec3::new(0.5, 64.0, 2.5);
        let ravager = place_mob(&mut server, Kind::Ravager, at);
        server.tick();
        server.ravager_blocked(ravager, id, 0.49);
        assert_eq!(ravager_state(&server, ravager).stunned_tick, 40);
        server.deliver();
        let log = events(&link);
        assert!(log.iter().any(|e| matches!(
            e,
            ClientEvent::Sound { sound, .. } if *sound == "minecraft:entity.ravager.stunned"
        )));
        assert!(log.iter().any(|e| matches!(
            e,
            ClientEvent::EntityStatus { entity, status: EntityStatus::Event(39) } if *entity == ravager
        )));
    }

    #[test]
    fn a_stunned_ravager_only_nudges_the_blocker_by_the_collision_push() {
        let (mut server, id, _) = arrive();
        let ravager = place_mob(&mut server, Kind::Ravager, Vec3::new(0.5, 64.0, 2.5));
        server.players.get_mut(&id).unwrap().vitals.velocity = Vec3::ZERO;
        server.ravager_blocked(ravager, id, 0.0);
        let push = velocity_of(&server, id);
        assert!(push.x.abs() < 1.0e-9 && push.y == 0.0, "{push:?}");
        assert!(
            (push.z + 0.050_000_000_745_058_06).abs() < 1.0e-9,
            "{push:?}"
        );
    }

    #[test]
    fn a_ravager_roll_of_one_half_or_more_throws_the_blocker_with_the_strong_knockback() {
        let (mut server, id, _) = arrive();
        let ravager = place_mob(&mut server, Kind::Ravager, Vec3::new(0.5, 64.0, 2.5));
        server.players.get_mut(&id).unwrap().vitals.velocity = Vec3::ZERO;
        server.ravager_blocked(ravager, id, 0.5);
        let push = velocity_of(&server, id);
        assert!(push.x.abs() < 1.0e-9, "{push:?}");
        assert!((push.y - 0.2).abs() < 1.0e-9, "{push:?}");
        assert!((push.z + 2.0).abs() < 1.0e-9, "{push:?}");
        assert_eq!(ravager_state(&server, ravager).stunned_tick, 0);
        assert!(server.players.get(&id).unwrap().vitals.sync_velocity);
    }

    #[test]
    fn a_roaring_ravager_ignores_the_block() {
        let (mut server, id, _) = arrive();
        let ravager = place_mob(&mut server, Kind::Ravager, Vec3::new(0.5, 64.0, 2.5));
        if let Some(Species::Ravager(state)) = server
            .entities
            .store
            .get_mut(ravager)
            .and_then(Entity::living_mut)
            .and_then(|state| state.mob.as_mut())
            .map(|mob| &mut mob.species)
        {
            state.roar_tick = 10;
        }
        server.players.get_mut(&id).unwrap().vitals.velocity = Vec3::ZERO;
        server.ravager_blocked(ravager, id, 0.0);
        assert_eq!(velocity_of(&server, id), Vec3::ZERO);
        assert_eq!(ravager_state(&server, ravager).stunned_tick, 0);
    }

    #[test]
    fn a_blocked_ravager_does_not_take_the_generic_shield_knockback() {
        let (mut server, id, _) = arrive();
        let at = Vec3::new(0.5, 64.0, 2.5);
        let ravager = blocked_by(&mut server, id, Kind::Ravager, at);
        assert_eq!(
            server.entities.store.get(ravager).unwrap().base.velocity,
            Vec3::ZERO
        );
    }

    #[test]
    fn a_blocked_adult_hoglin_throws_the_player_away_with_its_attack_knockback() {
        let (mut server, id, _) = arrive();
        server.players.get_mut(&id).unwrap().vitals.velocity = Vec3::ZERO;
        let at = Vec3::new(0.5, 64.0, 2.5);
        let hoglin = blocked_by(&mut server, id, Kind::Hoglin, at);
        let push = velocity_of(&server, id);
        let horizontal = push.x.hypot(push.z);
        assert!((0.2..=0.7).contains(&horizontal), "{push:?}");
        assert!(push.y >= 0.0 && push.y <= 0.5, "{push:?}");
        assert!(server.players.get(&id).unwrap().vitals.sync_velocity);
        assert_eq!(
            server.entities.store.get(hoglin).unwrap().base.velocity,
            Vec3::ZERO
        );
    }

    #[test]
    fn a_blocked_baby_hoglin_throws_nobody() {
        let (mut server, id, _) = arrive();
        raise(&mut server, id, 5);
        server.players.get_mut(&id).unwrap().vitals.velocity = Vec3::ZERO;
        let at = Vec3::new(0.5, 64.0, 2.5);
        let mut base = server.new_entity_base(Kind::Hoglin);
        base.position = at;
        let mut baby = crate::mob_actions::new_mob(base);
        if let Some(ageable) = baby
            .living_mut()
            .and_then(|state| state.mob.as_mut())
            .and_then(|mob| mob.ageable.as_mut())
        {
            ageable.age = -24_000;
        }
        let hoglin = server.place_entity(baby).unwrap();
        assert!(!server.hurt(id, &attack_of(hoglin, Kind::Hoglin, at), 6.0));
        assert_eq!(velocity_of(&server, id), Vec3::ZERO);
    }

    #[test]
    fn a_zombie_blocked_still_takes_the_generic_shield_knockback() {
        let (mut server, id, _) = arrive();
        let at = Vec3::new(0.5, 64.0, 2.5);
        let zombie = blocked_by(&mut server, id, Kind::Zombie, at);
        assert_ne!(
            server.entities.store.get(zombie).unwrap().base.velocity,
            Vec3::ZERO
        );
        assert_eq!(velocity_of(&server, id), Vec3::ZERO);
    }

    #[test]
    fn the_collision_push_follows_the_vanilla_entity_push_formula() {
        let (dx, dz) = collision_push(Vec3::new(0.0, 0.0, 0.0), Vec3::new(0.0, 0.0, 4.0)).unwrap();
        assert!(dx.abs() < 1.0e-12);
        assert!((dz - 4.0 / 2.0 * 0.5 * 0.050_000_000_745_058_06).abs() < 1.0e-12);
        assert!(collision_push(Vec3::ZERO, Vec3::new(0.005, 0.0, 0.005)).is_none());
        let (_, far) = collision_push(Vec3::ZERO, Vec3::new(0.0, 0.0, 1.0)).unwrap();
        assert!((far - 0.050_000_000_745_058_06).abs() < 1.0e-12);
    }

    fn reducing(reductions: Vec<rspigot_nbt::Compound>, extra: &[(&str, f32)]) -> ItemStack {
        use rspigot_nbt::{Compound, Tag};
        let mut component = Compound::new().with(
            "damage_reductions",
            Tag::List(reductions.into_iter().map(Tag::Compound).collect()),
        );
        for (key, value) in extra {
            component.insert(*key, *value);
        }
        let mut stack = ItemStack::new(ItemKind::Stick.id(), NonZeroU8::MIN);
        stack
            .components
            .insert("minecraft:blocks_attacks", component);
        stack.components.insert("minecraft:max_damage", 100);
        stack
    }

    fn reduction(angle: f32, factor: f32) -> rspigot_nbt::Compound {
        rspigot_nbt::Compound::new()
            .with("horizontal_blocking_angle", angle)
            .with("base", 0.0f32)
            .with("factor", factor)
    }

    fn ready(server: &mut Server<Record>, id: PlayerId, stack: ItemStack, ticks: usize) {
        hold(server, id, stack);
        for _ in 0..ticks {
            server.tick();
        }
        let player = server.players.get_mut(&id).unwrap();
        player.vitals.damage_cooldown = 0;
        player.position = Vec3::new(0.5, 64.0, 0.5);
    }

    #[test]
    fn a_reduction_with_a_factor_of_one_half_lets_half_the_damage_through() {
        let (mut server, id, _) = arrive();
        ready(
            &mut server,
            id,
            reducing(vec![reduction(90.0, 0.5)], &[]),
            2,
        );
        server.hurt(id, &zombie(2.5), 4.0);
        assert_eq!(server.player_health(id), Some(18.0));
    }

    #[test]
    fn a_reduction_with_a_wide_angle_blocks_a_hit_from_behind() {
        let (mut server, id, _) = arrive();
        ready(
            &mut server,
            id,
            reducing(vec![reduction(180.0, 1.0)], &[]),
            2,
        );
        let before = server.player_health(id).unwrap();
        server.hurt(id, &zombie(-1.5), 4.0);
        assert_eq!(server.player_health(id), Some(before));
    }

    #[test]
    fn a_reduction_with_a_narrow_angle_lets_a_hit_from_the_side_through() {
        let (mut server, id, _) = arrive();
        ready(
            &mut server,
            id,
            reducing(vec![reduction(30.0, 1.0)], &[]),
            2,
        );
        let side = mob_source(
            Kind::Zombie,
            DamageType::MobAttack,
            Vec3::new(2.5, 64.0, 0.5),
        );
        server.hurt(id, &side, 4.0);
        assert_eq!(server.player_health(id), Some(16.0));
    }

    #[test]
    fn a_reduction_limited_to_projectiles_ignores_a_melee_hit() {
        let (mut server, id, _) = arrive();
        let only_projectiles = reduction(90.0, 1.0).with("type", "#minecraft:is_projectile");
        ready(&mut server, id, reducing(vec![only_projectiles], &[]), 2);
        server.hurt(id, &zombie(2.5), 4.0);
        assert_eq!(server.player_health(id), Some(16.0));
        server.players.get_mut(&id).unwrap().vitals.damage_cooldown = 0;
        let mut arrow = mob_source(Kind::Arrow, DamageType::Arrow, Vec3::new(0.5, 65.0, 2.0));
        arrow.causing = None;
        server.hurt(id, &arrow, 4.0);
        assert_eq!(server.player_health(id), Some(16.0));
    }

    #[test]
    fn the_item_damage_follows_the_blocked_part_of_the_hit() {
        let (mut server, id, _) = arrive();
        let component = rspigot_nbt::Compound::new()
            .with("threshold", 3.0f32)
            .with("base", 0.0f32)
            .with("factor", 1.0f32);
        let mut stack = reducing(vec![reduction(90.0, 0.5)], &[]);
        if let Some(blocks) = stack
            .components
            .get_mut("minecraft:blocks_attacks")
            .and_then(rspigot_nbt::Tag::as_compound_mut)
        {
            blocks.insert("item_damage", component);
        }
        ready(&mut server, id, stack, 2);
        server.hurt(id, &zombie(2.5), 5.0);
        assert_eq!(shield_damage(&server, id), 0);
        server.players.get_mut(&id).unwrap().vitals.damage_cooldown = 0;
        server.hurt(id, &zombie(2.5), 8.0);
        assert_eq!(shield_damage(&server, id), 4);
    }

    #[test]
    fn the_block_delay_is_rounded_to_the_nearest_tick() {
        let (mut server, id, _) = arrive();
        hold(
            &mut server,
            id,
            reducing(
                vec![reduction(90.0, 1.0)],
                &[("block_delay_seconds", 0.125)],
            ),
        );
        for _ in 0..2 {
            server.tick();
        }
        let player = server.players.get_mut(&id).unwrap();
        player.vitals.damage_cooldown = 0;
        player.position = Vec3::new(0.5, 64.0, 0.5);
        assert!(server.hurt(id, &zombie(2.5), 4.0));
        server.tick();
        let player = server.players.get_mut(&id).unwrap();
        player.vitals.damage_cooldown = 0;
        player.position = Vec3::new(0.5, 64.0, 0.5);
        let before = server.player_health(id).unwrap();
        server.hurt(id, &zombie(2.5), 4.0);
        assert_eq!(server.player_health(id), Some(before));
    }

    #[test]
    fn the_disable_cooldown_scale_shortens_the_cooldown_an_axe_causes() {
        let (mut server, id, _) = arrive();
        let mut scaled = ItemStack::new(ItemKind::Shield.id(), NonZeroU8::MIN);
        scaled.components.insert(
            "minecraft:blocks_attacks",
            rspigot_nbt::Compound::new().with("disable_cooldown_scale", 0.5f32),
        );
        ready(&mut server, id, scaled, 2);
        let bob = PlayerId::offline("Bob");
        server.handle(Inbound::Join {
            profile: GameProfile {
                id: bob,
                name: "Bob".to_owned(),
                properties: Vec::new(),
            },
            settings: ClientSettings::default(),
            link: Record::default(),
            address: [127, 0, 0, 1].into(),
            session: 2,
        });
        server.deliver();
        let player = server.players.get_mut(&bob).unwrap();
        player.position = Vec3::new(0.5, 64.0, 2.5);
        player.vitals.load_timeout = 0;
        let slot = HOTBAR_START + usize::from(player.inventory.selected_hotbar);
        player.inventory.set(
            slot,
            Some(ItemStack::new(ItemKind::IronAxe.id(), NonZeroU8::MIN)),
        );
        let source = DamageSource::by(DamageType::PlayerAttack, server.source_of(bob).unwrap());
        server.hurt(id, &source, 5.0);
        server.deliver();
        for _ in 0..49 {
            server.tick();
        }
        assert!(server.is_on_cooldown(id, ItemKind::Shield.id()));
        server.tick();
        assert!(!server.is_on_cooldown(id, ItemKind::Shield.id()));
    }
}
