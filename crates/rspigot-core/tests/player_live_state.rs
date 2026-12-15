mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use rspigot_core::events::{ClientEvent, Direction, Hand, Inbound, MovementAction, PlayerInput};
use rspigot_core::plugins::events::PlayerTeleportCause;
use rspigot_core::plugins::{Answer, BlockOrder, InventoryOrder, ItemSpec, Order, Question};
use rspigot_core::ports::{PlayerStore, ProgressFile, StoreError};
use rspigot_domain::player::PlayerId;
use rspigot_domain::world::Difficulty;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BlockPos, EntityId, Identifier, Rotation, Vec3};
use rspigot_entities::EntityKind as Kind;
use rspigot_nbt::{Compound, Tag};

#[derive(Default)]
struct Files(Mutex<HashMap<PlayerId, Compound>>);

impl Files {
    fn put(&self, player: PlayerId, data: Compound) {
        self.0.lock().expect("lock").insert(player, data);
    }

    fn take(&self, player: PlayerId) -> Compound {
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(found) = self.0.lock().expect("lock").remove(&player) {
                return found;
            }
            assert!(Instant::now() < deadline, "the player was not saved");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl PlayerStore for Files {
    fn load_player(&self, player: PlayerId) -> Result<Option<Compound>, StoreError> {
        Ok(self.0.lock().expect("lock").get(&player).cloned())
    }

    fn save_player(&self, player: PlayerId, data: &Compound) -> Result<(), StoreError> {
        self.0.lock().expect("lock").insert(player, data.clone());
        Ok(())
    }

    fn load_progress(&self, _: PlayerId, _: ProgressFile) -> Result<Option<String>, StoreError> {
        Ok(None)
    }

    fn save_progress(&self, _: PlayerId, _: ProgressFile, _: &str) -> Result<(), StoreError> {
        Ok(())
    }
}

fn with_files(server: rspigot_core::server::Server<Link>, names: &[&str]) -> (Scene, Arc<Files>) {
    let files = Arc::new(Files::default());
    let server = server.with_player_store(Arc::clone(&files));
    let mut s = scene_on(server, names, Vec::new());
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    (s, files)
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn saved(s: &mut Scene, files: &Files, player: &Player) -> Compound {
    s.server.handle(leave_of(player));
    s.server.deliver();
    files.take(player.id)
}

fn come_back_seen(
    s: &mut Scene,
    files: &Files,
    data: Compound,
    name: &str,
) -> (Player, Vec<ClientEvent>) {
    files.put(PlayerId::offline(name), data);
    let player = arrive(&mut s.server, name);
    files.0.lock().expect("lock").remove(&player.id);
    let mut seen = player.link.take();
    for event in &seen {
        if let ClientEvent::Teleport { id, .. } = event {
            send_input(&mut s.server, &player, PlayerInput::TeleportConfirm(*id));
        }
    }
    send_input(&mut s.server, &player, PlayerInput::Loaded);
    let home = BlockPos::new(1, 64, 1).chunk();
    for _ in 0..40 {
        s.tick(1);
        seen.extend(player.link.take());
        if seen
            .iter()
            .any(|event| matches!(event, ClientEvent::Chunk { chunk, .. } if chunk.pos() == home))
        {
            break;
        }
    }
    send_input(
        &mut s.server,
        &player,
        PlayerInput::Move {
            position: None,
            rotation: Some(Rotation::new(0.0, 0.0)),
            on_ground: false,
        },
    );
    s.tick(3);
    seen.extend(player.link.take());
    s.players[0] = player.clone();
    (player, seen)
}

fn come_back(s: &mut Scene, files: &Files, data: Compound, name: &str) -> Player {
    come_back_seen(s, files, data, name).0
}

fn only(s: &Scene, kind: Kind) -> EntityId {
    let found = s.server.entities_of(kind);
    assert_eq!(found.len(), 1, "one {kind:?}");
    found[0].id
}

fn passenger_lists(events: &[ClientEvent], vehicle: EntityId) -> Vec<Vec<EntityId>> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::Passengers {
                vehicle: seen,
                passengers,
            } if *seen == vehicle => Some(passengers.clone()),
            _ => None,
        })
        .collect()
}

fn elytra() -> ItemSpec {
    ItemSpec::of("minecraft:elytra", 1)
}

