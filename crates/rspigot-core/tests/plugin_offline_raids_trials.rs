mod common;
#[path = "common/screen.rs"]
mod screen;
#[path = "common/seeded.rs"]
mod seeded;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::events::Inbound;
use rspigot_core::plugins::{
    Answer, BlockOrder, ExtraAnswer, ExtraQuestion, FromPlugin, Order, Question, RaidView,
    ToPlugin, TrialSpawnerView, WorldAction, WorldOrder,
};
use rspigot_domain::BlockPos;
use rspigot_domain::player::PlayerId;
use rspigot_domain::world::Difficulty;
use rspigot_nbt::{Compound, Tag};
use seeded::{Seed, world_spawning};

const SPAWNER: BlockPos = BlockPos::new(4, 64, 4);
const LOOKS_FOR: u32 = 400;

static LATER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(9_000_000);

fn world(s: &mut Scene, action: WorldAction) {
    s.act(Order::World(WorldOrder::Action(action)));
}

fn answer_later(s: &mut Scene, question: ExtraQuestion) -> Answer {
    let request = LATER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    s.server.handle(Inbound::PluginMessage {
        connection: 1,
        message: Box::new(FromPlugin::Question {
            request,
            question: Question::Extra(question),
        }),
    });
    s.server.deliver();
    for _ in 0..LOOKS_FOR {
        let found = s
            .plugin
            .received()
            .into_iter()
            .find_map(|message| match message {
                ToPlugin::Answer {
                    request: answered,
                    answer,
                } if answered == request => Some(answer),
                _ => None,
            });
        if let Some(answer) = found {
            return answer;
        }
        s.tick(1);
        std::thread::yield_now();
    }
    panic!("no answer to the offline question");
}

fn offline(s: &mut Scene, id: PlayerId) -> rspigot_core::plugins::OfflineView {
    match answer_later(s, ExtraQuestion::OfflinePlayer(id.0)) {
        Answer::Extra(ExtraAnswer::OfflinePlayer(view)) => view,
        other => panic!("expected an offline player, got {other:?}"),
    }
}

#[test]
fn an_online_player_reads_as_played_with_its_first_login() {
    let mut s = scene(&["Alice"]);
    let alice = s.players[0].id;

    let view = offline(&mut s, alice);

    assert!(view.online && view.has_played_before);
    assert_eq!(view.name.as_deref(), Some("Alice"));
    assert!(view.first_played_ms > 0 && view.last_played_ms >= view.first_played_ms);
}

#[test]
fn a_player_who_left_reads_its_saved_dates_and_a_stranger_has_not_played() {
    let (mut s, saves) = saving_scene(&["Alice"], Vec::new());
    let alice = s.players[0].clone();
    let first = match offline(&mut s, alice.id) {
        view if view.online => view.first_played_ms,
        other => panic!("expected an online player, got {other:?}"),
    };
    s.server.handle(leave_of(&alice));
    s.server.deliver();
    s.tick(2);
    saves.items(alice.id);

    let view = offline(&mut s, alice.id);

    assert!(!view.online && view.has_played_before);
    assert_eq!(view.first_played_ms, first);
    assert!(view.last_played_ms >= first);
    assert_eq!(view.name.as_deref(), Some("Alice"));

    let stranger = offline(&mut s, PlayerId::offline("Nobody"));
    assert!(!stranger.has_played_before && !stranger.online);
    assert_eq!((stranger.first_played_ms, stranger.last_played_ms), (0, 0));
}

#[test]
fn the_offline_listing_holds_online_players_and_remembered_ones() {
    let mut s = scene(&["Alice", "Bob"]);

    let Answer::Extra(ExtraAnswer::OfflinePlayers(listed)) =
        s.ask(Question::Extra(ExtraQuestion::OfflinePlayers))
    else {
        panic!("expected a listing");
    };

    let names: Vec<&str> = listed.iter().map(|(_, name, _)| name.as_str()).collect();
    assert_eq!(names, ["Alice", "Bob"]);
    assert!(listed.iter().all(|(_, _, online)| *online));
}

