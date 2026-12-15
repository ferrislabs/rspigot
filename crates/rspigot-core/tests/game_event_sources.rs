mod common;
#[path = "common/screen.rs"]
mod screen;

use common::*;
use rspigot_core::events::{
    ClickInput, DigAction, Direction, Hand, Inbound, InputState, MovementAction, PlayerInput,
};
use rspigot_core::plugins::events::GenericGame;
use rspigot_core::plugins::{
    Answer, BlockOrder, EventKind, EventPayload, HandlerSpec, InventoryOrder, ItemSpec, Order,
    PlayerOrder, Question,
};
use rspigot_domain::{BlockPos, Rotation, Vec3};
use rspigot_entities::EntityKind;
use screen::{press, use_block};

const AT: BlockPos = BlockPos::new(3, 64, 3);
const POWER: BlockPos = BlockPos::new(3, 64, 2);
const SENSOR: BlockPos = BlockPos::new(3, 64, 5);
const AIM: Rotation = Rotation::new(0.0, 0.0);
const BLOCK_OPEN: &str = "minecraft:block_open";
const BLOCK_CLOSE: &str = "minecraft:block_close";
const BLOCK_ACTIVATE: &str = "minecraft:block_activate";
const BLOCK_DEACTIVATE: &str = "minecraft:block_deactivate";
const PROJECTILE_SHOOT: &str = "minecraft:projectile_shoot";
const HIT_GROUND: &str = "minecraft:hit_ground";
const SPLASH: &str = "minecraft:splash";
const SWIM: &str = "minecraft:swim";

fn watching() -> Scene {
    watching_with(Vec::new())
}