fn glide(s: &mut Scene, player: &Player) {
    s.act(Order::Inventory {
        player: player.id,
        order: InventoryOrder::Set {
            slot: 38,
            item: Some(elytra()),
        },
    });
    send_input(
        &mut s.server,
        player,
        PlayerInput::Move {
            position: Some(Vec3::new(0.5, 70.0, 0.5)),
            rotation: None,
            on_ground: false,
        },
    );
    s.tick(1);
    send_input(
        &mut s.server,
        player,
        PlayerInput::Movement(MovementAction::StartFallFlying),
    );
    s.tick(2);
}

#[test]
fn a_player_who_logs_out_gliding_logs_back_in_gliding() {
    let (mut s, files) = with_files(configured(|_| {}), &["Alice"]);
    let alice = s.players[0].clone();
    glide(&mut s, &alice);
    let data = saved(&mut s, &files, &alice);
    assert_eq!(data.get("FallFlying"), Some(&Tag::Byte(1)));
    let back = come_back(&mut s, &files, data, "Alice");
    s.tick(2);
    let again = saved(&mut s, &files, &back);
    assert_eq!(again.get("FallFlying"), Some(&Tag::Byte(1)));
}

#[test]
fn a_glide_saved_without_a_glider_ends_as_vanilla_validates_it() {
    let (mut s, files) = with_files(configured(|_| {}), &["Alice"]);
    let alice = s.players[0].clone();
    let mut data = saved(&mut s, &files, &alice);
    data.insert("FallFlying", true);
    data.insert("OnGround", false);
    let back = come_back(&mut s, &files, data, "Alice");
    s.tick(3);
    let again = saved(&mut s, &files, &back);
    assert_eq!(again.get("FallFlying"), Some(&Tag::Byte(0)));
}

#[test]
fn a_player_not_gliding_saves_fall_flying_false() {
    let (mut s, files) = with_files(configured(|_| {}), &["Alice"]);
    let alice = s.players[0].clone();
    let data = saved(&mut s, &files, &alice);
    assert_eq!(data.get("FallFlying"), Some(&Tag::Byte(0)));
}

fn boat_ride(s: &mut Scene) {
    console(s, "summon minecraft:oak_boat 0.5 64 0.5");
    s.tick(1);
    console(s, "ride Alice mount @e[type=minecraft:oak_boat]");
    s.tick(2);
}

fn attach_of(data: &Compound) -> Option<Vec<i32>> {
    data.get_compound("RootVehicle")?
        .get_int_array("Attach")
        .map(<[i32]>::to_vec)
}

fn uuid_ints(uuid: uuid::Uuid) -> Vec<i32> {
    let value = uuid.as_u128();
    vec![
        (value >> 96) as i32,
        (value >> 64) as i32,
        (value >> 32) as i32,
        value as i32,
    ]
}

#[test]
fn a_rider_who_logs_out_takes_the_boat_out_of_the_world_and_into_the_file() {
    let (mut s, files) = with_files(configured(|_| {}), &["Alice"]);
    let alice = s.players[0].clone();
    boat_ride(&mut s);
    let boat = s.server.entities_of(Kind::OakBoat)[0];
    let data = saved(&mut s, &files, &alice);
    let vehicle = data.get_compound("RootVehicle").expect("RootVehicle");
    assert_eq!(
        vehicle.get_int_array("Attach"),
        Some(&uuid_ints(boat.uuid)[..])
    );
    assert_eq!(
        vehicle
            .get_compound("Entity")
            .and_then(|entity| entity.get_str("id")),
        Some("minecraft:oak_boat")
    );
    assert!(s.server.entities_of(Kind::OakBoat).is_empty());
}

#[test]
fn a_rider_comes_back_mounted_on_the_same_boat() {
    let (mut s, files) = with_files(configured(|_| {}), &["Alice"]);
    let alice = s.players[0].clone();
    boat_ride(&mut s);
    let boat = s.server.entities_of(Kind::OakBoat)[0];
    let data = saved(&mut s, &files, &alice);
    let (back, seen) = come_back_seen(&mut s, &files, data, "Alice");
    let id = only(&s, Kind::OakBoat);
    assert_eq!(s.server.entities_of(Kind::OakBoat)[0].uuid, boat.uuid);
    let rider = s.server.player_entity_id(back.id).expect("online");
    let lists = passenger_lists(&seen, id);
    assert_eq!(lists.last(), Some(&vec![rider]), "{lists:?}");
    let again = saved(&mut s, &files, &back);
    assert_eq!(attach_of(&again), Some(uuid_ints(boat.uuid)));
}

