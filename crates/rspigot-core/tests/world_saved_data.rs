mod common;

use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use common::*;
use rspigot_core::commands::{CommandOutcome, CommandSender, execute};
use rspigot_core::ports::{PlayerStore, StoreError};
use rspigot_domain::player::PlayerId;
use rspigot_domain::random_sequence::RandomSequences;
use rspigot_nbt::Compound;

const SEED: i64 = 42;

#[derive(Default)]
struct Data(Mutex<HashMap<String, Compound>>);

impl Data {
    fn wait_for(&self, name: &str) -> Compound {
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            if let Some(found) = self.0.lock().unwrap().get(name).cloned() {
                return found;
            }
            assert!(Instant::now() < deadline, "{name} was never saved");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

impl PlayerStore for Data {
    fn load_player(&self, _: PlayerId) -> Result<Option<Compound>, StoreError> {
        Ok(None)
    }

    fn save_player(&self, _: PlayerId, _: &Compound) -> Result<(), StoreError> {
        Ok(())
    }

    fn load_saved_data(&self, name: &str) -> Result<Option<Compound>, StoreError> {
        Ok(self.0.lock().unwrap().get(name).cloned())
    }

    fn save_saved_data(&self, name: &str, data: &Compound) -> Result<(), StoreError> {
        self.0.lock().unwrap().insert(name.to_owned(), data.clone());
        Ok(())
    }

    fn saved_data_namespaces(&self, leaf: &str) -> Result<Vec<String>, StoreError> {
        let suffix = format!(":{leaf}");
        Ok(self
            .0
            .lock()
            .unwrap()
            .keys()
            .filter_map(|name| name.strip_suffix(&suffix).map(str::to_owned))
            .collect())
    }
}

fn run(s: &mut Scene, line: &str) -> CommandOutcome {
    let outcome = execute(&mut s.server, CommandSender::Console, line);
    s.server.deliver();
    outcome
}

fn scene_over(data: &Arc<Data>) -> Scene {
    let server =
        configured_level(|_| {}, |level| level.seed = SEED).with_player_store(Arc::clone(data));
    scene_on(server, &[], Vec::new())
}

fn stored(s: &mut Scene, line: &str) -> i32 {
    let command = format!("execute store result storage t:r v int 1 run {line}");
    assert_eq!(run(s, &command), CommandOutcome::Success);
    (0..=100)
        .find(|n| {
            run(s, &format!("execute if data storage t:r {{v:{n}}}")) == CommandOutcome::Success
        })
        .expect("stored value within 0..=100")
}

#[test]
fn random_reset_replays_the_sequence_and_reports_one() {
    let data = Arc::new(Data::default());
    let mut s = scene_over(&data);
    let line = "random value 1..100 minecraft:test";
    let first = stored(&mut s, line);
    stored(&mut s, line);
    let mut reference = RandomSequences::default();
    assert_eq!(
        first,
        reference.next_int_between("minecraft:test", SEED, 1, 100)
    );
    assert_eq!(stored(&mut s, "random reset minecraft:test"), 1);
    assert_eq!(stored(&mut s, line), first);
}

#[test]
fn random_reset_all_reports_the_cleared_count() {
    let data = Arc::new(Data::default());
    let mut s = scene_over(&data);
    stored(&mut s, "random value 1..100 minecraft:a");
    stored(&mut s, "random value 1..100 minecraft:b");
    assert_eq!(stored(&mut s, "random reset *"), 2);
    assert_eq!(stored(&mut s, "random reset *"), 0);
}

#[test]
fn random_reset_with_unseeded_flags_ignores_world_seed_and_id() {
    let data = Arc::new(Data::default());
    let mut s = scene_over(&data);
    assert_eq!(stored(&mut s, "random reset minecraft:a 7 false false"), 1);
    let mut reference = RandomSequences::default();
    reference.reset_with("minecraft:other", 12345, 7, false, false);
    assert_eq!(
        stored(&mut s, "random value 1..100 minecraft:a"),
        reference.next_int_between("minecraft:other", 12345, 1, 100)
    );
}

#[test]
fn random_sequences_survive_a_restart() {
    let data = Arc::new(Data::default());
    let mut first = scene_over(&data);
    stored(&mut first, "random value 1..100 minecraft:a");
    stored(&mut first, "random value 1..100 minecraft:b");
    run(&mut first, "save-all");
    let saved = data.wait_for("minecraft:random_sequences");
    assert_eq!(saved.get_i32("salt"), Some(0));
    assert_eq!(saved.get_bool("include_world_seed"), Some(true));
    assert_eq!(saved.get_bool("include_sequence_id"), Some(true));
    let sequences = saved.get_compound("sequences").expect("sequences");
    assert!(sequences.get_compound("minecraft:a").is_some());
    assert!(sequences.get_compound("minecraft:b").is_some());
    let expected_a = stored(&mut first, "random value 1..100 minecraft:a");
    let mut second = scene_over(&data);
    assert_eq!(
        stored(&mut second, "random value 1..100 minecraft:a"),
        expected_a
    );
}

#[test]
fn stopwatches_persist_their_elapsed_time() {
    let data = Arc::new(Data::default());
    let mut first = scene_over(&data);
    assert_eq!(
        run(&mut first, "stopwatch create minecraft:a"),
        CommandOutcome::Success
    );
    std::thread::sleep(Duration::from_millis(1500));
    run(&mut first, "save-all");
    let saved = data.wait_for("minecraft:stopwatches");
    let elapsed = saved
        .get_compound("stopwatches")
        .and_then(|all| all.get_i64("minecraft:a"))
        .expect("elapsed");
    assert!((1500..2500).contains(&elapsed), "{elapsed}");
    let mut second = scene_over(&data);
    assert!(stored_at_least(&mut second, 1));
}

fn stored_at_least(s: &mut Scene, seconds: i32) -> bool {
    let command = "execute store result storage t:r v int 1 run stopwatch query minecraft:a";
    run(s, command) == CommandOutcome::Success
        && run(s, &format!("execute if data storage t:r {{v:{seconds}}}"))
            == CommandOutcome::Success
}

#[test]
fn wandering_trader_timers_persist() {
    let data = Arc::new(Data::default());
    let mut first = scene_over(&data);
    first.server.set_wandering_trader_timers(12_000, 50);
    run(&mut first, "save-all");
    let saved = data.wait_for("minecraft:wandering_trader");
    assert_eq!(saved.get_i32("spawn_delay"), Some(12_000));
    assert_eq!(saved.get_i32("spawn_chance"), Some(50));
    let second = scene_over(&data);
    assert_eq!(second.server.wandering_trader_timers(), (12_000, 50));
}

#[test]
fn wandering_trader_defaults_without_a_file() {
    let data = Arc::new(Data::default());
    let s = scene_over(&data);
    assert_eq!(s.server.wandering_trader_timers(), (24_000, 25));
}
