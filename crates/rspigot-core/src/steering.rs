use rspigot_domain::entity::reward::{damage_value, set_damage_value};
use rspigot_domain::entity::species::{Species, strider};
use rspigot_domain::entity::{Entity, EntityBase, EntityState};
use rspigot_domain::item::ItemStack;
use rspigot_domain::movement::{Checks, rejects_boxes};
use rspigot_domain::player::PlayerId;
use rspigot_domain::text::Component;
use rspigot_domain::{EntityId, Rotation, Vec3};
use rspigot_entities::EntityKind as Kind;
use rspigot_items::{EquipmentSlot, ItemKind};

use crate::bow::hand_slot;
use crate::events::{ClientEvent, Hand};
use crate::plugins::EventPayload;
use crate::plugins::events::VehicleMove;
use crate::ports::ClientLink;
use crate::server::{Audience, Server};

const MAX_VEHICLE_STEP_SQUARED: f64 = 100.0;
const VEHICLE_STEP: f32 = 1.0;
const RIDDEN_PITCH_SCALE: f32 = 0.5;

const STRIDER_STICK_DAMAGE: i32 = 1;
const PIG_STICK_DAMAGE: i32 = 7;

fn steering_item(kind: Kind) -> Option<ItemKind> {
    match kind {
        Kind::Strider => Some(ItemKind::WarpedFungusOnAStick),
        Kind::Pig => Some(ItemKind::CarrotOnAStick),
        _ => None,
    }
}

fn stick_damage(kind: Kind) -> i32 {
    match kind {
        Kind::Pig => PIG_STICK_DAMAGE,
        _ => STRIDER_STICK_DAMAGE,
    }
}

