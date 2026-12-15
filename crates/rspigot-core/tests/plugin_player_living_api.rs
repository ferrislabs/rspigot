mod common;

use common::*;
use rspigot_core::events::ClientEvent;
use rspigot_core::plugins::{
    Answer, BlockOrder, DamageStateView, EntityEdit, EntityOrder, ExtraAnswer, ExtraQuestion,
    Order, PlayerAction, PlayerOrder, Question,
};
use rspigot_domain::player::GameMode;
use rspigot_domain::{BlockPos, EntityId, Vec3};

const AT: Vec3 = Vec3::new(4.5, 64.0, 4.5);
const SIGN: BlockPos = BlockPos::new(2, 64, 2);
const BED: BlockPos = BlockPos::new(6, 64, 6);

fn arena(names: &[&str]) -> Scene {
    let mut s = scene(names);
    stream_chunk_of(&mut s, AT.block());
    s
}

fn spawn(s: &mut Scene, kind: &str) -> EntityId {
    let Answer::Spawned(view) = s.ask(Question::Spawn {
        kind: kind.into(),
        position: AT,
    }) else {
        panic!("expected the spawned {kind}");
    };
    view.id
}

fn player_state(s: &mut Scene, index: usize) -> rspigot_core::plugins::PlayerState {
    let id = s.players[index].id;
    match s.ask(Question::Player(id)) {
        Answer::Player(state) => state,
        other => panic!("expected a player, got {other:?}"),
    }
}

fn entity_of(s: &mut Scene, index: usize) -> EntityId {
    EntityId(player_state(s, index).player.entity_id)
}

fn occupied(s: &mut Scene, pos: BlockPos) -> bool {
    match s.ask(Question::Block(pos)) {
        Answer::Block(state) => state
            .properties
            .iter()
            .any(|(name, value)| name == "occupied" && value == "true"),
        other => panic!("expected a block, got {other:?}"),
    }
}

fn act(s: &mut Scene, index: usize, action: PlayerAction) {
    let player = s.players[index].clone();
    s.act(to(&player, PlayerOrder::Action(action)));
}

fn extra(s: &mut Scene, question: ExtraQuestion) -> ExtraAnswer {
    match s.ask(Question::Extra(question)) {
        Answer::Extra(answer) => answer,
        other => panic!("expected an extra answer, got {other:?}"),
    }
}

fn damage_state(s: &mut Scene, entity: EntityId) -> DamageStateView {
    match extra(s, ExtraQuestion::DamageState(entity)) {
        ExtraAnswer::DamageState(view) => view,
        other => panic!("expected a damage state, got {other:?}"),
    }
}

fn edit(s: &mut Scene, entity: EntityId, edit: EntityEdit) {
    s.act(Order::Entity {
        entity,
        order: EntityOrder::Edit(edit),
    });
}

fn names(s: &mut Scene, index: usize) -> (Option<String>, Option<String>) {
    let player = s.players[index].id;
    match extra(s, ExtraQuestion::PlayerNames(player)) {
        ExtraAnswer::PlayerNames {
            display_name,
            tab_list_name,
        } => (display_name, tab_list_name),
        other => panic!("expected names, got {other:?}"),
    }
}

#[test]
fn a_spectator_targets_an_entity_then_lets_go() {
    let mut s = arena(&["Alice", "Bob"]);
    let alice = s.players[0].clone();
    s.act(to(&alice, PlayerOrder::SetGameMode(GameMode::Spectator)));
    let bob = entity_of(&mut s, 1);
    let own = entity_of(&mut s, 0);
    alice.link.take();

    act(&mut s, 0, PlayerAction::SetSpectatorTarget(Some(bob)));

    assert_eq!(
        extra(&mut s, ExtraQuestion::SpectatorTarget(alice.id)),
        ExtraAnswer::SpectatorTarget(Some(bob))
    );
    assert!(
        alice
            .link
            .take()
            .iter()
            .any(|event| matches!(event, ClientEvent::Camera(camera) if *camera == bob))
    );

    act(&mut s, 0, PlayerAction::SetSpectatorTarget(None));

    assert_eq!(
        extra(&mut s, ExtraQuestion::SpectatorTarget(alice.id)),
        ExtraAnswer::SpectatorTarget(None)
    );
    assert!(
        alice
            .link
            .take()
            .iter()
            .any(|event| matches!(event, ClientEvent::Camera(camera) if *camera == own))
    );
}

