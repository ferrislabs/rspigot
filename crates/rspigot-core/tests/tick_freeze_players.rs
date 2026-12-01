mod common;

use common::*;
use rspigot_core::commands::{CommandOutcome, CommandSender, execute};
use rspigot_core::config::PluginSettings;
use rspigot_core::events::{ClientEvent, Hand, Inbound, PlayerInput};
use rspigot_core::plugins::{
    Answer, InventoryOrder, ItemSpec, Order, PlayerOrder, PlayerState, Question,
};
use rspigot_domain::{BlockPos, Rotation};
use rspigot_entities::EntityKind as Kind;

const SEED: u64 = 11;

fn fresh() -> Scene {
    let mut s = scene_on(
        server(PluginSettings::default()).with_rng_seed(SEED),
        &["Alice"],
        Vec::new(),
    );
    stream_chunk_of(&mut s, BlockPos::new(1, 64, 1));
    s
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn player(s: &mut Scene, order: PlayerOrder) {
    let alice = s.players[0].clone();
    s.act(to(&alice, order));
}

fn state(s: &mut Scene) -> PlayerState {
    let Answer::Player(state) = s.ask(Question::Player(s.players[0].id)) else {
        panic!("expected Alice");
    };
    state
}

fn game_time(s: &mut Scene) -> i64 {
    let alice = s.players[0].clone();
    let outcome = execute(
        &mut s.server,
        CommandSender::Player(alice.id),
        "time query gametime",
    );
    assert_eq!(outcome, CommandOutcome::Success);
    s.server.deliver();
    let text = system_texts(&alice);
    text.last()
        .and_then(|line| line.rsplit(' ').next())
        .and_then(|n| n.parse().ok())
        .expect("game time reply")
}

fn hungry_with_bread(s: &mut Scene) {
    let alice = s.players[0].clone();
    player(s, PlayerOrder::SetHealth(10.0));
    player(s, PlayerOrder::SetFoodLevel(17));
    s.act(Order::Inventory {
        player: alice.id,
        order: InventoryOrder::Set {
            slot: 0,
            item: Some(ItemSpec::of("minecraft:bread", 2)),
        },
    });
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItem {
            hand: Hand::Main,
            sequence: 1,
            rotation: Rotation::new(0.0, 0.0),
        },
    );
}

fn vitals(s: &mut Scene) -> (f32, i32, f32) {
    let state = state(s);
    (state.health, state.food, state.saturation)
}

#[test]
fn a_frozen_world_still_finishes_eating_and_regenerates_the_player_while_time_and_mobs_stand_still()
{
    let mut s = fresh();
    console(&mut s, "op Alice");
    console(&mut s, "summon minecraft:cow 8.5 70 8.5");
    let cow = s.server.entities_of(Kind::Cow)[0].position;
    console(&mut s, "tick freeze");
    let before = game_time(&mut s);
    hungry_with_bread(&mut s);
    let start = vitals(&mut s);
    s.tick(60);
    let frozen = vitals(&mut s);
    assert!(frozen.1 > start.1);
    assert!(frozen.0 > start.0);
    assert_eq!(game_time(&mut s), before);
    assert_eq!(s.server.entities_of(Kind::Cow)[0].position, cow);

    let mut free = fresh();
    console(&mut free, "summon minecraft:cow 8.5 70 8.5");
    hungry_with_bread(&mut free);
    free.tick(60);
    assert_eq!(vitals(&mut free), frozen);
}

#[test]
fn a_frozen_world_lets_an_item_cooldown_expire() {
    let mut s = fresh();
    console(&mut s, "op Alice");
    let alice = s.players[0].id;
    let apple = rspigot_items::ItemKind::Apple.id();
    console(&mut s, "tick freeze");
    let before = game_time(&mut s);
    s.server.start_cooldown(alice, apple, 20);
    assert!(s.server.is_on_cooldown(alice, apple));
    s.tick(10);
    assert!(s.server.is_on_cooldown(alice, apple));
    s.players[0].link.take();
    s.tick(15);
    assert!(!s.server.is_on_cooldown(alice, apple));
    assert!(s.players[0].link.take().iter().any(|event| matches!(
        event,
        ClientEvent::Cooldown { group, ticks: 0 } if group == "minecraft:apple"
    )));
    assert_eq!(game_time(&mut s), before);
}