fn watching_with(mut handlers: Vec<HandlerSpec>) -> Scene {
    handlers.push(observe(1, EventKind::GenericGame));
    let mut s = scene_with(&["Alice"], handlers);
    s.tick(30);
    s
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn put(s: &mut Scene, pos: BlockPos, kind: &str, properties: &[(&str, &str)]) {
    s.act(Order::Block {
        pos,
        order: BlockOrder::SetWith {
            kind: kind.to_owned(),
            properties: properties
                .iter()
                .map(|(name, value)| ((*name).to_owned(), (*value).to_owned()))
                .collect(),
        },
    });
}

fn prop(s: &mut Scene, pos: BlockPos, name: &str) -> String {
    match s.ask(Question::Block(pos)) {
        Answer::Block(state) => state
            .properties
            .iter()
            .find(|(key, _)| key == name)
            .map(|(_, value)| value.clone())
            .unwrap_or_default(),
        other => panic!("expected a block, got {other:?}"),
    }
}

fn heard(s: &Scene, name: &str) -> Vec<GenericGame> {
    fired(&s.plugin)
        .into_iter()
        .filter_map(|event| match event.payload {
            EventPayload::GenericGame(game) if game.event == name => Some(game),
            _ => None,
        })
        .collect()
}

fn at(game: &GenericGame, pos: BlockPos) -> bool {
    game.location.position == Vec3::new(f64::from(pos.x), f64::from(pos.y), f64::from(pos.z))
}

fn by_player(game: &GenericGame) -> bool {
    game.entity
        .as_ref()
        .is_some_and(|entity| entity.kind == "minecraft:player")
}

fn power_on(s: &mut Scene) {
    put(s, POWER, "minecraft:redstone_block", &[]);
}

fn power_off(s: &mut Scene) {
    put(s, POWER, "minecraft:air", &[]);
}

fn door(s: &mut Scene, pos: BlockPos) {
    put(s, pos, "minecraft:oak_door", &[("half", "lower")]);
    put(
        s,
        pos.offset(0, 1, 0),
        "minecraft:oak_door",
        &[("half", "upper")],
    );
}

#[test]
fn a_door_opened_and_closed_by_redstone_emits_block_open_then_block_close() {
    let mut s = watching();
    door(&mut s, AT);
    power_on(&mut s);
    assert_eq!(prop(&mut s, AT, "open"), "true");
    let opened = heard(&s, BLOCK_OPEN);
    assert_eq!(opened.len(), 1);
    assert!(at(&opened[0], AT));
    assert!(opened[0].entity.is_none());
    power_off(&mut s);
    let closed = heard(&s, BLOCK_CLOSE);
    assert_eq!(closed.len(), 1);
    assert!(at(&closed[0], AT));
}

#[test]
fn a_trapdoor_and_a_fence_gate_opened_by_redstone_emit_the_same_events() {
    let mut s = watching();
    put(&mut s, AT, "minecraft:oak_trapdoor", &[]);
    put(&mut s, AT.offset(2, 0, 0), "minecraft:oak_fence_gate", &[]);
    put(&mut s, AT.offset(2, 0, -1), "minecraft:redstone_block", &[]);
    power_on(&mut s);
    let opened = heard(&s, BLOCK_OPEN);
    assert_eq!(opened.len(), 2);
    assert!(opened.iter().any(|game| at(game, AT)));
    assert!(opened.iter().any(|game| at(game, AT.offset(2, 0, 0))));
    power_off(&mut s);
    put(&mut s, AT.offset(2, 0, -1), "minecraft:air", &[]);
    assert_eq!(heard(&s, BLOCK_CLOSE).len(), 2);
}

#[test]
fn a_door_used_by_a_player_names_the_player_as_the_source() {
    let mut s = watching();
    door(&mut s, AT);
    let alice = s.players[0].clone();
    use_block(&mut s, &alice, AT);
    assert_eq!(prop(&mut s, AT, "open"), "true");
    let opened = heard(&s, BLOCK_OPEN);
    assert_eq!(opened.len(), 1);
    assert!(by_player(&opened[0]));
    use_block(&mut s, &alice, AT);
    let closed = heard(&s, BLOCK_CLOSE);
    assert_eq!(closed.len(), 1);
    assert!(by_player(&closed[0]));
}

#[test]
fn a_trapdoor_and_a_fence_gate_used_by_a_player_name_the_player_as_the_source() {
    for kind in ["minecraft:oak_trapdoor", "minecraft:oak_fence_gate"] {
        let mut s = watching();
        put(&mut s, AT, kind, &[]);
        let alice = s.players[0].clone();
        use_block(&mut s, &alice, AT);
        assert_eq!(prop(&mut s, AT, "open"), "true", "{kind}");
        let opened = heard(&s, BLOCK_OPEN);
        assert_eq!(opened.len(), 1, "{kind}");
        assert!(by_player(&opened[0]), "{kind}");
        use_block(&mut s, &alice, AT);
        let closed = heard(&s, BLOCK_CLOSE);
        assert_eq!(closed.len(), 1, "{kind}");
        assert!(by_player(&closed[0]), "{kind}");
    }
}

#[test]
fn a_door_opened_by_redstone_wakes_a_sculk_sensor_in_range() {
    let mut s = watching();
    put(&mut s, SENSOR, "minecraft:sculk_sensor", &[]);
    door(&mut s, AT);
    assert_eq!(prop(&mut s, SENSOR, "sculk_sensor_phase"), "inactive");
    power_on(&mut s);
    s.tick(10);
    assert_ne!(prop(&mut s, SENSOR, "sculk_sensor_phase"), "inactive");
}

fn lever(s: &mut Scene) {
    put(s, AT, "minecraft:stone", &[]);
    put(
        s,
        AT.offset(0, 1, 0),
        "minecraft:lever",
        &[("face", "floor"), ("facing", "north")],
    );
}

#[test]
fn a_lever_pulled_on_and_off_emits_block_activate_then_block_deactivate() {
    let mut s = watching();
    lever(&mut s);
    let alice = s.players[0].clone();
    let lever_at = AT.offset(0, 1, 0);
    use_block(&mut s, &alice, lever_at);
    let on = heard(&s, BLOCK_ACTIVATE);
    assert_eq!(on.len(), 1);
    assert!(at(&on[0], lever_at));
    assert!(by_player(&on[0]));
    use_block(&mut s, &alice, lever_at);
    let off = heard(&s, BLOCK_DEACTIVATE);
    assert_eq!(off.len(), 1);
    assert!(by_player(&off[0]));
}

#[test]
fn a_button_pressed_then_released_emits_activate_then_deactivate() {
    let mut s = watching();
    put(&mut s, AT, "minecraft:stone", &[]);
    let button = AT.offset(0, 1, 0);
    put(
        &mut s,
        button,
        "minecraft:stone_button",
        &[("face", "floor"), ("facing", "north")],
    );
    let alice = s.players[0].clone();
    use_block(&mut s, &alice, button);
    let on = heard(&s, BLOCK_ACTIVATE);
    assert_eq!(on.len(), 1);
    assert!(at(&on[0], button));
    assert!(by_player(&on[0]));
    s.tick(25);
    let off = heard(&s, BLOCK_DEACTIVATE);
    assert_eq!(off.len(), 1);
    assert!(at(&off[0], button));
}

fn step_to(s: &mut Scene, position: Vec3, on_ground: bool) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Move {
            position: Some(position),
            rotation: None,
            on_ground,
        },
    );
    s.tick(1);
}

