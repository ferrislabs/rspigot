mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::{ClientEvent, DigAction, Direction, Hand, Inbound, PlayerInput};
use rspigot_core::ports::ChunkGenerator;
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::{BlockEntity, ChunkColumn};
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, BlockStateId, ChunkPos, Identifier, Vec3};
use rspigot_entities::EntityKind as Kind;
use rspigot_nbt::{Compound, Tag};

const CAKE: BlockPos = BlockPos::new(9, 64, 8);
const POT: BlockPos = BlockPos::new(9, 64, 10);
const USED: i32 = 2;
const PUMPKIN: BlockPos = BlockPos::new(11, 64, 11);
const SENSOR: BlockPos = BlockPos::new(14, 64, 11);
const EGG: BlockPos = BlockPos::new(7, 64, 8);
const NOTE: BlockPos = BlockPos::new(11, 64, 8);

struct Meadow(Vec<(BlockPos, BlockStateId)>, Vec<(BlockPos, &'static str)>);

const SHERD_PAIR: [&str; 4] = [
    "minecraft:brick",
    "minecraft:angler_pottery_sherd",
    "minecraft:archer_pottery_sherd",
    "minecraft:arms_up_pottery_sherd",
];

impl ChunkGenerator for Meadow {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        let biome = rspigot_data::registries::biome_id("minecraft:plains").unwrap();
        let mut chunk = ChunkColumn::empty(pos, dimension.height, BiomeId(biome));
        for x in 0..16 {
            for z in 0..16 {
                for y in 60..=63 {
                    chunk.set_block(
                        BlockPos::new(pos.min_block_x() + x, y, pos.min_block_z() + z),
                        BlockKind::Stone.default_state(),
                    );
                }
            }
        }
        for (at, state) in &self.0 {
            if at.chunk() == pos {
                chunk.set_block(*at, *state);
            }
        }
        for (at, name) in &self.1 {
            if at.chunk() == pos {
                let mut data = Compound::new();
                if *name == "decorated_pot" {
                    data.insert(
                        "sherds",
                        Tag::List(
                            SHERD_PAIR
                                .iter()
                                .map(|item| Tag::String((*item).to_owned()))
                                .collect(),
                        ),
                    );
                }
                chunk.set_block_entity(BlockEntity {
                    pos: *at,
                    kind: Identifier::minecraft(name),
                    data,
                });
            }
        }
        chunk
    }

    fn spawn_point(&self, _: &Dimension) -> Vec3 {
        Vec3::new(8.5, 64.0, 9.5)
    }
}

fn meadow(blocks: Vec<(BlockPos, BlockStateId)>) -> Scene {
    meadow_with(blocks, Vec::new())
}

fn meadow_with(
    blocks: Vec<(BlockPos, BlockStateId)>,
    entities: Vec<(BlockPos, &'static str)>,
) -> Scene {
    let config = GameConfig {
        view_distance: 3,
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
        Arc::new(Meadow(blocks, entities)),
        StatusBoard::new(20),
    )
    .with_rng_seed(7);
    server.wait_for_spawn(Duration::from_secs(10));
    let mut s = scene_on(server, &["Alice"], Vec::new());
    s.tick(30);
    s
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn use_on(s: &mut Scene, pos: BlockPos, face: Direction, cursor: Vec3) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItemOn {
            hand: Hand::Main,
            pos,
            face,
            cursor,
            inside_block: false,
            sequence: 1,
        },
    );
    s.tick(1);
}

fn click_top(s: &mut Scene, pos: BlockPos) {
    use_on(s, pos, Direction::Up, Vec3::new(0.5, 1.0, 0.5));
}

fn kind_at(s: &Scene, pos: BlockPos) -> Option<BlockKind> {
    s.server.block_state_at(pos).and_then(|state| state.kind())
}

fn slot_items(events: &[ClientEvent]) -> Vec<(String, u8)> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::InventorySlot {
                stack: Some(stack), ..
            } => Some(stack),
            _ => None,
        })
        .map(|stack| {
            let name = stack.item.kind().map_or("unknown", |kind| kind.name());
            (name.to_owned(), stack.count.get())
        })
        .collect()
}

