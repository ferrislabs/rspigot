mod common;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rspigot_core::admin::{AdminLists, ListEntry};
use rspigot_core::config::{GameConfig, GameRules, LevelData};
use rspigot_core::events::{
    ClickInput, ClientEvent, ContainerClick, Direction, Hand, HashedSlot, Inbound, PlayerInput,
};
use rspigot_core::ports::{ChunkGenerator, ChunkStore, ClientLink, EntityStore, StoreError};
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::player::{ClientSettings, GameProfile, PlayerId};
use rspigot_domain::text::Component;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, BlockStateId, ChunkPos, Identifier, Vec3};
use rspigot_nbt::Compound;

#[derive(Clone, Default)]
struct Link {
    events: Arc<Mutex<Vec<ClientEvent>>>,
    closed: Arc<AtomicBool>,
}

impl Link {
    fn take(&self) -> Vec<ClientEvent> {
        self.events
            .lock()
            .map(|mut e| std::mem::take(&mut *e))
            .unwrap_or_default()
    }
}

impl ClientLink for Link {
    fn send(&self, event: ClientEvent) {
        if let Ok(mut events) = self.events.lock() {
            events.extend(event.expanded());
        }
    }

    fn disconnect(&self, _: Component) {
        self.closed.store(true, Ordering::Release);
    }

    fn is_connected(&self) -> bool {
        !self.closed.load(Ordering::Acquire)
    }
}

struct NoStore;

impl ChunkStore for NoStore {
    fn load(&self, _: &Identifier, _: ChunkPos) -> Result<Option<ChunkColumn>, StoreError> {
        Ok(None)
    }

    fn save(&self, _: &Identifier, _: &ChunkColumn) -> Result<(), StoreError> {
        Ok(())
    }

    fn flush(&self) -> Result<(), StoreError> {
        Ok(())
    }
}

impl EntityStore for NoStore {
    fn load_entities(
        &self,
        _: &Identifier,
        _: ChunkPos,
    ) -> Result<Option<Vec<Compound>>, StoreError> {
        Ok(None)
    }

    fn save_entities(&self, _: &Identifier, _: ChunkPos, _: &[Compound]) -> Result<(), StoreError> {
        Ok(())
    }
}
struct Floor;

impl ChunkGenerator for Floor {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        let mut chunk = ChunkColumn::empty(pos, dimension.height, BiomeId(0));
        for x in 0..16 {
            for z in 0..16 {
                for y in 60..=63 {
                    chunk.set_block(
                        BlockPos::new(pos.min_block_x() + x, y, pos.min_block_z() + z),
                        BlockStateId(1),
                    );
                }
            }
        }
        chunk
    }

    fn spawn_point(&self, _: &Dimension) -> Vec3 {
        Vec3::new(0.5, 64.0, 0.5)
    }
}

const FLOOR: BlockPos = BlockPos::new(2, 63, 2);
const CHEST: BlockPos = BlockPos::new(2, 64, 2);
const WINDOW: i32 = 1;
const TABLE_HOTBAR_0: i16 = 37;
const PLAYER_HOTBAR_0: i16 = 36;
const STICK: &str = "minecraft:stick";

struct Player {
    id: PlayerId,
    link: Link,
    log: Vec<ClientEvent>,
}

fn server(rules: GameRules) -> Server<Link> {
    let config = GameConfig {
        view_distance: 3,
        chunk_workers: 2,
        spawn_protection: 0,
        admin: AdminLists {
            operators: vec![ListEntry::named("Alice")],
            whitelist: Vec::new(),
            whitelist_enabled: false,
            ..AdminLists::default()
        },
        rules,
        ..GameConfig::default()
    };
    let mut server = Server::new(
        config,
        LevelData::default(),
        Arc::new(NoStore),
        Arc::new(Floor),
        StatusBoard::new(20),
    );
    server.wait_for_spawn(Duration::from_secs(10));
    server
}