#[test]
fn a_pressure_plate_stepped_on_and_off_emits_activate_then_deactivate() {
    let mut s = watching();
    let plate = BlockPos::new(3, 64, 0);
    put(&mut s, plate, "minecraft:stone_pressure_plate", &[]);
    step_to(&mut s, Vec3::new(3.5, 64.0, 0.5), true);
    s.tick(3);
    let on = heard(&s, BLOCK_ACTIVATE);
    assert_eq!(on.len(), 1);
    assert!(at(&on[0], plate));
    step_to(&mut s, Vec3::new(0.5, 64.0, 0.5), true);
    s.tick(25);
    let off = heard(&s, BLOCK_DEACTIVATE);
    assert_eq!(off.len(), 1);
    assert!(at(&off[0], plate));
}

fn give(s: &mut Scene, slot: i32, spec: ItemSpec) {
    let player = s.players[0].id;
    s.act(Order::Inventory {
        player,
        order: InventoryOrder::Set {
            slot,
            item: Some(spec),
        },
    });
}

fn press_use(s: &mut Scene) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItem {
            hand: Hand::Main,
            sequence: 1,
            rotation: AIM,
        },
    );
}

fn release_use(s: &mut Scene) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Dig {
            action: DigAction::ReleaseUseItem,
            pos: BlockPos::new(0, 0, 0),
            face: Direction::Down,
            sequence: 0,
        },
    );
}

fn shot_by_alice(s: &Scene) -> usize {
    heard(s, PROJECTILE_SHOOT)
        .iter()
        .filter(|game| by_player(game))
        .count()
}

#[test]
fn a_drawn_bow_emits_projectile_shoot_for_the_shooter() {
    let mut s = watching();
    give(&mut s, 0, ItemSpec::of("minecraft:bow", 1));
    give(&mut s, 9, ItemSpec::of("minecraft:arrow", 4));
    press_use(&mut s);
    s.tick(25);
    release_use(&mut s);
    s.tick(2);
    assert_eq!(shot_by_alice(&s), 1);
}

#[test]
fn a_loaded_crossbow_emits_projectile_shoot_when_it_fires() {
    let mut s = watching();
    let mut crossbow = ItemSpec::of("minecraft:crossbow", 1);
    crossbow.enchantments = vec![("minecraft:quick_charge".to_owned(), 3)];
    give(&mut s, 0, crossbow);
    give(&mut s, 9, ItemSpec::of("minecraft:arrow", 4));
    press_use(&mut s);
    s.tick(11);
    release_use(&mut s);
    assert_eq!(shot_by_alice(&s), 0);
    press_use(&mut s);
    s.tick(2);
    assert_eq!(shot_by_alice(&s), 1);
}

#[test]
fn a_thrown_snowball_emits_projectile_shoot() {
    let mut s = watching();
    give(&mut s, 0, ItemSpec::of("minecraft:snowball", 4));
    press_use(&mut s);
    s.tick(2);
    assert_eq!(shot_by_alice(&s), 1);
}