fn stat(s: &mut Scene, kind: i32, name: &str, registry: &str) -> i32 {
    let id =
        rspigot_data::registries::static_index(registry, name).expect("a registered stat") as i32;
    let alice = s.players[0].clone();
    alice.link.take();
    send_input(&mut s.server, &alice, PlayerInput::RequestStats);
    alice
        .link
        .take()
        .into_iter()
        .find_map(|event| match event {
            ClientEvent::Stats(entries) => Some(entries),
            _ => None,
        })
        .expect("the stats were sent")
        .iter()
        .find(|(k, value, _)| (*k, *value) == (kind, id))
        .map_or(0, |entry| entry.2)
}

fn used(s: &mut Scene, item: &str) -> i32 {
    stat(s, USED, item, "minecraft:item")
}

fn items_on_ground(s: &Scene) -> usize {
    s.server.entities_of(Kind::Item).len()
}

fn has_sound(events: &[ClientEvent], wanted: &str) -> bool {
    events
        .iter()
        .any(|event| matches!(event, ClientEvent::Sound { sound, .. } if *sound == wanted))
}

fn cake() -> Vec<(BlockPos, BlockStateId)> {
    vec![
        (CAKE, BlockKind::Cake.default_state()),
        (POT, BlockKind::FlowerPot.default_state()),
    ]
}

#[test]
fn a_candle_placed_on_an_uneaten_cake_makes_a_candle_cake_and_is_used_up() {
    let mut s = meadow(cake());
    console(&mut s, "give Alice minecraft:red_candle 1");
    s.tick(1);
    let alice = s.players[0].clone();
    alice.link.take();
    click_top(&mut s, CAKE);
    assert_eq!(kind_at(&s, CAKE), Some(BlockKind::RedCandleCake));
    assert!(has_sound(
        &alice.link.take(),
        "minecraft:block.cake.add_candle"
    ));
    assert_eq!(used(&mut s, "minecraft:red_candle"), 1);
}

#[test]
fn a_candle_is_not_placed_on_a_bitten_cake() {
    let bitten = BlockKind::Cake
        .default_state()
        .with_property("bites", "1")
        .unwrap();
    let mut s = meadow(vec![(CAKE, bitten)]);
    console(&mut s, "give Alice minecraft:candle 1");
    s.tick(1);
    click_top(&mut s, CAKE);
    assert_eq!(kind_at(&s, CAKE), Some(BlockKind::Cake));
}

#[test]
fn eating_a_candle_cake_drops_the_candle_and_leaves_a_cake_with_one_bite() {
    let candle_cake = BlockKind::BlueCandleCake.default_state();
    let mut s = meadow(vec![(CAKE, candle_cake)]);
    console(&mut s, "gamemode creative Alice");
    s.tick(1);
    click_top(&mut s, CAKE);
    let state = s.server.block_state_at(CAKE).unwrap();
    assert_eq!(state.kind(), Some(BlockKind::Cake));
    assert_eq!(state.property("bites"), Some("1"));
    assert_eq!(items_on_ground(&s), 1);
}

#[test]
fn a_full_player_does_not_eat_a_candle_cake() {
    let mut s = meadow(vec![(CAKE, BlockKind::BlueCandleCake.default_state())]);
    click_top(&mut s, CAKE);
    assert_eq!(kind_at(&s, CAKE), Some(BlockKind::BlueCandleCake));
    assert_eq!(items_on_ground(&s), 0);
}

#[test]
fn an_empty_hand_takes_the_plant_out_of_a_flower_pot() {
    let potted = BlockKind::PottedDandelion.default_state();
    let mut s = meadow(vec![(POT, potted)]);
    let alice = s.players[0].clone();
    alice.link.take();
    click_top(&mut s, POT);
    assert_eq!(kind_at(&s, POT), Some(BlockKind::FlowerPot));
    assert_eq!(
        slot_items(&alice.link.take()),
        vec![("minecraft:dandelion".to_owned(), 1)]
    );
}

