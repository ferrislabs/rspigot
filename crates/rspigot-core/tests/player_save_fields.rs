mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use rspigot_core::events::{ClientEvent, Inbound, PlayerInput};
use rspigot_core::player_data::PlayerSave;
use rspigot_core::plugins::PlayerOrder;
use rspigot_core::ports::{PlayerStore, ProgressFile, StoreError};
use rspigot_domain::player::PlayerId;
use rspigot_domain::{BlockPos, Identifier};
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

fn scene_with_files(keep_inventory: bool, names: &[&str]) -> (Scene, Arc<Files>) {
    let files = Arc::new(Files::default());
    let server = configured(|config| config.rules.keep_inventory = keep_inventory)
        .with_player_store(Arc::clone(&files));
    (scene_on(server, names, Vec::new()), files)
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn leave(s: &mut Scene, player: &Player) {
    s.server.handle(leave_of(player));
    s.server.deliver();
}

fn saved(s: &mut Scene, files: &Files, player: &Player) -> Compound {
    leave(s, player);
    files.take(player.id)
}

fn rejoin(s: &mut Scene, files: &Files, data: Compound, name: &str) -> Player {
    files.put(PlayerId::offline(name), data);
    let player = join(&mut s.server, name);
    s.server.deliver();
    player
}

fn score_after(s: &mut Scene, files: &Files, player: &Player) -> i32 {
    saved(s, files, player).get_i32("Score").expect("Score")
}

#[test]
fn i495_4_the_score_is_saved_as_an_int_and_read_back() {
    let (mut s, files) = scene_with_files(false, &["Alice"]);
    let alice = s.players[0].clone();
    s.server.give_experience(alice.id, 42);
    let data = saved(&mut s, &files, &alice);
    assert_eq!(data.get("Score"), Some(&Tag::Int(42)));
    let back = PlayerSave::from_nbt(&data).expect("decodes");
    assert_eq!(back.score, 42);
    let alice = rejoin(&mut s, &files, data, "Alice");
    assert_eq!(score_after(&mut s, &files, &alice), 42);
}

#[test]
fn i495_5_experience_points_raise_the_score_by_the_same_amount() {
    let (mut s, files) = scene_with_files(false, &["Alice"]);
    let alice = s.players[0].clone();
    console(&mut s, "xp add Alice 7 points");
    assert_eq!(score_after(&mut s, &files, &alice), 7);
}

#[test]
fn i495_5_experience_levels_leave_the_score_alone() {
    let (mut s, files) = scene_with_files(false, &["Alice"]);
    let alice = s.players[0].clone();
    console(&mut s, "xp add Alice 3 levels");
    assert_eq!(score_after(&mut s, &files, &alice), 0);
}

fn die_and_respawn(s: &mut Scene, player: &Player) {
    console(s, "kill Alice");
    s.tick(30);
    send_input(&mut s.server, player, PlayerInput::Respawn);
    s.tick(2);
}

#[test]
fn i495_6_the_score_resets_on_respawn_without_keep_inventory() {
    let (mut s, files) = scene_with_files(false, &["Alice"]);
    let alice = s.players[0].clone();
    s.server.give_experience(alice.id, 25);
    die_and_respawn(&mut s, &alice);
    assert_eq!(score_after(&mut s, &files, &alice), 0);
}

#[test]
fn i495_6_the_score_survives_respawn_with_keep_inventory() {
    let (mut s, files) = scene_with_files(true, &["Alice"]);
    let alice = s.players[0].clone();
    s.server.give_experience(alice.id, 25);
    die_and_respawn(&mut s, &alice);
    assert_eq!(score_after(&mut s, &files, &alice), 25);
}

#[test]
fn i495_7_attribute_edits_are_saved_and_restored_identically() {
    let (mut s, files) = scene_with_files(false, &["Alice"]);
    let alice = s.players[0].clone();
    console(&mut s, "attribute Alice minecraft:max_health base set 30");
    console(
        &mut s,
        "attribute Alice minecraft:max_health modifier add rspigot:test 4 add_value",
    );
    let data = saved(&mut s, &files, &alice);
    let list = data.get_list("attributes").expect("attributes");
    let entry = list
        .iter()
        .filter_map(Tag::as_compound)
        .find(|entry| entry.get_str("id") == Some("minecraft:max_health"))
        .expect("max health");
    assert_eq!(entry.get_f64("base"), Some(30.0));
    let modifier = entry.get_list("modifiers").expect("modifiers")[0]
        .as_compound()
        .expect("compound");
    assert_eq!(modifier.get_str("id"), Some("rspigot:test"));
    assert_eq!(modifier.get_f64("amount"), Some(4.0));
    assert_eq!(modifier.get_str("operation"), Some("add_value"));
    let alice = rejoin(&mut s, &files, data.clone(), "Alice");
    let again = saved(&mut s, &files, &alice);
    assert_eq!(again.get_list("attributes"), data.get_list("attributes"));
}

#[test]
fn i495_7_the_attribute_list_is_empty_for_an_untouched_player() {
    let (mut s, files) = scene_with_files(false, &["Alice"]);
    let alice = s.players[0].clone();
    let data = saved(&mut s, &files, &alice);
    assert_eq!(data.get_list("attributes").map(<[Tag]>::len), Some(0));
}

#[test]
fn i495_8_the_death_location_is_saved_and_restored() {
    let (mut s, files) = scene_with_files(false, &["Alice"]);
    let alice = s.players[0].clone();
    console(&mut s, "tp Alice 1.5 64 -2.5");
    s.tick(2);
    console(&mut s, "kill Alice");
    s.tick(2);
    let data = saved(&mut s, &files, &alice);
    let death = data.get_compound("LastDeathLocation").expect("location");
    assert_eq!(death.get_str("dimension"), Some("minecraft:overworld"));
    assert_eq!(death.get_int_array("pos"), Some(&[1, 64, -3][..]));
    let back = PlayerSave::from_nbt(&data).expect("decodes");
    assert_eq!(
        back.last_death,
        Some((Identifier::minecraft("overworld"), BlockPos::new(1, 64, -3)))
    );
}

#[test]
fn i495_9_the_login_packet_carries_the_saved_death_location() {
    let (mut s, files) = scene_with_files(false, &["Alice"]);
    let alice = s.players[0].clone();
    let mut data = saved(&mut s, &files, &alice);
    data.insert(
        "LastDeathLocation",
        Compound::new()
            .with("dimension", "minecraft:the_nether")
            .with("pos", Tag::IntArray(vec![1, 64, -3])),
    );
    files.put(alice.id, data);
    let again = arrive(&mut s.server, "Alice");
    let login = again.link.take();
    let death = login.iter().find_map(|event| match event {
        ClientEvent::Join(info) => Some(info.spawn.death_location.clone()),
        _ => None,
    });
    assert_eq!(
        death,
        Some(Some((
            Identifier::minecraft("the_nether"),
            BlockPos::new(1, 64, -3)
        )))
    );
}

#[test]
fn i495_9_a_player_without_a_death_gets_no_location_in_the_login_packet() {
    let (mut s, _files) = scene_with_files(false, &[]);
    let fresh = arrive(&mut s.server, "Fresh");
    let death = fresh.link.take().iter().find_map(|event| match event {
        ClientEvent::Join(info) => Some(info.spawn.death_location.clone()),
        _ => None,
    });
    assert_eq!(death, Some(None));
}

#[test]
fn i495_10_abilities_carry_the_seven_keys_and_the_speeds_come_back() {
    let (mut s, files) = scene_with_files(false, &["Alice"]);
    let alice = s.players[0].clone();
    console(&mut s, "gamemode creative Alice");
    s.act(to(&alice, PlayerOrder::SetFlySpeed(0.2)));
    s.act(to(&alice, PlayerOrder::SetWalkSpeed(0.4)));
    let data = saved(&mut s, &files, &alice);
    let abilities = data.get_compound("abilities").expect("abilities");
    assert_eq!(abilities.get_bool("invulnerable"), Some(true));
    assert_eq!(abilities.get_bool("flying"), Some(false));
    assert_eq!(abilities.get_bool("mayfly"), Some(true));
    assert_eq!(abilities.get_bool("instabuild"), Some(true));
    assert_eq!(abilities.get_bool("mayBuild"), Some(true));
    assert_eq!(abilities.get("flySpeed"), Some(&Tag::Float(0.1)));
    assert_eq!(abilities.get("walkSpeed"), Some(&Tag::Float(0.2)));
    let back = PlayerSave::from_nbt(&data).expect("decodes");
    assert_eq!((back.fly_speed, back.walk_speed), (0.1, 0.2));
    let alice = rejoin(&mut s, &files, data, "Alice");
    let again = saved(&mut s, &files, &alice);
    let abilities = again.get_compound("abilities").expect("abilities");
    assert_eq!(abilities.get("flySpeed"), Some(&Tag::Float(0.1)));
    assert_eq!(abilities.get("walkSpeed"), Some(&Tag::Float(0.2)));
}

fn bukkit_of(data: &Compound) -> (i64, i64, String) {
    let bukkit = data.get_compound("bukkit").expect("bukkit");
    (
        bukkit.get_i64("firstPlayed").expect("firstPlayed"),
        bukkit.get_i64("lastPlayed").expect("lastPlayed"),
        bukkit.get_str("lastKnownName").expect("name").to_owned(),
    )
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|elapsed| elapsed.as_millis() as i64)
        .expect("after the epoch")
}

#[test]
fn i495_11_a_new_player_gets_a_bukkit_compound_and_keeps_first_played() {
    let files = Arc::new(Files::default());
    let before = now_ms();
    let server = configured(|_| {}).with_player_store(Arc::clone(&files));
    let mut s = scene_on(server, &["Alice"], Vec::new());
    let alice = s.players[0].clone();
    let data = saved(&mut s, &files, &alice);
    let (first, last, name) = bukkit_of(&data);
    assert!(first >= before && first <= now_ms());
    assert!(last >= first);
    assert_eq!(name, "Alice");
    std::thread::sleep(Duration::from_millis(20));
    let alice = rejoin(&mut s, &files, data, "Alice");
    let again = saved(&mut s, &files, &alice);
    let (first_again, last_again, _) = bukkit_of(&again);
    assert_eq!(first_again, first);
    assert!(last_again > last);
}