#[test]
fn a_thrown_trident_emits_projectile_shoot() {
    let mut s = watching();
    give(&mut s, 0, ItemSpec::of("minecraft:trident", 1));
    press_use(&mut s);
    s.tick(12);
    release_use(&mut s);
    s.tick(2);
    assert_eq!(shot_by_alice(&s), 1);
}

#[test]
fn a_projectile_announces_its_shot_only_once() {
    let mut s = watching();
    give(&mut s, 0, ItemSpec::of("minecraft:snowball", 4));
    press_use(&mut s);
    s.tick(20);
    assert_eq!(heard(&s, PROJECTILE_SHOOT).len(), 1);
}

fn fall(s: &mut Scene, from: f64, to: f64) {
    let mut y = 64.0;
    while from - y > 6.0 {
        y += 6.0;
        step_to(s, Vec3::new(0.5, y, 0.5), false);
    }
    step_to(s, Vec3::new(0.5, from, 0.5), false);
    let mut y = from;
    while y - 1.0 > to {
        y -= 1.0;
        step_to(s, Vec3::new(0.5, y, 0.5), false);
    }
    step_to(s, Vec3::new(0.5, to, 0.5), true);
}

fn sneak(s: &mut Scene) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Input(InputState {
            shift: true,
            ..InputState::default()
        }),
    );
}

#[test]
fn a_player_landing_from_a_fall_emits_hit_ground() {
    let mut s = watching();
    fall(&mut s, 74.0, 64.0);
    let landed = heard(&s, HIT_GROUND);
    assert_eq!(landed.len(), 1);
    assert!(by_player(&landed[0]));
}

#[test]
fn a_player_that_never_fell_emits_no_hit_ground() {
    let mut s = watching();
    step_to(&mut s, Vec3::new(1.5, 64.0, 0.5), true);
    step_to(&mut s, Vec3::new(2.5, 64.0, 0.5), true);
    assert!(heard(&s, HIT_GROUND).is_empty());
}

#[test]
fn a_sneaking_landing_is_announced_but_does_not_wake_a_sensor() {
    let mut s = watching();
    put(
        &mut s,
        BlockPos::new(1, 64, 0),
        "minecraft:sculk_sensor",
        &[],
    );
    sneak(&mut s);
    fall(&mut s, 67.0, 64.0);
    s.tick(10);
    assert_eq!(heard(&s, HIT_GROUND).len(), 1);
    assert_eq!(
        prop(&mut s, BlockPos::new(1, 64, 0), "sculk_sensor_phase"),
        "inactive"
    );
}

#[test]
fn a_standing_landing_wakes_a_sensor_next_to_it() {
    let mut s = watching();
    put(
        &mut s,
        BlockPos::new(1, 64, 0),
        "minecraft:sculk_sensor",
        &[],
    );
    fall(&mut s, 74.0, 64.0);
    s.tick(10);
    assert_ne!(
        prop(&mut s, BlockPos::new(1, 64, 0), "sculk_sensor_phase"),
        "inactive"
    );
}

#[test]
fn a_mob_landing_from_a_fall_emits_hit_ground() {
    let mut s = watching();
    console(&mut s, "summon minecraft:cow 8.5 74 8.5");
    s.tick(40);
    let landed = heard(&s, HIT_GROUND);
    assert!(
        landed.iter().any(|game| game
            .entity
            .as_ref()
            .is_some_and(|entity| entity.kind == "minecraft:cow")),
        "{landed:?}"
    );
}

fn pool(s: &mut Scene) {
    for x in 6..=10 {
        for z in 6..=10 {
            put(s, BlockPos::new(x, 63, z), "minecraft:water", &[]);
        }
    }
}

#[test]
fn a_mob_entering_water_emits_splash() {
    let mut s = watching();
    pool(&mut s);
    console(&mut s, "summon minecraft:cow 8.5 70 8.5");
    s.tick(40);
    let splashed = heard(&s, SPLASH);
    assert!(
        splashed.iter().any(|game| game
            .entity
            .as_ref()
            .is_some_and(|entity| entity.kind == "minecraft:cow")),
        "{splashed:?}"
    );
}