#[test]
fn only_a_spectator_can_target_an_entity() {
    let mut s = arena(&["Alice", "Bob"]);
    let bob = entity_of(&mut s, 1);

    act(&mut s, 0, PlayerAction::SetSpectatorTarget(Some(bob)));

    assert!(
        s.warnings()
            .iter()
            .any(|warning| warning.contains("spectator"))
    );
    let alice = s.players[0].id;
    assert_eq!(
        extra(&mut s, ExtraQuestion::SpectatorTarget(alice)),
        ExtraAnswer::SpectatorTarget(None)
    );
}

#[test]
fn opening_a_sign_sends_the_editor_and_a_missing_sign_is_refused() {
    let mut s = arena(&["Alice"]);
    s.act(Order::Block {
        pos: SIGN,
        order: BlockOrder::Set("minecraft:oak_sign".to_owned()),
    });
    s.players[0].link.take();

    act(
        &mut s,
        0,
        PlayerAction::OpenSign {
            pos: SIGN,
            front: false,
        },
    );
    assert!(s.players[0].link.take().iter().any(|event| matches!(
        event,
        ClientEvent::OpenSignEditor { pos, front: false } if *pos == SIGN
    )));

    act(
        &mut s,
        0,
        PlayerAction::OpenSign {
            pos: BlockPos::new(9, 64, 9),
            front: true,
        },
    );
    assert!(
        s.warnings()
            .iter()
            .any(|warning| warning.contains("no sign"))
    );
}

#[test]
fn a_forced_sleep_puts_the_player_in_the_bed_and_waking_gets_them_out() {
    let mut s = arena(&["Alice"]);
    s.act(Order::Block {
        pos: BED,
        order: BlockOrder::SetWith {
            kind: "minecraft:red_bed".to_owned(),
            properties: vec![
                ("facing".to_owned(), "south".to_owned()),
                ("part".to_owned(), "foot".to_owned()),
            ],
        },
    });
    s.act(Order::Block {
        pos: BED.offset(0, 0, 1),
        order: BlockOrder::SetWith {
            kind: "minecraft:red_bed".to_owned(),
            properties: vec![
                ("facing".to_owned(), "south".to_owned()),
                ("part".to_owned(), "head".to_owned()),
            ],
        },
    });
    act(
        &mut s,
        0,
        PlayerAction::Sleep {
            bed: BED,
            force: true,
        },
    );
    assert!(s.warnings().is_empty(), "{:?}", s.warnings());
    assert!(occupied(&mut s, BED.offset(0, 0, 1)));

    act(&mut s, 0, PlayerAction::WakeUp { set_spawn: false });
    s.tick(2);
    assert!(!occupied(&mut s, BED.offset(0, 0, 1)));
}

#[test]
fn sleeping_where_there_is_no_bed_and_waking_when_awake_are_refused() {
    let mut s = arena(&["Alice"]);

    act(
        &mut s,
        0,
        PlayerAction::Sleep {
            bed: BED,
            force: true,
        },
    );
    act(&mut s, 0, PlayerAction::WakeUp { set_spawn: false });

    assert_eq!(s.warnings().len(), 2);
}

#[test]
fn the_tab_list_name_reaches_the_other_players_and_a_joiner() {
    let mut s = arena(&["Alice", "Bob"]);
    s.players[1].link.take();

    act(
        &mut s,
        0,
        PlayerAction::SetTabListName(Some("&aAlice".replace('&', "§"))),
    );

    let heard = s.players[1].link.take();
    let named = heard.iter().find_map(|event| match event {
        ClientEvent::PlayerInfo(entries) => entries
            .iter()
            .find(|entry| entry.display_name.is_some())
            .and_then(|entry| entry.display_name.as_ref()),
        _ => None,
    });
    assert_eq!(
        named.map(|name| name.to_legacy()),
        Some("§aAlice".to_owned())
    );
    assert_eq!(names(&mut s, 0).1, Some("§aAlice".to_owned()));

    let carol = arrive(&mut s.server, "Carol");
    let seen = carol.link.take_raw().into_iter().any(|event| match event {
        ClientEvent::PlayerInfo(entries) => entries
            .iter()
            .any(|entry| entry.display_name.is_some() && entry.profile.name == "Alice"),
        _ => false,
    });
    assert!(seen);

    act(&mut s, 0, PlayerAction::SetTabListName(None));
    assert_eq!(names(&mut s, 0).1, None);
}