fn raid_scene() -> Scene {
    let server = configured_level(
        |config| config.difficulty = Difficulty::Easy,
        |level| {
            level.day_time = 4_000;
            level.daylight_cycle = false;
        },
    )
    .with_rng_seed(11);
    let mut s = scene_on(server, &["Alice"], Vec::new());
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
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
    s
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn raids(s: &mut Scene) -> Vec<RaidView> {
    match s.ask(Question::Extra(ExtraQuestion::Raids)) {
        Answer::Extra(ExtraAnswer::Raids(raids)) => raids,
        other => panic!("expected the raids, got {other:?}"),
    }
}

#[test]
fn the_raids_of_a_world_are_read_and_their_bad_omen_level_is_set() {
    let mut s = raid_scene();
    assert!(raids(&mut s).is_empty());
    console(&mut s, "effect give Alice minecraft:bad_omen 120 0");
    s.tick(650);
    for _ in 0..800 {
        if !raids(&mut s).is_empty() {
            break;
        }
        s.tick(1);
    }
    let found = raids(&mut s);
    let real = s.server.raids().iter().next().expect("a raid");
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].raid.id, real.id);
    assert_eq!(found[0].raid.center, real.center());
    assert_eq!(found[0].raid.status, "ongoing");
    assert_eq!(found[0].raid.world, "minecraft:overworld");
    let raid = found[0].raid.id;

    world(&mut s, WorldAction::SetRaidOmenLevel { raid, level: 3 });
    assert_eq!(raids(&mut s)[0].raid.bad_omen_level, 3);
    assert!(s.warnings().is_empty());

    world(&mut s, WorldAction::SetRaidOmenLevel { raid, level: 9 });
    world(
        &mut s,
        WorldAction::SetRaidOmenLevel {
            raid: 999,
            level: 1,
        },
    );
    assert_eq!(s.warnings().len(), 2);
    assert_eq!(raids(&mut s)[0].raid.bad_omen_level, 3);
}

fn potential() -> Tag {
    Tag::List(vec![Tag::Compound(
        Compound::new()
            .with(
                "data",
                Compound::new().with("entity", Compound::new().with("id", "minecraft:villager")),
            )
            .with("weight", 1),
    )])
}

fn config(total: f32) -> Compound {
    Compound::new()
        .with("spawn_potentials", potential())
        .with("total_mobs", total)
        .with("simultaneous_mobs", 2.0f32)
        .with("total_mobs_added_per_player", 2.0f32)
        .with("simultaneous_mobs_added_per_player", 1.0f32)
        .with("ticks_between_spawn", 10)
        .with("spawn_range", 5)
}

fn trial(s: &mut Scene) -> Option<TrialSpawnerView> {
    match s.ask(Question::Extra(ExtraQuestion::TrialSpawner(SPAWNER))) {
        Answer::Extra(ExtraAnswer::TrialSpawner(view)) => Some(view),
        Answer::NotFound => None,
        other => panic!("expected a trial spawner, got {other:?}"),
    }
}

fn spawner_scene() -> Scene {
    let seed = Seed::block(SPAWNER, BlockKind::TrialSpawner)
        .carrying("normal_config", config(6.0))
        .carrying("ominous_config", config(12.0))
        .carrying("target_cooldown_length", 100)
        .carrying("required_player_range", 14);
    world_spawning(vec![seed], Vec::new(), true)
}

#[test]
fn a_trial_spawner_is_read_with_its_state_and_both_configurations() {
    let mut s = spawner_scene();

    let view = trial(&mut s).expect("a trial spawner");

    assert_eq!(view.cooldown_length, 100);
    assert_eq!(view.required_player_range, 14);
    assert!(!view.ominous);
    assert_eq!(view.normal.total_mobs, 6.0);
    assert_eq!(view.ominous_config.total_mobs, 12.0);
    assert_eq!(view.normal.spawn_range, 5);
    assert_eq!(view.normal.ticks_between_spawn, 10);
    assert_eq!(view.normal.simultaneous_mobs_per_player, 1.0);
    assert!(view.tracked_players.is_empty() && view.tracked_entities.is_empty());
    assert_eq!(view.remaining_cooldown, 0);
}

#[test]
fn the_cooldown_length_and_the_player_range_of_a_trial_spawner_are_written() {
    let mut s = spawner_scene();

    world(
        &mut s,
        WorldAction::EditTrialSpawner {
            pos: SPAWNER,
            cooldown_length: Some(250),
            required_player_range: None,
        },
    );
    world(
        &mut s,
        WorldAction::EditTrialSpawner {
            pos: SPAWNER,
            cooldown_length: None,
            required_player_range: Some(30),
        },
    );

    let view = trial(&mut s).expect("a trial spawner");
    assert_eq!(
        (view.cooldown_length, view.required_player_range),
        (250, 30)
    );
    assert_eq!(view.normal.total_mobs, 6.0);
    assert!(s.warnings().is_empty());
}

#[test]
fn a_block_that_is_not_a_trial_spawner_is_not_found_and_not_editable() {
    let mut s = spawner_scene();
    let elsewhere = BlockPos::new(9, 64, 9);

    assert!(matches!(
        s.ask(Question::Extra(ExtraQuestion::TrialSpawner(elsewhere))),
        Answer::NotFound
    ));
    world(
        &mut s,
        WorldAction::EditTrialSpawner {
            pos: elsewhere,
            cooldown_length: Some(1),
            required_player_range: None,
        },
    );
    world(
        &mut s,
        WorldAction::EditTrialSpawner {
            pos: SPAWNER,
            cooldown_length: Some(-1),
            required_player_range: None,
        },
    );
    assert_eq!(s.warnings().len(), 2);
}