#[test]
fn a_mob_spawned_inside_water_does_not_splash() {
    let mut s = watching();
    pool(&mut s);
    console(&mut s, "summon minecraft:cow 8.5 63 8.5 {NoAI:1b}");
    s.tick(10);
    assert!(heard(&s, SPLASH).is_empty());
}

#[test]
fn a_player_entering_water_emits_splash() {
    let mut s = watching();
    pool(&mut s);
    step_to(&mut s, Vec3::new(5.5, 64.0, 8.5), true);
    step_to(&mut s, Vec3::new(6.5, 63.5, 8.5), false);
    let splashed = heard(&s, SPLASH);
    assert_eq!(splashed.len(), 1);
    assert!(by_player(&splashed[0]));
}

#[test]
fn a_player_swimming_in_water_emits_swim() {
    let mut s = watching();
    pool(&mut s);
    step_to(&mut s, Vec3::new(5.5, 64.0, 8.5), true);
    let mut x = 6.5;
    step_to(&mut s, Vec3::new(x, 63.5, 8.5), false);
    for _ in 0..8 {
        x += 0.3;
        step_to(&mut s, Vec3::new(x, 63.5, 8.5), false);
    }
    let swum = heard(&s, SWIM);
    assert!(!swum.is_empty());
    assert!(swum.iter().all(by_player));
}

#[test]
fn a_player_walking_on_dry_ground_emits_no_swim() {
    let mut s = watching();
    for step in 1..=6 {
        step_to(
            &mut s,
            Vec3::new(0.5 + f64::from(step) * 0.3, 64.0, 0.5),
            true,
        );
    }
    assert!(heard(&s, SWIM).is_empty());
}

const STEP: &str = "minecraft:step";

fn steps_of(s: &Scene, kind: &str) -> usize {
    heard(s, STEP)
        .iter()
        .filter(|game| {
            game.entity
                .as_ref()
                .is_some_and(|entity| entity.kind == kind)
        })
        .count()
}

fn cow_at(s: &Scene) -> Vec3 {
    s.server.entities_of(rspigot_entities::EntityKind::Cow)[0].position
}

#[test]
fn a_walking_mob_emits_step_once_per_scaled_block_walked() {
    let mut s = watching();
    console(
        &mut s,
        "summon minecraft:cow 2.5 64 8.5 {Motion:[0.9d,0.0d,0.0d]}",
    );
    let mut last = cow_at(&s);
    let mut scaled = 0.0;
    for _ in 0..30 {
        s.tick(1);
        let now = cow_at(&s);
        scaled += ((now.x - last.x).powi(2) + (now.z - last.z).powi(2)).sqrt() * 0.6;
        last = now;
    }
    assert!(scaled >= 1.0, "{scaled}");
    assert!(steps_of(&s, "minecraft:cow") >= 1);
}

#[test]
fn a_mob_standing_still_emits_no_step() {
    let mut s = watching();
    console(&mut s, "summon minecraft:cow 2.5 64 8.5 {NoAI:1b}");
    s.tick(40);
    assert_eq!(steps_of(&s, "minecraft:cow"), 0);
}

#[test]
fn a_mob_moving_through_the_air_emits_no_step() {
    let mut s = watching();
    console(
        &mut s,
        "summon minecraft:cow 2.5 70 8.5 {NoGravity:1b,Motion:[0.9d,0.0d,0.0d]}",
    );
    s.tick(10);
    assert!(cow_at(&s).x > 4.0);
    assert_eq!(steps_of(&s, "minecraft:cow"), 0);
}

#[test]
fn a_mob_walking_on_wool_does_not_wake_a_sensor_but_one_on_stone_does() {
    for (floor, wakes) in [("minecraft:white_wool", false), ("minecraft:stone", true)] {
        let mut s = watching();
        for x in 1..=12 {
            for z in 7..=9 {
                put(&mut s, BlockPos::new(x, 63, z), floor, &[]);
            }
        }
        let sensor = BlockPos::new(6, 64, 11);
        put(&mut s, sensor, "minecraft:sculk_sensor", &[]);
        console(
            &mut s,
            "summon minecraft:cow 2.5 64 8.5 {Motion:[0.9d,0.0d,0.0d]}",
        );
        s.tick(30);
        let phase = prop(&mut s, sensor, "sculk_sensor_phase");
        assert_eq!(phase != "inactive", wakes, "{floor}");
    }
}