fn item_steering(entity: &mut Entity) -> Option<(&mut EntityBase, &mut strider::StriderState)> {
    let EntityState::Living(state) = &mut entity.state else {
        return None;
    };
    let mob = state.mob.as_mut()?;
    match &mut mob.species {
        Species::Strider(steering) => Some((&mut entity.base, steering)),
        Species::Pig => Some((&mut entity.base, &mut mob.steering)),
        _ => None,
    }
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn controlling_player(&self, vehicle: EntityId) -> Option<PlayerId> {
        let entity = self.entities.store.get(vehicle)?;
        self.controlling_player_of(entity)
    }

    pub(crate) fn controlling_player_of(&self, entity: &Entity) -> Option<PlayerId> {
        let vehicle = entity.base.id;
        if entity.base.kind.extends("AbstractHorse") {
            entity.living()?.equipment(EquipmentSlot::Saddle)?;
            let first = self.entities.rides.first_passenger(vehicle)?;
            return self.player_by_entity(first).map(|p| p.id);
        }
        if matches!(entity.state, EntityState::Boat(_)) {
            let first = self.entities.rides.first_passenger(vehicle)?;
            return self.player_by_entity(first).map(|p| p.id);
        }
        if entity.base.kind == Kind::HappyGhast {
            if !crate::kinds::happy_ghast::wears_harness(entity)
                || crate::kinds::happy_ghast::is_on_still_timeout(entity)
            {
                return None;
            }
            let first = self.entities.rides.first_passenger(vehicle)?;
            return self.player_by_entity(first).map(|p| p.id);
        }
        let item = steering_item(entity.base.kind)?;
        entity.living()?.equipment(EquipmentSlot::Saddle)?;
        let first = self.entities.rides.first_passenger(vehicle)?;
        let player = self.player_by_entity(first)?;
        let holds = [Hand::Main, Hand::Off].into_iter().any(|hand| {
            self.held(player.id, hand)
                .is_some_and(|stack| stack.item == item.id())
        });
        holds.then_some(player.id)
    }

    pub(crate) fn tick_ridden(&mut self, vehicle: EntityId) {
        let Some(player) = self.controlling_player(vehicle) else {
            return;
        };
        let Some(rotation) = self.players.get(&player).map(|p| p.rotation) else {
            return;
        };
        if self.kind_of(vehicle) == Some(Kind::HappyGhast) {
            self.happy_ghast_ridden_rotation(vehicle, rotation.yaw, rotation.pitch);
            return;
        }
        let Some(entity) = self.entities.store.get_mut(vehicle) else {
            return;
        };
        let base = &mut entity.base;
        base.set_rotation(rotation.yaw, rotation.pitch * RIDDEN_PITCH_SCALE);
        base.head_yaw = base.yaw;
        let yaw = base.yaw;
        if let Some((_, steering)) = item_steering(entity) {
            steering.tick_boost();
        }
        if let Some(living) = entity.living_mut() {
            living.body_yaw = yaw;
        }
    }

    pub(crate) fn use_steering_item(&mut self, id: PlayerId, hand: Hand) -> bool {
        let Some(rider) = self.players.get(&id).map(|player| player.entity_id) else {
            return false;
        };
        let Some(vehicle) = self.entities.rides.vehicle_of(rider) else {
            return false;
        };
        let held = self.held(id, hand).map(|stack| stack.item);
        let kind = self.kind_of(vehicle);
        let item = kind.and_then(steering_item);
        if item.map(ItemKind::id) != held || self.controlling_player(vehicle) != Some(id) {
            return false;
        }
        let mut random = self.mob_random(vehicle);
        let boosted = self
            .entities
            .store
            .get_mut(vehicle)
            .and_then(item_steering)
            .is_some_and(|(base, steering)| steering.boost(base, &mut random));
        self.store_mob_random(vehicle, random);
        if boosted {
            let cost = kind.map_or(STRIDER_STICK_DAMAGE, stick_damage);
            self.wear_stick(id, hand, cost);
        }
        boosted
    }

    fn wear_stick(&mut self, id: PlayerId, hand: Hand, cost: i32) {
        let before = self.held(id, hand);
        self.hurt_held(id, hand, cost);
        let Some(worn) = before else {
            return;
        };
        if self.held(id, hand).is_some() {
            return;
        }
        let mut rod = ItemStack::new(ItemKind::FishingRod.id(), worn.count);
        rod.components = worn.components.clone();
        set_damage_value(&mut rod, damage_value(&worn).saturating_add(cost));
        let Some(player) = self.players.get_mut(&id) else {
            return;
        };
        let slot = hand_slot(player, hand);
        player.inventory.set(slot, Some(rod));
        self.refresh_hands(id);
    }

    pub(crate) fn move_vehicle(
        &mut self,
        id: PlayerId,
        position: Vec3,
        rotation: Rotation,
        on_ground: bool,
    ) {
        let Some(rider) = self.players.get(&id).map(|p| p.entity_id) else {
            return;
        };
        let vehicle = self.entities.rides.root_vehicle(rider);
        if vehicle == rider || self.controlling_player(vehicle) != Some(id) {
            return;
        }
        if crate::player_movement::invalid_coordinates(position) {
            self.disconnect_player(
                id,
                Component::translatable(
                    "multiplayer.disconnect.invalid_vehicle_movement",
                    Vec::new(),
                ),
            );
            return;
        }
        let Some(entity) = self.entities.store.get(vehicle) else {
            return;
        };
        let base = &entity.base;
        let spirited = base.position.distance_squared(position) - base.velocity.length_sqr()
            > MAX_VEHICLE_STEP_SQUARED;
        let too_quick = self.config.rules.player_movement_check && spirited;
        let wrongly = rejects_boxes(
            &self.world.chunks,
            &base.bounding_box(),
            &base.bounding_box_at(position),
            VEHICLE_STEP,
            base.on_ground,
            Checks {
                moved_wrongly: true,
                collisions: true,
                descending: false,
            },
        );
        if too_quick || wrongly {
            tracing::warn!("{} (vehicle of {}) moved wrongly!", vehicle.0, id.0);
            let correction = ClientEvent::MoveVehicle {
                position: base.position,
                velocity: base.velocity,
                rotation: Rotation::new(base.yaw, base.pitch),
            };
            self.push(Audience::One(id), correction);
            self.clear_vehicle_floating(id);
            return;
        }
        let Some(entity) = self.entities.store.get_mut(vehicle) else {
            return;
        };
        let base = &mut entity.base;
        let from = (base.position, Rotation::new(base.yaw, base.pitch));
        let dy = position.y - base.position.y;
        base.old_position = base.position;
        base.velocity = position - base.position;
        base.position = position;
        base.set_rotation(rotation.yaw, rotation.pitch);
        base.on_ground = on_ground;
        base.fall_distance = 0.0;
        base.needs_sync = true;
        self.entities.store.reindex(vehicle);
        self.position_riders(vehicle);
        self.count_vehicle_movement(id, vehicle, position - from.0);
        self.note_vehicle_floating(id, vehicle, dy);
        self.vehicle_moved(vehicle, from, (position, rotation));
    }

    fn vehicle_moved(&mut self, vehicle: EntityId, from: (Vec3, Rotation), to: (Vec3, Rotation)) {
        if from == to {
            return;
        }
        let Some(view) = self.subject_view(vehicle) else {
            return;
        };
        let payload = EventPayload::VehicleMove(VehicleMove {
            from: self.location_of(from.0, from.1),
            to: self.location_of(to.0, to.1),
            vehicle: view,
        });
        self.notify_now(payload);
    }
}

