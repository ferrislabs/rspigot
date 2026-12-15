mod common;

use common::*;
use rspigot_core::events::{Inbound, PlayerInput};
use rspigot_domain::Vec3;

const POWDER_SNOW: &str = "minecraft:adventure/walk_on_powder_snow_with_leather_boots";
const DISTRACT_PIGLIN: &str = "minecraft:nether/distract_piglin";
const LOCATION_PERIOD: u32 = 21;
const PIGLIN_PATIENCE: u32 = 600;

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn done(s: &Scene, advancement: &str) -> bool {
    s.server
        .done_advancements(s.players[0].id)
        .contains(&advancement)
}

fn uuid_nbt(uuid: uuid::Uuid) -> String {
    let bits = uuid.as_u128();
    format!(
        "[I;{},{},{},{}]",
        (bits >> 96) as u32 as i32,
        (bits >> 64) as u32 as i32,
        (bits >> 32) as u32 as i32,
        bits as u32 as i32
    )
}

fn stand_on(block: &str, boots: &str) -> Scene {
    let mut s = scene(&["Alice"]);
    s.tick(40);
    console(&mut s, &format!("setblock 0 63 0 {block}"));
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Move {
            position: Some(Vec3::new(0.5, 64.0, 0.5)),
            rotation: None,
            on_ground: true,
        },
    );
    console(
        &mut s,
        &format!("item replace entity Alice armor.feet with {boots}"),
    );
    s.tick(LOCATION_PERIOD);
    s
}

#[test]
fn leather_boots_on_powder_snow_complete_the_advancement() {
    let s = stand_on("minecraft:powder_snow", "minecraft:leather_boots");
    assert!(done(&s, POWDER_SNOW));
}

#[test]
fn leather_boots_on_stone_complete_nothing() {
    let s = stand_on("minecraft:stone", "minecraft:leather_boots");
    assert!(!done(&s, POWDER_SNOW));
}

#[test]
fn other_boots_on_powder_snow_complete_nothing() {
    let s = stand_on("minecraft:powder_snow", "minecraft:iron_boots");
    assert!(!done(&s, POWDER_SNOW));
}

fn distract_with(armor: Option<&str>) -> bool {
    let mut s = scene(&["Alice"]);
    s.tick(40);
    if let Some(armor) = armor {
        console(
            &mut s,
            &format!("item replace entity Alice armor.chest with {armor}"),
        );
    }
    console(&mut s, "summon minecraft:piglin 3.5 64 0.5 {IsBaby:0b}");
    let thrower = uuid_nbt(s.players[0].id.0);
    console(
        &mut s,
        &format!(
            "summon minecraft:item 3.5 64 0.5 {{Item:{{id:\"minecraft:gold_ingot\",count:1}},Thrower:{thrower},PickupDelay:0s}}"
        ),
    );
    for _ in 0..PIGLIN_PATIENCE {
        s.tick(1);
        if done(&s, DISTRACT_PIGLIN) {
            break;
        }
    }
    done(&s, DISTRACT_PIGLIN)
}

#[test]
fn a_piglin_is_distracted_when_the_player_wears_no_gold() {
    assert!(distract_with(None));
}

#[test]
fn a_piglin_is_distracted_when_the_player_wears_other_armor() {
    assert!(distract_with(Some("minecraft:iron_chestplate")));
}