#[test]
fn a_standing_player_walking_emits_step() {
    let mut s = watching();
    for step in 1..=8 {
        step_to(
            &mut s,
            Vec3::new(0.5 + f64::from(step) * 0.5, 64.0, 0.5),
            true,
        );
    }
    assert!(!heard(&s, STEP).is_empty());
}

#[test]
fn a_player_walking_on_wool_does_not_wake_a_sensor() {
    let mut s = watching();
    for x in 0..=6 {
        put(&mut s, BlockPos::new(x, 63, 0), "minecraft:white_wool", &[]);
    }
    let sensor = BlockPos::new(3, 64, 2);
    put(&mut s, sensor, "minecraft:sculk_sensor", &[]);
    for step in 1..=10 {
        step_to(
            &mut s,
            Vec3::new(0.5 + f64::from(step) * 0.5, 64.0, 0.5),
            true,
        );
    }
    s.tick(10);
    assert_eq!(prop(&mut s, sensor, "sculk_sensor_phase"), "inactive");
}

#[test]
fn a_flying_bat_emits_flap_every_tenth_tick() {
    let mut s = watching();
    console(&mut s, "summon minecraft:bat 8.5 70 8.5 {BatFlags:0b}");
    s.tick(35);
    let flaps = heard(&s, "minecraft:flap");
    assert!(flaps.len() >= 3, "{}", flaps.len());
    assert!(flaps.iter().all(|game| {
        game.entity
            .as_ref()
            .is_some_and(|entity| entity.kind == "minecraft:bat")
    }));
}

#[test]
fn a_resting_bat_emits_no_flap() {
    let mut s = watching();
    console(
        &mut s,
        "summon minecraft:bat 8.5 70 8.5 {BatFlags:1b,NoAI:1b}",
    );
    s.tick(35);
    assert!(heard(&s, "minecraft:flap").is_empty());
}

#[test]
fn a_gliding_player_emits_elytra_glide_every_tenth_tick() {
    let mut s = watching();
    give(&mut s, 38, ItemSpec::of("minecraft:elytra", 1));
    step_to(&mut s, Vec3::new(0.5, 70.0, 0.5), false);
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Movement(MovementAction::StartFallFlying),
    );
    s.tick(25);
    let glides = heard(&s, "minecraft:elytra_glide");
    assert_eq!(glides.len(), 2);
    assert!(glides.iter().all(by_player));
}

#[test]
fn a_player_who_does_not_glide_emits_no_elytra_glide() {
    let mut s = watching();
    give(&mut s, 38, ItemSpec::of("minecraft:elytra", 1));
    step_to(&mut s, Vec3::new(0.5, 70.0, 0.5), false);
    s.tick(25);
    assert!(heard(&s, "minecraft:elytra_glide").is_empty());
}

const HOTBAR_ZERO_MENU_SLOT: i16 = 36;
const CHEST_MENU_SLOT: i16 = 6;
const EQUIP: &str = "minecraft:equip";
const UNEQUIP: &str = "minecraft:unequip";

fn click_slot(s: &mut Scene, slot: i16, input: ClickInput) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::ContainerClick(press(slot, 0, input)),
    );
    s.tick(1);
}

#[test]
fn shift_clicking_armor_in_the_inventory_emits_equip() {
    let mut s = watching();
    give(&mut s, 0, ItemSpec::of("minecraft:iron_chestplate", 1));
    click_slot(&mut s, HOTBAR_ZERO_MENU_SLOT, ClickInput::QuickMove);
    let equipped = heard(&s, EQUIP);
    assert_eq!(equipped.len(), 1);
    assert!(by_player(&equipped[0]));
    assert!(heard(&s, UNEQUIP).is_empty());
}