#[test]
fn the_display_name_is_stored_and_cleared() {
    let mut s = arena(&["Alice"]);
    assert_eq!(names(&mut s, 0).0, None);

    act(
        &mut s,
        0,
        PlayerAction::SetDisplayName(Some("The Boss".to_owned())),
    );
    assert_eq!(names(&mut s, 0).0, Some("The Boss".to_owned()));

    act(&mut s, 0, PlayerAction::SetDisplayName(None));
    assert_eq!(names(&mut s, 0).0, None);
}

#[test]
fn no_damage_ticks_and_last_damage_are_read_and_written_for_a_mob_and_a_player() {
    let mut s = arena(&["Alice"]);
    let zombie = spawn(&mut s, "minecraft:zombie");
    let alice = entity_of(&mut s, 0);
    for entity in [zombie, alice] {
        let state = damage_state(&mut s, entity);
        assert_eq!(state.no_damage_ticks, 0);
        assert_eq!(state.max_no_damage_ticks, 20);

        edit(&mut s, entity, EntityEdit::SetNoDamageTicks(15));
        edit(&mut s, entity, EntityEdit::SetLastDamage(4.5));

        let state = damage_state(&mut s, entity);
        assert_eq!(state.no_damage_ticks, 15);
        assert_eq!(state.last_damage, 4.5);
    }
    assert!(s.warnings().is_empty());
}

#[test]
fn a_negative_no_damage_tick_count_and_a_non_living_entity_are_refused() {
    let mut s = arena(&["Alice"]);
    let zombie = spawn(&mut s, "minecraft:zombie");
    let cart = spawn(&mut s, "minecraft:minecart");

    edit(&mut s, zombie, EntityEdit::SetNoDamageTicks(-1));
    edit(&mut s, cart, EntityEdit::SetLastDamage(1.0));

    assert_eq!(s.warnings().len(), 2);
    assert!(matches!(
        s.ask(Question::Extra(ExtraQuestion::DamageState(cart))),
        Answer::NotFound
    ));
}

#[test]
fn the_collidable_flag_is_read_back_and_restored() {
    let mut s = arena(&["Alice"]);
    let (a, b) = (
        spawn(&mut s, "minecraft:cow"),
        spawn(&mut s, "minecraft:cow"),
    );
    assert!(damage_state(&mut s, a).collidable);

    edit(&mut s, a, EntityEdit::SetCollidable(false));

    assert!(!damage_state(&mut s, a).collidable);
    assert!(damage_state(&mut s, b).collidable);

    edit(&mut s, a, EntityEdit::SetCollidable(true));
    assert!(damage_state(&mut s, a).collidable);
}

#[test]
fn line_of_sight_is_blocked_by_a_wall_and_clear_in_the_open() {
    let mut s = arena(&["Alice"]);
    let zombie = spawn(&mut s, "minecraft:zombie");
    let alice = entity_of(&mut s, 0);
    let clear = |s: &mut Scene| match extra(
        s,
        ExtraQuestion::LineOfSight {
            from: alice,
            to: zombie,
        },
    ) {
        ExtraAnswer::Flag(flag) => flag,
        other => panic!("expected a flag, got {other:?}"),
    };
    assert!(clear(&mut s));

    let player = player_state(&mut s, 0).player.position;
    let zombie_at = Vec3::new(player.x + 6.0, 64.0, player.z);
    s.act(Order::Entity {
        entity: zombie,
        order: EntityOrder::Teleport(zombie_at),
    });
    for y in 63..=67 {
        for dz in -1..=1 {
            s.act(Order::Block {
                pos: BlockPos::new(player.x.floor() as i32 + 3, y, player.z.floor() as i32 + dz),
                order: BlockOrder::Set("minecraft:stone".to_owned()),
            });
        }
    }
    assert!(!clear(&mut s));
}