#[cfg(test)]
mod tests {
    use std::num::NonZeroU8;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use rspigot_domain::entity::reward::{damage_value, set_damage_value};
    use rspigot_domain::entity::spawn::set_item_slot;
    use rspigot_domain::item::{HOTBAR_START, ItemStack};
    use rspigot_domain::player::{ClientSettings, GameProfile};

    use super::*;
    use crate::config::{GameConfig, LevelData};
    use crate::events::Inbound;
    use crate::mob_actions::new_mob;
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

    fn arrive() -> (Server<Record>, PlayerId) {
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
        server.handle(Inbound::Join {
            profile: GameProfile {
                id,
                name: "Alice".to_owned(),
                properties: Vec::new(),
            },
            settings: ClientSettings::default(),
            link: Record::default(),
            address: [127, 0, 0, 1].into(),
            session: 1,
        });
        server.deliver();
        server.players.get_mut(&id).unwrap().position = Vec3::new(0.5, 63.0, 0.5);
        (server, id)
    }

    fn give(server: &mut Server<Record>, id: PlayerId, stack: ItemStack) {
        let player = server.players.get_mut(&id).unwrap();
        let slot = HOTBAR_START + usize::from(player.inventory.selected_hotbar);
        player.inventory.set(slot, Some(stack));
    }

    fn stick(item: ItemKind) -> ItemStack {
        ItemStack::new(item.id(), NonZeroU8::MIN)
    }

    fn ride(server: &mut Server<Record>, id: PlayerId, kind: Kind, saddled: bool) -> EntityId {
        let mut base = server.new_entity_base(kind);
        base.position = Vec3::new(0.5, 63.0, 0.5);
        let mut mount = new_mob(base);
        if saddled && let Some(living) = mount.living_mut() {
            set_item_slot(
                living,
                EquipmentSlot::Saddle,
                Some(stack_of(ItemKind::Saddle)),
            );
        }
        let vehicle = server.place_entity(mount).expect("the mount is placed");
        let rider = server.players.get(&id).unwrap().entity_id;
        assert!(server.start_riding(rider, vehicle, true, false));
        vehicle
    }

    fn stack_of(item: ItemKind) -> ItemStack {
        ItemStack::new(item.id(), NonZeroU8::MIN)
    }

    fn boost_total(server: &Server<Record>, vehicle: EntityId) -> i32 {
        server
            .entities
            .store
            .get(vehicle)
            .unwrap()
            .base
            .data
            .int(strider::DATA_BOOST_TIME)
    }

    fn held_damage(server: &Server<Record>, id: PlayerId) -> i32 {
        server
            .held(id, Hand::Main)
            .map_or(-1, |stack| damage_value(&stack))
    }

    #[test]
    fn a_saddled_pig_boosts_for_the_vanilla_span_when_the_rider_uses_the_carrot_on_a_stick() {
        let (mut server, id) = arrive();
        let pig = ride(&mut server, id, Kind::Pig, true);
        give(&mut server, id, stick(ItemKind::CarrotOnAStick));
        assert_eq!(boost_total(&server, pig), 0);
        assert!(server.use_steering_item(id, Hand::Main));
        let total = boost_total(&server, pig);
        assert!((140..=980).contains(&total), "{total}");
    }