fn join(server: &mut Server<Link>, name: &str) -> Player {
    let link = Link::default();
    let id = PlayerId::offline(name);
    server.handle(Inbound::Join {
        profile: GameProfile {
            id,
            name: name.to_owned(),
            properties: Vec::new(),
        },
        settings: ClientSettings::default(),
        link: link.clone(),
        address: std::net::Ipv4Addr::LOCALHOST.into(),
        session: 0,
    });
    server.deliver();
    let mut player = Player {
        id,
        link,
        log: Vec::new(),
    };
    player.log.extend(player.link.take());
    for event in player.log.clone() {
        if let ClientEvent::Teleport { id: teleport, .. } = event {
            server.handle(Inbound::Input {
                player: id,
                input: PlayerInput::TeleportConfirm(teleport),
            });
        }
    }
    server.handle(Inbound::Input {
        player: id,
        input: PlayerInput::Loaded,
    });
    player
}

struct World {
    server: Server<Link>,
    alice: Player,
}

fn world(limited: bool) -> World {
    let mut server = server(GameRules {
        limited_crafting: limited,
        ..GameRules::default()
    });
    let alice = join(&mut server, "Alice");
    let mut world = World { server, alice };
    world.ticks(30);
    world
}

impl World {
    fn ticks(&mut self, ticks: usize) {
        for _ in 0..ticks {
            self.server.wait_for_spawn(Duration::from_millis(20));
            self.server.tick();
            let events = self.alice.link.take();
            let batches = events
                .iter()
                .filter(|e| matches!(e, ClientEvent::ChunkBatchFinished { .. }))
                .count();
            for _ in 0..batches {
                self.server.handle(Inbound::Input {
                    player: self.alice.id,
                    input: PlayerInput::ChunkBatchReceived {
                        chunks_per_tick: 64.0,
                    },
                });
            }
            self.alice.log.extend(events);
        }
    }

    fn settle(&mut self) {
        self.server.deliver();
        self.ticks(2);
    }

    fn console(&mut self, line: &str) {
        self.server.handle(Inbound::Console(line.to_owned()));
        self.settle();
    }

    fn give(&mut self, item: &str, count: u8) {
        self.console(&format!("give Alice minecraft:{item} {count}"));
    }

    fn learn(&mut self, recipe: &str) {
        self.console(&format!("recipe give Alice {recipe}"));
    }

    fn forget(&mut self, recipe: &str) {
        self.console(&format!("recipe take Alice {recipe}"));
    }

    fn select(&mut self, slot: u8) {
        self.server.handle(Inbound::Input {
            player: self.alice.id,
            input: PlayerInput::HeldSlot(slot),
        });
    }

    fn use_on(&mut self, pos: BlockPos, face: Direction) {
        self.server.handle(Inbound::Input {
            player: self.alice.id,
            input: PlayerInput::UseItemOn {
                hand: Hand::Main,
                pos,
                face,
                cursor: Vec3::new(0.5, 1.0, 0.5),
                inside_block: false,
                sequence: 7,
            },
        });
        self.settle();
    }

    fn open_table(&mut self) {
        self.give("crafting_table", 1);
        self.select(0);
        self.use_on(FLOOR, Direction::Up);
        self.select(8);
        self.use_on(CHEST, Direction::Up);
    }

    fn click(&mut self, window: i32, slot: i16, button: i8, input: ClickInput) {
        let state = state_id(&self.alice, window);
        self.server.handle(Inbound::Input {
            player: self.alice.id,
            input: PlayerInput::ContainerClick(ContainerClick {
                container: window,
                state_id: state,
                slot,
                button,
                input,
                changed: Vec::new(),
                carried: HashedSlot::default(),
            }),
        });
        self.settle();
    }

    fn column(&mut self, window: i32, hotbar: i16, top: i16, bottom: i16) {
        self.click(window, hotbar, 0, ClickInput::Pickup);
        self.click(window, top, 1, ClickInput::Pickup);
        self.click(window, bottom, 1, ClickInput::Pickup);
    }
}

fn state_id(player: &Player, window: i32) -> i32 {
    player
        .log
        .iter()
        .rev()
        .find_map(|event| match event {
            ClientEvent::ContainerContent {
                window: at,
                state_id,
                ..
            }
            | ClientEvent::ContainerSlot {
                window: at,
                state_id,
                ..
            } if *at == window => Some(*state_id),
            _ => None,
        })
        .unwrap_or(0)
}

fn item(name: &str) -> u16 {
    rspigot_items::ItemKind::from_name(name)
        .expect("known item")
        .id()
        .0
}