#[test]
fn a_boat_shared_with_another_player_stays_in_the_world() {
    let (mut s, files) = with_files(configured(|_| {}), &["Alice", "Bob"]);
    let alice = s.players[0].clone();
    console(&mut s, "summon minecraft:oak_boat 0.5 64 0.5");
    s.tick(1);
    console(&mut s, "ride Alice mount @e[type=minecraft:oak_boat]");
    console(&mut s, "ride Bob mount @e[type=minecraft:oak_boat]");
    s.tick(2);
    let data = saved(&mut s, &files, &alice);
    assert!(data.get("RootVehicle").is_none());
    assert_eq!(s.server.entities_of(Kind::OakBoat).len(), 1);
}

#[test]
fn the_other_passengers_of_the_boat_leave_and_come_back_with_it() {
    let (mut s, files) = with_files(configured(|_| {}), &["Alice"]);
    let alice = s.players[0].clone();
    console(&mut s, "summon minecraft:oak_boat 0.5 64 0.5");
    console(&mut s, "summon minecraft:zombie 0.5 64 0.5 {NoAI:1b}");
    s.tick(1);
    console(
        &mut s,
        "ride @e[type=minecraft:zombie] mount @e[type=minecraft:oak_boat]",
    );
    console(&mut s, "ride Alice mount @e[type=minecraft:oak_boat]");
    s.tick(2);
    let data = saved(&mut s, &files, &alice);
    let entity = data
        .get_compound("RootVehicle")
        .and_then(|vehicle| vehicle.get_compound("Entity"))
        .expect("the boat is saved");
    assert_eq!(entity.get_list("Passengers").map(<[Tag]>::len), Some(1));
    assert!(s.server.entities_of(Kind::OakBoat).is_empty());
    assert!(s.server.entities_of(Kind::Zombie).is_empty());
    let (back, seen) = come_back_seen(&mut s, &files, data, "Alice");
    let boat = only(&s, Kind::OakBoat);
    let zombie = only(&s, Kind::Zombie);
    let rider = s.server.player_entity_id(back.id).expect("online");
    let seated = passenger_lists(&seen, boat).pop().expect("passengers");
    assert!(
        seated.contains(&rider) && seated.contains(&zombie),
        "{seated:?}"
    );
}

#[test]
fn a_vehicle_that_does_not_persist_leaves_with_the_player_but_is_not_saved() {
    let (mut s, files) = with_files(configured(|_| {}), &["Alice"]);
    let alice = s.players[0].clone();
    console(
        &mut s,
        "summon minecraft:oak_boat 0.5 64 0.5 {\"Bukkit.persist\":0b}",
    );
    s.tick(1);
    console(&mut s, "ride Alice mount @e[type=minecraft:oak_boat]");
    s.tick(2);
    let data = saved(&mut s, &files, &alice);
    assert!(data.get("RootVehicle").is_none());
    assert!(s.server.entities_of(Kind::OakBoat).is_empty());
}

#[test]
fn a_vehicle_that_cannot_be_reattached_is_discarded() {
    let (mut s, files) = with_files(configured(|_| {}), &["Alice"]);
    let alice = s.players[0].clone();
    boat_ride(&mut s);
    let mut data = saved(&mut s, &files, &alice);
    let vehicle = data
        .get_compound("RootVehicle")
        .expect("RootVehicle")
        .clone();
    data.insert(
        "RootVehicle",
        vehicle.with("Attach", Tag::IntArray(vec![1, 2, 3, 4])),
    );
    let back = come_back(&mut s, &files, data, "Alice");
    assert!(s.server.entities_of(Kind::OakBoat).is_empty());
    let again = saved(&mut s, &files, &back);
    assert!(again.get("RootVehicle").is_none());
}

#[test]
fn a_vehicle_whose_uuid_is_already_in_the_world_is_not_duplicated() {
    let (mut s, files) = with_files(configured(|_| {}), &["Alice"]);
    let alice = s.players[0].clone();
    boat_ride(&mut s);
    let boat = s.server.entities_of(Kind::OakBoat)[0];
    let data = saved(&mut s, &files, &alice);
    let ints = uuid_ints(boat.uuid);
    console(
        &mut s,
        &format!(
            "summon minecraft:oak_boat 20.5 64 0.5 {{UUID:[I;{},{},{},{}]}}",
            ints[0], ints[1], ints[2], ints[3]
        ),
    );
    s.tick(1);
    assert_eq!(s.server.entities_of(Kind::OakBoat).len(), 1);
    let back = come_back(&mut s, &files, data, "Alice");
    assert_eq!(s.server.entities_of(Kind::OakBoat).len(), 1);
    let again = saved(&mut s, &files, &back);
    assert!(again.get("RootVehicle").is_none());
}