    #[test]
    fn the_carrot_on_a_stick_loses_seven_durability_per_boost() {
        let (mut server, id) = arrive();
        ride(&mut server, id, Kind::Pig, true);
        give(&mut server, id, stick(ItemKind::CarrotOnAStick));
        assert!(server.use_steering_item(id, Hand::Main));
        assert_eq!(held_damage(&server, id), 7);
    }

    #[test]
    fn the_warped_fungus_on_a_stick_still_loses_one_durability_per_boost_on_a_strider() {
        let (mut server, id) = arrive();
        ride(&mut server, id, Kind::Strider, true);
        give(&mut server, id, stick(ItemKind::WarpedFungusOnAStick));
        assert!(server.use_steering_item(id, Hand::Main));
        assert_eq!(held_damage(&server, id), 1);
    }

    #[test]
    fn a_pig_already_boosting_refuses_a_second_boost_and_the_stick_keeps_its_durability() {
        let (mut server, id) = arrive();
        ride(&mut server, id, Kind::Pig, true);
        give(&mut server, id, stick(ItemKind::CarrotOnAStick));
        assert!(server.use_steering_item(id, Hand::Main));
        assert!(!server.use_steering_item(id, Hand::Main));
        assert_eq!(held_damage(&server, id), 7);
    }

    #[test]
    fn a_pig_can_boost_again_once_the_boost_time_is_spent() {
        let (mut server, id) = arrive();
        let pig = ride(&mut server, id, Kind::Pig, true);
        give(&mut server, id, stick(ItemKind::CarrotOnAStick));
        assert!(server.use_steering_item(id, Hand::Main));
        let total = boost_total(&server, pig);
        for _ in 0..=total {
            server.tick_ridden(pig);
        }
        assert!(!server.use_steering_item(id, Hand::Main));
        server.tick_ridden(pig);
        assert!(server.use_steering_item(id, Hand::Main));
        assert_eq!(held_damage(&server, id), 14);
    }

    #[test]
    fn a_pig_without_a_saddle_ignores_the_carrot_on_a_stick() {
        let (mut server, id) = arrive();
        ride(&mut server, id, Kind::Pig, false);
        give(&mut server, id, stick(ItemKind::CarrotOnAStick));
        assert!(!server.use_steering_item(id, Hand::Main));
        assert_eq!(held_damage(&server, id), 0);
    }

    #[test]
    fn a_pig_ignores_the_warped_fungus_on_a_stick() {
        let (mut server, id) = arrive();
        ride(&mut server, id, Kind::Pig, true);
        give(&mut server, id, stick(ItemKind::WarpedFungusOnAStick));
        assert!(!server.use_steering_item(id, Hand::Main));
    }

    #[test]
    fn a_strider_ignores_the_carrot_on_a_stick() {
        let (mut server, id) = arrive();
        ride(&mut server, id, Kind::Strider, true);
        give(&mut server, id, stick(ItemKind::CarrotOnAStick));
        assert!(!server.use_steering_item(id, Hand::Main));
    }

    #[test]
    fn a_stick_that_breaks_turns_into_a_fishing_rod_with_the_worn_damage() {
        let (mut server, id) = arrive();
        ride(&mut server, id, Kind::Pig, true);
        let mut worn = stick(ItemKind::CarrotOnAStick);
        set_damage_value(&mut worn, 20);
        give(&mut server, id, worn);
        assert!(server.use_steering_item(id, Hand::Main));
        let held = server.held(id, Hand::Main).expect("a fishing rod");
        assert_eq!(held.item, ItemKind::FishingRod.id());
        assert_eq!(damage_value(&held), 27);
    }

    #[test]
    fn a_mount_with_a_rider_is_flagged_as_carrying_a_passenger_on_the_next_tick() {
        let (mut server, id) = arrive();
        let horse = ride(&mut server, id, Kind::Horse, true);
        let carrying = |server: &Server<Record>| {
            server
                .entities
                .store
                .get(horse)
                .and_then(|entity| entity.living())
                .is_some_and(|state| state.carries_passenger)
        };
        assert!(!carrying(&server));
        server.tick();
        assert!(carrying(&server));
        let rider = server.players.get(&id).unwrap().entity_id;
        server.entities.rides.detach(horse, rider);
        server.tick();
        assert!(!carrying(&server));
    }
}