#[test]
fn taking_worn_armor_out_of_the_inventory_emits_unequip() {
    let mut s = watching();
    give(&mut s, 38, ItemSpec::of("minecraft:iron_chestplate", 1));
    assert_eq!(heard(&s, EQUIP).len(), 1);
    click_slot(&mut s, CHEST_MENU_SLOT, ClickInput::QuickMove);
    let removed = heard(&s, UNEQUIP);
    assert_eq!(removed.len(), 1);
    assert!(by_player(&removed[0]));
}

#[test]
fn moving_a_stone_between_slots_emits_no_equip_event() {
    let mut s = watching();
    give(&mut s, 0, ItemSpec::of("minecraft:stone", 1));
    click_slot(&mut s, HOTBAR_ZERO_MENU_SLOT, ClickInput::QuickMove);
    assert!(heard(&s, EQUIP).is_empty());
    assert!(heard(&s, UNEQUIP).is_empty());
}

const ITEM_START: &str = "minecraft:item_interact_start";
const ITEM_FINISH: &str = "minecraft:item_interact_finish";

fn hungry(s: &mut Scene) {
    let alice = s.players[0].clone();
    s.act(to(&alice, PlayerOrder::SetFoodLevel(10)));
}

#[test]
fn eating_emits_item_interact_start_then_finish() {
    let mut s = watching();
    hungry(&mut s);
    give(&mut s, 0, ItemSpec::of("minecraft:bread", 2));
    press_use(&mut s);
    s.tick(1);
    let started = heard(&s, ITEM_START);
    assert_eq!(started.len(), 1);
    assert!(by_player(&started[0]));
    assert!(heard(&s, ITEM_FINISH).is_empty());
    s.tick(40);
    let finished = heard(&s, ITEM_FINISH);
    assert_eq!(finished.len(), 1);
    assert!(by_player(&finished[0]));
}

#[test]
fn drawing_and_releasing_a_bow_emits_item_interact_start_then_finish() {
    let mut s = watching();
    give(&mut s, 0, ItemSpec::of("minecraft:bow", 1));
    give(&mut s, 9, ItemSpec::of("minecraft:arrow", 4));
    press_use(&mut s);
    s.tick(5);
    assert_eq!(heard(&s, ITEM_START).len(), 1);
    assert!(heard(&s, ITEM_FINISH).is_empty());
    release_use(&mut s);
    s.tick(2);
    assert_eq!(heard(&s, ITEM_FINISH).len(), 1);
}

#[test]
fn raising_and_lowering_a_shield_emits_item_interact_start_then_finish() {
    let mut s = watching();
    give(&mut s, 0, ItemSpec::of("minecraft:shield", 1));
    press_use(&mut s);
    s.tick(2);
    assert_eq!(heard(&s, ITEM_START).len(), 1);
    release_use(&mut s);
    s.tick(2);
    assert_eq!(heard(&s, ITEM_FINISH).len(), 1);
}

#[test]
fn using_an_item_that_starts_no_use_emits_no_item_interact() {
    let mut s = watching();
    give(&mut s, 0, ItemSpec::of("minecraft:stone", 2));
    press_use(&mut s);
    s.tick(5);
    assert!(heard(&s, ITEM_START).is_empty());
    assert!(heard(&s, ITEM_FINISH).is_empty());
}

const PROJECTILE_LAND: &str = "minecraft:projectile_land";

fn lands_of(s: &Scene, kind: &str) -> usize {
    heard(s, PROJECTILE_LAND)
        .iter()
        .filter(|game| {
            game.entity
                .as_ref()
                .is_some_and(|entity| entity.kind == kind)
        })
        .count()
}

#[test]
fn a_fireball_hitting_a_block_emits_projectile_land() {
    let mut s = watching();
    console(
        &mut s,
        "summon minecraft:fireball 8.5 67 8.5 {Motion:[0.0d,-1.0d,0.0d]}",
    );
    s.tick(10);
    assert_eq!(lands_of(&s, "minecraft:fireball"), 1);
}

#[test]
fn a_wind_charge_hitting_a_block_emits_projectile_land() {
    let mut s = watching();
    console(
        &mut s,
        "summon minecraft:wind_charge 8.5 67 8.5 {Motion:[0.0d,-1.0d,0.0d]}",
    );
    s.tick(10);
    assert_eq!(lands_of(&s, "minecraft:wind_charge"), 1);
}