fn table_result(player: &Player) -> Option<(u16, u8)> {
    player
        .log
        .iter()
        .rev()
        .find_map(|event| match event {
            ClientEvent::ContainerSlot {
                window: WINDOW,
                slot: 0,
                stack,
                ..
            } => Some(stack.clone()),
            ClientEvent::ContainerContent {
                window: WINDOW,
                slots,
                ..
            } => slots.first().cloned(),
            _ => None,
        })
        .flatten()
        .map(|stack| (stack.item.0, stack.count.get()))
}

fn inventory_result(player: &Player) -> Option<(u16, u8)> {
    player
        .log
        .iter()
        .rev()
        .find_map(|event| match event {
            ClientEvent::InventorySlot { slot: 0, stack, .. } => Some(stack.clone()),
            ClientEvent::InventoryContent { slots, .. } => slots.first().cloned(),
            _ => None,
        })
        .flatten()
        .map(|stack| (stack.item.0, stack.count.get()))
}

fn showed(player: &Player, kind: u16) -> bool {
    let is = |stack: &Option<rspigot_domain::item::ItemStack>| {
        stack.as_ref().is_some_and(|stack| stack.item.0 == kind)
    };
    player.log.iter().any(|event| match event {
        ClientEvent::ContainerSlot { stack, .. }
        | ClientEvent::InventorySlot { stack, .. }
        | ClientEvent::CursorItem(stack) => is(stack),
        ClientEvent::ContainerContent { slots, carried, .. } => slots.iter().any(is) || is(carried),
        ClientEvent::InventoryContent { slots, .. } => slots.iter().any(is),
        _ => false,
    })
}

#[test]
fn an_unknown_recipe_leaves_the_player_grid_result_empty_and_untakable() {
    let mut world = world(true);
    world.give("oak_planks", 2);
    world.forget(STICK);
    world.column(0, PLAYER_HOTBAR_0, 1, 3);

    assert_eq!(inventory_result(&world.alice), None);
    world.click(0, 0, 0, ClickInput::Pickup);
    assert!(!showed(&world.alice, item(STICK)));
}

#[test]
fn a_known_recipe_gives_its_result_in_the_player_grid() {
    let mut world = world(true);
    world.learn(STICK);
    world.give("oak_planks", 2);
    world.column(0, PLAYER_HOTBAR_0, 1, 3);

    assert_eq!(inventory_result(&world.alice), Some((item(STICK), 4)));
}

#[test]
fn an_unknown_recipe_leaves_the_crafting_table_result_empty() {
    let mut world = world(true);
    world.open_table();
    world.give("oak_planks", 2);
    world.forget(STICK);
    world.column(WINDOW, TABLE_HOTBAR_0, 1, 4);

    assert_eq!(table_result(&world.alice), None);
    world.click(WINDOW, 0, 0, ClickInput::Pickup);
    assert!(!showed(&world.alice, item(STICK)));
}

#[test]
fn a_known_recipe_gives_its_result_in_the_crafting_table() {
    let mut world = world(true);
    world.learn(STICK);
    world.open_table();
    world.give("oak_planks", 2);
    world.column(WINDOW, TABLE_HOTBAR_0, 1, 4);

    assert_eq!(table_result(&world.alice), Some((item(STICK), 4)));
}

#[test]
fn an_unknown_recipe_still_crafts_when_the_rule_is_off() {
    let mut world = world(false);
    world.give("oak_planks", 2);
    world.column(0, PLAYER_HOTBAR_0, 1, 3);

    assert_eq!(inventory_result(&world.alice), Some((item(STICK), 4)));
}

#[test]
fn a_special_recipe_crafts_even_when_it_is_unknown() {
    let mut world = world(true);
    world.give("iron_sword[minecraft:damage=10]", 1);
    world.give("iron_sword[minecraft:damage=20]", 1);
    world.click(0, PLAYER_HOTBAR_0, 0, ClickInput::Pickup);
    world.click(0, 1, 0, ClickInput::Pickup);
    world.click(0, PLAYER_HOTBAR_0 + 1, 0, ClickInput::Pickup);
    world.click(0, 4, 0, ClickInput::Pickup);

    assert_eq!(
        inventory_result(&world.alice).map(|(kind, _)| kind),
        Some(item("minecraft:iron_sword"))
    );
}

const SHULKER_DYED: &str = "minecraft:black_shulker_box";
const BOOTS_DYED: &str = "minecraft:leather_boots_dyed";

