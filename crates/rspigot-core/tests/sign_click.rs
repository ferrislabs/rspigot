#[path = "blocks_common/mod.rs"]
mod blocks_common;
mod common;

use blocks_common::*;
use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::events::{ClientEvent, Direction, Hand, PlayerInput};
use rspigot_core::plugins::EventKind;
use rspigot_domain::{BlockPos, Vec3};
use rspigot_entities::SoundSource;
use rspigot_nbt::{Compound, Tag};

const FRONT_SIGN: BlockPos = BlockPos::new(8, 64, 5);
const BACK_SIGN: BlockPos = BlockPos::new(8, 64, 11);
const COMMAND: &str = "/setblock ~ ~2 ~ minecraft:gold_block";

fn line(text: &str, click: Option<Compound>) -> Tag {
    let mut line = Compound::new().with("text", text);
    if let Some(click) = click {
        line.insert("click_event", Tag::Compound(click));
    }
    Tag::Compound(line)
}

fn run(command: &str) -> Compound {
    Compound::new()
        .with("action", "run_command")
        .with("command", command)
}

fn side(lines: Vec<Tag>) -> Tag {
    let mut messages = lines;
    messages.resize(4, Tag::String(String::new()));
    Tag::Compound(Compound::new().with("messages", Tag::List(messages)))
}

fn sign_data(front: Vec<Tag>, back: Vec<Tag>, allowed: bool, waxed: bool) -> Compound {
    let mut data = Compound::new()
        .with("front_text", side(front))
        .with("back_text", side(back))
        .with("is_waxed", Tag::Byte(i8::from(waxed)));
    if allowed {
        data.insert("allow_op_features", Tag::Byte(1));
    }
    data
}

fn scene_with_sign(pos: BlockPos, data: Compound) -> (Scene, Player) {
    let cells = Cells::default()
        .state(
            pos,
            BlockKind::OakSign,
            &[("rotation", "0"), ("waterlogged", "false")],
        )
        .entity(pos, "sign", data);
    let mut s = scene_of(cells, 1, 0);
    let alice = s.players[0].clone();
    console(&mut s, "gamemode survival Alice");
    alice.link.take();
    (s, alice)
}

fn click(s: &mut Scene, player: &Player, pos: BlockPos) {
    send_input(
        &mut s.server,
        player,
        PlayerInput::UseItemOn {
            hand: Hand::Main,
            pos,
            face: Direction::North,
            cursor: Vec3::new(0.5, 0.5, 0.5),
            inside_block: false,
            sequence: 1,
        },
    );
    s.tick(1);
}

fn opened_editor(events: &[ClientEvent]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, ClientEvent::OpenSignEditor { .. }))
}

fn gold_above(s: &Scene, pos: BlockPos) -> bool {
    kind_at(s, BlockPos::new(pos.x, pos.y + 2, pos.z)) == Some(BlockKind::GoldBlock)
}

#[test]
fn a_run_command_line_runs_from_the_sign_for_the_player_without_opening_the_editor() {
    let data = sign_data(vec![line("go", Some(run(COMMAND)))], vec![], true, false);
    let (mut s, alice) = scene_with_sign(FRONT_SIGN, data);
    click(&mut s, &alice, FRONT_SIGN);
    assert!(gold_above(&s, FRONT_SIGN));
    assert!(!opened_editor(&alice.link.take()));
}

#[test]
fn the_command_runs_with_the_player_as_the_executor() {
    let command = "/tag @s add signed";
    let data = sign_data(vec![line("go", Some(run(command)))], vec![], true, false);
    let (mut s, alice) = scene_with_sign(FRONT_SIGN, data);
    console(
        &mut s,
        "execute if entity @a[tag=signed] run setblock 1 70 1 minecraft:gold_block",
    );
    assert_ne!(
        kind_at(&s, BlockPos::new(1, 70, 1)),
        Some(BlockKind::GoldBlock)
    );
    click(&mut s, &alice, FRONT_SIGN);
    console(
        &mut s,
        "execute if entity @a[tag=signed] run setblock 1 70 1 minecraft:gold_block",
    );
    assert_eq!(
        kind_at(&s, BlockPos::new(1, 70, 1)),
        Some(BlockKind::GoldBlock)
    );
}

#[test]
fn the_command_has_gamemaster_permission_even_for_a_player_who_is_not_an_operator() {
    let data = sign_data(vec![line("go", Some(run(COMMAND)))], vec![], true, false);
    let (mut s, alice) = scene_with_sign(FRONT_SIGN, data);
    click(&mut s, &alice, FRONT_SIGN);
    assert!(gold_above(&s, FRONT_SIGN));
    let _ = alice;
}

#[test]
fn a_sign_without_the_op_features_flag_runs_nothing_and_says_so() {
    let data = sign_data(vec![line("go", Some(run(COMMAND)))], vec![], false, false);
    let (mut s, alice) = scene_with_sign(FRONT_SIGN, data);
    click(&mut s, &alice, FRONT_SIGN);
    assert!(!gold_above(&s, FRONT_SIGN));
    let events = alice.link.take();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, ClientEvent::SystemChat { overlay: true, .. }))
    );
    assert!(!opened_editor(&events));
}

#[test]
fn only_the_side_the_player_faces_runs_its_commands() {
    let data = sign_data(
        vec![line("front", None)],
        vec![line("back", Some(run(COMMAND)))],
        true,
        false,
    );
    let (mut s, alice) = scene_with_sign(FRONT_SIGN, data);
    click(&mut s, &alice, FRONT_SIGN);
    assert!(!gold_above(&s, FRONT_SIGN));
}