#[test]
fn the_flowering_azalea_comes_back_as_its_item() {
    let potted = BlockKind::PottedFloweringAzaleaBush.default_state();
    let mut s = meadow(vec![(POT, potted)]);
    let alice = s.players[0].clone();
    alice.link.take();
    click_top(&mut s, POT);
    assert_eq!(
        slot_items(&alice.link.take()),
        vec![("minecraft:flowering_azalea".to_owned(), 1)]
    );
}

fn note_of(s: &Scene) -> Option<String> {
    s.server
        .block_state_at(NOTE)
        .and_then(|state| state.property("note").map(str::to_owned))
}

#[test]
fn a_head_clicked_on_top_of_a_note_block_is_placed_and_the_note_is_kept() {
    let mut s = meadow(vec![(NOTE, BlockKind::NoteBlock.default_state())]);
    console(&mut s, "give Alice minecraft:zombie_head 1");
    s.tick(1);
    click_top(&mut s, NOTE);
    assert_eq!(note_of(&s).as_deref(), Some("0"));
    assert_eq!(
        kind_at(&s, BlockPos::new(NOTE.x, NOTE.y + 1, NOTE.z)),
        Some(BlockKind::ZombieHead)
    );
}

#[test]
fn a_head_clicked_on_the_side_of_a_note_block_still_tunes_it() {
    let mut s = meadow(vec![(NOTE, BlockKind::NoteBlock.default_state())]);
    console(&mut s, "give Alice minecraft:zombie_head 1");
    s.tick(1);
    use_on(&mut s, NOTE, Direction::North, Vec3::new(0.5, 0.5, 0.0));
    assert_eq!(note_of(&s).as_deref(), Some("1"));
}

#[test]
fn an_empty_hand_on_top_of_a_note_block_tunes_it() {
    let mut s = meadow(vec![(NOTE, BlockKind::NoteBlock.default_state())]);
    click_top(&mut s, NOTE);
    assert_eq!(note_of(&s).as_deref(), Some("1"));
}

fn sensor_phase(s: &Scene) -> Option<String> {
    s.server
        .block_state_at(SENSOR)
        .and_then(|state| state.property("sculk_sensor_phase").map(str::to_owned))
}

fn carving_scene() -> Scene {
    meadow_with(
        vec![
            (PUMPKIN, BlockKind::Pumpkin.default_state()),
            (SENSOR, BlockKind::SculkSensor.default_state()),
        ],
        vec![(SENSOR, "sculk_sensor")],
    )
}

#[test]
fn carving_a_pumpkin_plays_the_carve_sound_counts_the_shears_and_emits_shear() {
    let mut s = carving_scene();
    console(&mut s, "give Alice minecraft:shears 1");
    s.tick(1);
    let alice = s.players[0].clone();
    alice.link.take();
    assert_eq!(sensor_phase(&s).as_deref(), Some("inactive"));
    use_on(&mut s, PUMPKIN, Direction::North, Vec3::new(0.5, 0.5, 0.0));
    assert_eq!(kind_at(&s, PUMPKIN), Some(BlockKind::CarvedPumpkin));
    assert!(has_sound(
        &alice.link.take(),
        "minecraft:block.pumpkin.carve"
    ));
    assert_eq!(used(&mut s, "minecraft:shears"), 1);
    s.tick(10);
    assert_eq!(sensor_phase(&s).as_deref(), Some("active"));
}

#[test]
fn a_pumpkin_clicked_without_shears_is_left_alone() {
    let mut s = carving_scene();
    use_on(&mut s, PUMPKIN, Direction::North, Vec3::new(0.5, 0.5, 0.0));
    assert_eq!(kind_at(&s, PUMPKIN), Some(BlockKind::Pumpkin));
    assert_eq!(sensor_phase(&s).as_deref(), Some("inactive"));
}

fn egg_scene() -> Scene {
    meadow(vec![(EGG, BlockKind::DragonEgg.default_state())])
}

fn egg_cells(s: &Scene) -> Vec<BlockPos> {
    let mut found = Vec::new();
    for x in -20..30 {
        for z in -20..30 {
            for y in 56..80 {
                let at = BlockPos::new(x, y, z);
                if kind_at(s, at) == Some(BlockKind::DragonEgg) {
                    found.push(at);
                }
            }
        }
    }
    found
}