fn kind_heard(s: &Scene, name: &str, kind: &str) -> usize {
    heard(s, name)
        .iter()
        .filter(|game| {
            game.entity
                .as_ref()
                .is_some_and(|entity| entity.kind == kind)
        })
        .count()
}

fn interact_with(s: &mut Scene, kind: EntityKind) {
    let target = s.server.entities_of(kind)[0].id;
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Interact {
            target,
            hand: Hand::Main,
            sneaking: false,
            location: Vec3::ZERO,
        },
    );
    s.tick(2);
}

#[test]
fn feeding_an_animal_emits_entity_interact_naming_the_player() {
    let mut s = watching();
    console(&mut s, "summon minecraft:cow 1.5 64 3.5 {NoAI:1b}");
    give(&mut s, 0, ItemSpec::of("minecraft:wheat", 4));
    interact_with(&mut s, EntityKind::Cow);
    let touched = heard(&s, "minecraft:entity_interact");
    assert_eq!(touched.len(), 1);
    assert!(by_player(&touched[0]));
}

#[test]
fn an_interaction_the_mob_ignores_emits_no_entity_interact() {
    let mut s = watching();
    console(&mut s, "summon minecraft:cow 1.5 64 3.5 {NoAI:1b}");
    give(&mut s, 0, ItemSpec::of("minecraft:stone", 1));
    interact_with(&mut s, EntityKind::Cow);
    assert!(heard(&s, "minecraft:entity_interact").is_empty());
}

#[test]
fn shearing_a_sheep_emits_shear_naming_the_player() {
    let mut s = watching();
    console(&mut s, "summon minecraft:sheep 1.5 64 3.5 {NoAI:1b}");
    give(&mut s, 0, ItemSpec::of("minecraft:shears", 1));
    interact_with(&mut s, EntityKind::Sheep);
    let sheared = heard(&s, "minecraft:shear");
    assert_eq!(sheared.len(), 1);
    assert!(by_player(&sheared[0]));
}

#[test]
fn shearing_a_snow_golem_emits_shear() {
    let mut s = watching();
    console(&mut s, "summon minecraft:snow_golem 1.5 64 3.5 {NoAI:1b}");
    give(&mut s, 0, ItemSpec::of("minecraft:shears", 1));
    interact_with(&mut s, EntityKind::SnowGolem);
    assert_eq!(heard(&s, "minecraft:shear").len(), 1);
}

#[test]
fn a_sheep_already_sheared_emits_no_second_shear() {
    let mut s = watching();
    console(&mut s, "summon minecraft:sheep 1.5 64 3.5 {NoAI:1b}");
    give(&mut s, 0, ItemSpec::of("minecraft:shears", 1));
    interact_with(&mut s, EntityKind::Sheep);
    interact_with(&mut s, EntityKind::Sheep);
    assert_eq!(heard(&s, "minecraft:shear").len(), 1);
}

#[test]
fn an_enderman_hurt_by_water_emits_teleport() {
    let mut s = watching();
    pool(&mut s);
    console(&mut s, "summon minecraft:enderman 8.5 63 8.5");
    s.tick(30);
    assert!(kind_heard(&s, "minecraft:teleport", "minecraft:enderman") >= 1);
}

#[test]
fn an_enderman_on_dry_ground_with_no_ai_emits_no_teleport() {
    let mut s = watching();
    console(&mut s, "summon minecraft:enderman 8.5 64 8.5 {NoAI:1b}");
    s.tick(30);
    assert!(heard(&s, "minecraft:teleport").is_empty());
}

#[test]
fn a_wolf_shaking_itself_dry_emits_entity_action() {
    let mut s = watching();
    pool(&mut s);
    console(&mut s, "summon minecraft:wolf 8.5 63.2 8.5");
    s.tick(5);
    for x in 6..=10 {
        for z in 6..=10 {
            put(&mut s, BlockPos::new(x, 63, z), "minecraft:air", &[]);
        }
    }
    s.tick(30);
    assert!(kind_heard(&s, "minecraft:entity_action", "minecraft:wolf") >= 1);
}