fn put_in_grid(world: &mut World, hotbar: i16, grid: i16) {
    world.click(0, hotbar, 0, ClickInput::Pickup);
    world.click(0, grid, 1, ClickInput::Pickup);
}

fn two_ingredients(world: &mut World, first: &str, second: &str) {
    world.give(first, 1);
    world.give(second, 1);
    put_in_grid(world, PLAYER_HOTBAR_0, 1);
    put_in_grid(world, PLAYER_HOTBAR_0 + 1, 2);
}

#[test]
fn a_locked_transmute_recipe_leaves_the_result_empty() {
    let mut world = world(true);
    two_ingredients(&mut world, "shulker_box", "black_dye");
    world.forget(SHULKER_DYED);
    world.click(0, 1, 1, ClickInput::Pickup);
    world.click(0, 1, 1, ClickInput::Pickup);

    assert_eq!(inventory_result(&world.alice), None);
}

#[test]
fn an_unlocked_transmute_recipe_gives_its_result() {
    let mut world = world(true);
    world.learn(SHULKER_DYED);
    two_ingredients(&mut world, "shulker_box", "black_dye");

    assert_eq!(
        inventory_result(&world.alice),
        Some((item(SHULKER_DYED), 1))
    );
}

#[test]
fn a_locked_dye_recipe_leaves_the_result_empty_and_an_unlocked_one_gives_it() {
    let mut locked = world(true);
    two_ingredients(&mut locked, "leather_boots", "red_dye");
    locked.forget(BOOTS_DYED);
    locked.click(0, 1, 1, ClickInput::Pickup);
    locked.click(0, 1, 1, ClickInput::Pickup);
    assert_eq!(inventory_result(&locked.alice), None);

    let mut open = world(true);
    open.learn(BOOTS_DYED);
    two_ingredients(&mut open, "leather_boots", "red_dye");
    assert_eq!(
        inventory_result(&open.alice).map(|(kind, _)| kind),
        Some(item("minecraft:leather_boots"))
    );
}

#[test]
fn taking_the_crafting_table_result_unlocks_its_recipe() {
    let mut world = world(false);
    world.open_table();
    world.give("oak_planks", 2);
    world.column(WINDOW, TABLE_HOTBAR_0, 1, 4);
    world.forget(STICK);
    let known = |world: &World| world.server.known_recipes(world.alice.id).contains(&STICK);
    assert!(!known(&world));
    world.click(WINDOW, 0, 0, ClickInput::Pickup);
    assert!(known(&world));
}

#[test]
fn taking_the_inventory_grid_result_unlocks_its_recipe() {
    let mut world = world(false);
    world.give("oak_planks", 2);
    world.column(0, PLAYER_HOTBAR_0, 1, 3);
    world.forget(STICK);
    let known = |world: &World| world.server.known_recipes(world.alice.id).contains(&STICK);
    assert!(!known(&world));
    world.click(0, 0, 0, ClickInput::Pickup);
    assert!(known(&world));
}

const TIPPED: &str = "minecraft:tipped_arrow";

fn arrows_around_a_lingering_potion(world: &mut World) {
    world.open_table();
    world.give("arrow", 8);
    world.click(WINDOW, TABLE_HOTBAR_0, 0, ClickInput::Pickup);
    for slot in [1, 2, 3, 4, 6, 7, 8, 9] {
        world.click(WINDOW, slot, 1, ClickInput::Pickup);
    }
    world.give("lingering_potion", 1);
    world.click(WINDOW, TABLE_HOTBAR_0, 0, ClickInput::Pickup);
    world.click(WINDOW, 5, 0, ClickInput::Pickup);
}

#[test]
fn a_locked_imbue_recipe_leaves_the_result_empty_and_an_unlocked_one_gives_it() {
    let mut locked = world(true);
    arrows_around_a_lingering_potion(&mut locked);
    locked.forget(TIPPED);
    locked.click(WINDOW, 5, 0, ClickInput::Pickup);
    locked.click(WINDOW, 5, 0, ClickInput::Pickup);
    assert_eq!(table_result(&locked.alice), None);

    let mut open = world(true);
    open.learn(TIPPED);
    arrows_around_a_lingering_potion(&mut open);
    assert_eq!(table_result(&open.alice), Some((item(TIPPED), 8)));
}