#[test]
fn the_back_text_runs_when_the_player_stands_behind_the_sign() {
    let data = sign_data(
        vec![line("front", None)],
        vec![line("back", Some(run(COMMAND)))],
        true,
        false,
    );
    let (mut s, alice) = scene_with_sign(BACK_SIGN, data);
    click(&mut s, &alice, BACK_SIGN);
    assert!(gold_above(&s, BACK_SIGN));
}

#[test]
fn a_waxed_sign_still_runs_its_command_and_plays_the_failure_sound() {
    let data = sign_data(vec![line("go", Some(run(COMMAND)))], vec![], true, true);
    let (mut s, alice) = scene_with_sign(FRONT_SIGN, data);
    click(&mut s, &alice, FRONT_SIGN);
    assert!(gold_above(&s, FRONT_SIGN));
    let events = alice.link.take();
    assert!(events.iter().any(|event| matches!(
        event,
        ClientEvent::Sound {
            sound: "minecraft:block.sign.waxed_interact_fail",
            source: SoundSource::Blocks,
            ..
        }
    )));
    assert!(!opened_editor(&events));
}

#[test]
fn a_waxed_sign_without_commands_only_plays_the_failure_sound() {
    let data = sign_data(vec![line("plain", None)], vec![], false, true);
    let (mut s, alice) = scene_with_sign(FRONT_SIGN, data);
    click(&mut s, &alice, FRONT_SIGN);
    let events = alice.link.take();
    assert!(events.iter().any(|event| matches!(
        event,
        ClientEvent::Sound {
            sound: "minecraft:block.sign.waxed_interact_fail",
            ..
        }
    )));
    assert!(!opened_editor(&events));
}

#[test]
fn a_sign_with_plain_text_still_opens_the_editor() {
    let data = sign_data(vec![line("plain", None)], vec![], false, false);
    let (mut s, alice) = scene_with_sign(FRONT_SIGN, data);
    click(&mut s, &alice, FRONT_SIGN);
    assert!(opened_editor(&alice.link.take()));
}

#[test]
fn a_line_that_is_not_plain_text_cannot_be_edited() {
    let selector = Tag::Compound(Compound::new().with("selector", "@p"));
    let data = sign_data(vec![selector], vec![], false, false);
    let (mut s, alice) = scene_with_sign(FRONT_SIGN, data);
    click(&mut s, &alice, FRONT_SIGN);
    assert!(!opened_editor(&alice.link.take()));
}

#[test]
fn a_show_dialog_line_shows_the_dialog() {
    let click_event = Compound::new()
        .with("action", "show_dialog")
        .with("dialog", "minecraft:quick_actions");
    let data = sign_data(vec![line("menu", Some(click_event))], vec![], true, false);
    let (mut s, alice) = scene_with_sign(FRONT_SIGN, data);
    click(&mut s, &alice, FRONT_SIGN);
    assert!(alice.link.take().iter().any(|event| matches!(
        event,
        ClientEvent::ShowDialogRegistry(id) if id == "minecraft:quick_actions"
    )));
}

#[test]
fn a_custom_line_reports_the_click_to_the_plugins() {
    let click_event = Compound::new()
        .with("action", "custom")
        .with("id", "shop:buy");
    let data = sign_data(vec![line("buy", Some(click_event))], vec![], true, false);
    let cells = Cells::default()
        .state(
            FRONT_SIGN,
            BlockKind::OakSign,
            &[("rotation", "0"), ("waterlogged", "false")],
        )
        .entity(FRONT_SIGN, "sign", data);
    let mut s = scene_with_observer(cells);
    let alice = s.players[0].clone();
    click(&mut s, &alice, FRONT_SIGN);
    let heard = fired_kinds(&s.plugin);
    assert!(
        heard
            .iter()
            .any(|(_, kind)| *kind == EventKind::PlayerCustomClick),
        "{heard:?}"
    );
}

fn scene_with_observer(cells: Cells) -> Scene {
    use rspigot_core::config::{GameConfig, LevelData};
    use rspigot_core::server::Server;
    use rspigot_core::status::StatusBoard;
    use std::sync::Arc;
    use std::time::Duration;
    let config = GameConfig {
        view_distance: 4,
        chunk_workers: 2,
        spawn_protection: 0,
        ..GameConfig::default()
    };
    let data = LevelData {
        spawn_mobs: false,
        day_time: 18_000,
        daylight_cycle: false,
        ..LevelData::default()
    };
    let mut server = Server::new(
        config,
        data,
        Arc::new(NoStore),
        Arc::new(cells),
        StatusBoard::new(20),
    )
    .with_rng_seed(1);
    server.wait_for_spawn(Duration::from_secs(10));
    scene_on(
        server,
        &["Alice"],
        vec![observe(1, EventKind::PlayerCustomClick)],
    )
}

#[test]
fn a_dye_applied_to_a_sign_with_a_command_also_runs_it() {
    let data = sign_data(vec![line("go", Some(run(COMMAND)))], vec![], true, false);
    let (mut s, alice) = scene_with_sign(FRONT_SIGN, data);
    console(&mut s, "give Alice minecraft:red_dye 1");
    click(&mut s, &alice, FRONT_SIGN);
    assert!(gold_above(&s, FRONT_SIGN));
}