#[test]
fn a_dragon_egg_lands_on_a_block_and_sends_level_event_2015_with_the_packed_offset() {
    let mut s = egg_scene();
    let alice = s.players[0].clone();
    alice.link.take();
    click_top(&mut s, EGG);
    let found = egg_cells(&s);
    assert_eq!(found.len(), 1);
    let target = found[0];
    assert_ne!(target, EGG);
    assert_eq!(target.y, 64);
    let wanted = ((target.x - EGG.x + 16) & 255) << 16
        | ((target.y - EGG.y + 8) & 255) << 8
        | ((target.z - EGG.z + 16) & 255);
    let events = alice.link.take();
    assert!(events.iter().any(|event| matches!(
        event,
        ClientEvent::LevelEvent { event: 2015, pos, data } if *pos == EGG && *data == wanted
    )));
}

#[test]
fn a_dragon_egg_never_leaves_a_one_block_border() {
    let mut s = egg_scene();
    console(&mut s, "worldborder center 7.5 8.5");
    console(&mut s, "worldborder set 1");
    s.tick(1);
    let alice = s.players[0].clone();
    alice.link.take();
    click_top(&mut s, EGG);
    let found = egg_cells(&s);
    assert_eq!(found.len(), 1);
    assert_eq!((found[0].x, found[0].z), (EGG.x, EGG.z));
}

const LILY: BlockPos = BlockPos::new(10, 64, 12);
const BLOSSOM: BlockPos = BlockPos::new(12, 64, 12);

fn pond() -> Scene {
    meadow(vec![
        (
            BlockPos::new(LILY.x, 63, LILY.z),
            BlockKind::Water.default_state(),
        ),
        (LILY, BlockKind::LilyPad.default_state()),
        (BLOSSOM, BlockKind::OpenEyeblossom.default_state()),
    ])
}

#[test]
fn a_boat_over_a_lily_pad_breaks_it_and_the_pad_drops() {
    let mut s = pond();
    console(&mut s, "summon minecraft:oak_boat 10.5 64 12.5");
    s.tick(5);
    assert_eq!(kind_at(&s, LILY), Some(BlockKind::Air));
    assert_eq!(items_on_ground(&s), 1);
}

#[test]
fn a_lily_pad_without_a_boat_stays() {
    let mut s = pond();
    console(&mut s, "summon minecraft:zombie 10.5 64 12.5 {NoAI:1b}");
    s.tick(5);
    assert_eq!(kind_at(&s, LILY), Some(BlockKind::LilyPad));
}

fn bee_poisoned(s: &Scene) -> bool {
    let bee = s.server.entities_of(Kind::Bee)[0].id;
    s.server
        .saved_entity(bee)
        .and_then(|saved| {
            saved.get_list("active_effects").map(|effects| {
                effects.iter().any(|effect| {
                    effect.as_compound().and_then(|effect| effect.get_str("id"))
                        == Some("minecraft:poison")
                })
            })
        })
        .unwrap_or(false)
}

#[test]
fn a_bee_in_an_open_eyeblossom_is_poisoned_for_twenty_five_ticks() {
    let mut s = pond();
    console(&mut s, "difficulty normal");
    console(&mut s, "summon minecraft:bee 12.5 64 12.5 {NoAI:1b}");
    s.tick(3);
    assert!(bee_poisoned(&s));
}

const DOUBLE_CHEST_MENU: i32 = 5;
const SINGLE_CHEST_MENU: i32 = 2;
const CHEST: BlockPos = BlockPos::new(6, 64, 10);

fn opened_a_menu(events: &[ClientEvent]) -> bool {
    events
        .iter()
        .any(|event| matches!(event, ClientEvent::OpenScreen { .. }))
}

fn chest_click(blocks: Vec<(BlockPos, BlockStateId)>, cat: Option<&str>) -> bool {
    let x = 6.5;
    let mut s = meadow(blocks);
    if let Some(nbt) = cat {
        console(
            &mut s,
            &format!("summon minecraft:cat {x} 65 10.5 {{NoAI:1b{nbt}}}"),
        );
    }
    s.tick(2);
    let alice = s.players[0].clone();
    alice.link.take();
    click_top(&mut s, CHEST);
    opened_a_menu(&alice.link.take())
}