#[test]
fn the_portal_cooldown_is_saved_and_restored() {
    let (mut s, files) = with_files(configured(|_| {}), &["Alice"]);
    let alice = s.players[0].clone();
    let mut data = saved(&mut s, &files, &alice);
    assert_eq!(data.get("PortalCooldown"), Some(&Tag::Int(0)));
    data.insert("PortalCooldown", 120);
    let back = come_back(&mut s, &files, data, "Alice");
    let again = saved(&mut s, &files, &back);
    let cooldown = again.get_i32("PortalCooldown").expect("PortalCooldown");
    assert!((100..=120).contains(&cooldown), "{cooldown}");
}

const FOOT: BlockPos = BlockPos::new(2, 64, 0);
const HEAD: BlockPos = BlockPos::new(2, 64, 1);

fn set_bed(s: &mut Scene, pos: BlockPos, part: &str, occupied: &str) {
    s.act(Order::Block {
        pos,
        order: BlockOrder::SetWith {
            kind: "minecraft:red_bed".to_owned(),
            properties: vec![
                ("part".to_owned(), part.to_owned()),
                ("facing".to_owned(), "south".to_owned()),
                ("occupied".to_owned(), occupied.to_owned()),
            ],
        },
    });
}

fn occupied(s: &mut Scene, pos: BlockPos) -> Option<String> {
    match s.ask(Question::Block(pos)) {
        Answer::Block(state) => state
            .properties
            .into_iter()
            .find(|(name, _)| name == "occupied")
            .map(|(_, value)| value),
        other => panic!("expected a block, got {other:?}"),
    }
}

fn night_beds() -> (Scene, Arc<Files>) {
    let server = configured_level(|_| {}, |level| level.day_time = 18_000);
    let (mut s, files) = with_files(server, &["Alice"]);
    set_bed(&mut s, FOOT, "foot", "false");
    set_bed(&mut s, HEAD, "head", "false");
    (s, files)
}

fn sleep(s: &mut Scene, player: &Player) {
    send_input(
        &mut s.server,
        player,
        PlayerInput::UseItemOn {
            hand: Hand::Main,
            pos: FOOT,
            face: Direction::Up,
            cursor: Vec3::new(0.5, 0.5, 0.5),
            inside_block: false,
            sequence: 3,
        },
    );
    s.server.deliver();
    s.tick(1);
}

#[test]
fn a_player_who_logs_out_in_bed_saves_the_bed_position() {
    let (mut s, files) = night_beds();
    let alice = s.players[0].clone();
    sleep(&mut s, &alice);
    assert_eq!(occupied(&mut s, HEAD).as_deref(), Some("true"));
    let data = saved(&mut s, &files, &alice);
    assert_eq!(data.get_int_array("sleeping_pos"), Some(&[2, 64, 1][..]));
}

#[test]
fn a_player_out_of_bed_saves_no_sleeping_position() {
    let (mut s, files) = night_beds();
    let alice = s.players[0].clone();
    let data = saved(&mut s, &files, &alice);
    assert!(data.get("sleeping_pos").is_none());
}

#[test]
fn logging_in_wakes_the_saved_sleeper_and_frees_the_bed() {
    let (mut s, files) = night_beds();
    let alice = s.players[0].clone();
    sleep(&mut s, &alice);
    let data = saved(&mut s, &files, &alice);
    set_bed(&mut s, HEAD, "head", "true");
    assert_eq!(occupied(&mut s, HEAD).as_deref(), Some("true"));
    let back = come_back(&mut s, &files, data, "Alice");
    assert_eq!(occupied(&mut s, HEAD).as_deref(), Some("false"));
    let again = saved(&mut s, &files, &back);
    assert!(again.get("sleeping_pos").is_none());
}

fn nether_server() -> (Scene, Arc<Files>) {
    let mut server = configured(|_| {});
    server.load_dimension(
        Identifier::minecraft("the_nether"),
        Dimension::nether(),
        Arc::new(Floor),
        Arc::new(NoStore),
    );
    with_files(server, &["Alice"])
}

fn travel(s: &mut Scene, player: &Player, to: &str, at: Vec3) {
    s.server.change_dimension(
        player.id,
        Identifier::minecraft(to),
        at,
        None,
        PlayerTeleportCause::NetherPortal,
    );
    s.server.deliver();
    s.tick(3);
}

#[test]
fn the_nether_entry_point_is_saved_with_the_player() {
    let (mut s, files) = nether_server();
    let alice = s.players[0].clone();
    travel(&mut s, &alice, "the_nether", Vec3::new(8.5, 70.0, 8.5));
    let data = saved(&mut s, &files, &alice);
    let entry = data.get_list("entered_nether_pos").expect("entry");
    assert_eq!(entry.len(), 3);
    assert_eq!(entry[0].as_f64(), Some(0.0));
    assert_eq!(entry[1].as_f64(), Some(64.0));
    assert_eq!(entry[2].as_f64(), Some(0.0));
}

#[test]
fn a_player_who_never_entered_the_nether_saves_no_entry_point() {
    let (mut s, files) = nether_server();
    let alice = s.players[0].clone();
    let data = saved(&mut s, &files, &alice);
    assert!(data.get("entered_nether_pos").is_none());
}

#[test]
fn fast_travel_still_completes_after_a_reconnect_in_the_nether() {
    let (mut s, files) = nether_server();
    let alice = s.players[0].clone();
    travel(&mut s, &alice, "the_nether", Vec3::new(8.5, 70.0, 8.5));
    let data = saved(&mut s, &files, &alice);
    let back = come_back(&mut s, &files, data, "Alice");
    travel(&mut s, &back, "overworld", Vec3::new(7_004.5, 64.0, 0.5));
    assert!(
        s.server
            .done_advancements(back.id)
            .contains(&"minecraft:nether/fast_travel")
    );
}

#[test]
fn a_player_file_without_an_entry_point_gives_no_fast_travel() {
    let (mut s, files) = nether_server();
    let alice = s.players[0].clone();
    travel(&mut s, &alice, "the_nether", Vec3::new(8.5, 70.0, 8.5));
    let mut data = saved(&mut s, &files, &alice);
    data.remove("entered_nether_pos");
    let back = come_back(&mut s, &files, data, "Alice");
    travel(&mut s, &back, "overworld", Vec3::new(7_508.5, 70.0, 8.5));
    assert!(
        !s.server
            .done_advancements(back.id)
            .contains(&"minecraft:nether/fast_travel")
    );
}

fn village_server() -> (Scene, Arc<Files>) {
    let server = configured_level(
        |config| config.difficulty = Difficulty::Normal,
        |level| {
            level.day_time = 4_000;
            level.daylight_cycle = false;
        },
    )
    .with_rng_seed(11);
    let (mut s, files) = with_files(server, &[]);
    s.act(Order::Block {
        pos: BlockPos::new(8, 64, 8),
        order: BlockOrder::SetWith {
            kind: "minecraft:lectern".to_owned(),
            properties: Vec::new(),
        },
    });
    console(
        &mut s,
        "summon minecraft:villager 7.5 64 8.5 {VillagerData:{type:\"minecraft:plains\",profession:\"minecraft:librarian\",level:2},Xp:20}",
    );
    s.tick(200);
    (s, files)
}

#[test]
fn a_pending_omen_position_is_saved_and_a_fresh_server_still_starts_the_raid() {
    let (mut first, files) = village_server();
    let alice = join(&mut first.server, "Alice");
    first.players.push(alice.clone());
    first.tick(3);
    console(&mut first, "effect give Alice minecraft:bad_omen 120 0");
    first.tick(5);
    let data = saved(&mut first, &files, &alice);
    assert!(data.get_int_array("raid_omen_position").is_some());
    assert!(first.server.raids().is_empty());
    let (mut second, other) = village_server();
    other.put(PlayerId::offline("Alice"), data);
    let back = join(&mut second.server, "Alice");
    second.players.push(back);
    second.tick(1_000);
    assert_eq!(second.server.raids().ids().len(), 1);
}

#[test]
fn a_player_without_a_pending_omen_saves_no_omen_position() {
    let (mut s, files) = with_files(configured(|_| {}), &["Alice"]);
    let alice = s.players[0].clone();
    let data = saved(&mut s, &files, &alice);
    assert!(data.get("raid_omen_position").is_none());
}