fn chest() -> Vec<(BlockPos, BlockStateId)> {
    vec![(CHEST, BlockKind::Chest.default_state())]
}

#[test]
fn a_chest_opens_without_a_cat() {
    assert!(chest_click(chest(), None));
}

#[test]
fn a_cat_sitting_on_a_chest_blocks_it() {
    assert!(!chest_click(chest(), Some(",Sitting:1b")));
}

#[test]
fn a_cat_standing_on_a_chest_does_not_block_it() {
    assert!(chest_click(chest(), Some("")));
}

fn chest_menu(cat: Option<&str>) -> Option<i32> {
    let left = BlockKind::Chest
        .state_with(&[("type", "left"), ("facing", "south")])
        .unwrap();
    let right = BlockKind::Chest
        .state_with(&[("type", "right"), ("facing", "south")])
        .unwrap();
    let mut s = meadow(vec![(CHEST, right), (BlockPos::new(7, 64, 10), left)]);
    if let Some(nbt) = cat {
        console(
            &mut s,
            &format!("summon minecraft:cat 7.5 65 10.5 {{NoAI:1b{nbt}}}"),
        );
    }
    s.tick(2);
    let alice = s.players[0].clone();
    alice.link.take();
    click_top(&mut s, CHEST);
    alice.link.take().iter().find_map(|event| match event {
        ClientEvent::OpenScreen { menu, .. } => Some(*menu),
        _ => None,
    })
}

#[test]
fn a_cat_sitting_on_the_other_half_of_a_double_chest_leaves_a_single_chest() {
    let double = chest_menu(None);
    let single = chest_menu(Some(",Sitting:1b"));
    assert_eq!(double, Some(DOUBLE_CHEST_MENU));
    assert_eq!(single, Some(SINGLE_CHEST_MENU));
    assert_ne!(double, single);
}

#[test]
fn a_cat_sitting_on_an_ender_chest_does_not_block_it() {
    let blocks = vec![(CHEST, BlockKind::EnderChest.default_state())];
    assert!(chest_click(blocks, Some(",Sitting:1b")));
}

const DECORATED: BlockPos = BlockPos::new(8, 64, 12);

fn broken_pot(tool: Option<&str>) -> Vec<String> {
    let mut s = meadow_with(
        vec![(DECORATED, BlockKind::DecoratedPot.default_state())],
        vec![(DECORATED, "decorated_pot")],
    );
    if let Some(tool) = tool {
        console(&mut s, &format!("give Alice {tool} 1"));
        s.tick(1);
    }
    let alice = s.players[0].clone();
    send_input(&mut s.server, &alice, PlayerInput::HeldSlot(0));
    s.tick(1);
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::Dig {
            action: DigAction::Start,
            pos: DECORATED,
            face: Direction::Up,
            sequence: 2,
        },
    );
    s.tick(3);
    let mut found: Vec<String> = s
        .server
        .entities_of(Kind::Item)
        .iter()
        .filter_map(|item| {
            let saved = s.server.saved_entity(item.id)?;
            let stack = saved.get_compound("Item")?;
            Some(stack.get_str("id")?.to_owned())
        })
        .collect();
    found.sort();
    found
}

#[test]
fn a_decorated_pot_broken_with_a_pickaxe_drops_its_sherds_and_not_the_pot() {
    let mut expected: Vec<String> = SHERD_PAIR.iter().map(|item| (*item).to_owned()).collect();
    expected.sort();
    assert_eq!(broken_pot(Some("minecraft:iron_pickaxe")), expected);
}

#[test]
fn a_decorated_pot_broken_by_hand_drops_the_pot() {
    assert_eq!(broken_pot(None), vec!["minecraft:decorated_pot".to_owned()]);
}

#[test]
fn a_silk_touch_pickaxe_keeps_the_decorated_pot_whole() {
    assert_eq!(
        broken_pot(Some(
            "minecraft:iron_pickaxe[enchantments={\"minecraft:silk_touch\":1}]"
        )),
        vec!["minecraft:decorated_pot".to_owned()]
    );
}
