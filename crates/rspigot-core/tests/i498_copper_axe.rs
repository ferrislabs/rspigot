use std::num::NonZeroU8;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use rspigot_blocks::BlockKind;
use rspigot_core::admin::{AdminLists, ListEntry};
use rspigot_core::config::{GameConfig, LevelData};
use rspigot_core::events::{ClientEvent, Direction, Hand, Inbound, InputState, PlayerInput};
use rspigot_core::ports::{ChunkGenerator, ChunkStore, ClientLink, EntityStore, StoreError};
use rspigot_core::server::Server;
use rspigot_core::status::StatusBoard;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::item::ItemStack;
use rspigot_domain::player::{ClientSettings, GameProfile, PlayerId};
use rspigot_domain::text::Component;
use rspigot_domain::world::Dimension;
use rspigot_domain::{BiomeId, BlockPos, BlockStateId, ChunkPos, Identifier, Vec3};
use rspigot_items::ItemKind;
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
            events.push(event);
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

const SOIL: BlockPos = BlockPos::new(2, 64, 2);

struct Player {
    id: PlayerId,
    link: Link,
    log: Vec<ClientEvent>,
}

fn server() -> Server<Link> {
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

fn run_ticks(server: &mut Server<Link>, players: &mut [&mut Player], ticks: usize) {
    for _ in 0..ticks {
        server.wait_for_spawn(Duration::from_millis(20));
        server.tick();
        for player in players.iter_mut() {
            let events = player.link.take();
            let batches = events
                .iter()
                .filter(|e| matches!(e, ClientEvent::ChunkBatchFinished { .. }))
                .count();
            for _ in 0..batches {
                server.handle(Inbound::Input {
                    player: player.id,
                    input: PlayerInput::ChunkBatchReceived {
                        chunks_per_tick: 64.0,
                    },
                });
            }
            player.log.extend(events);
        }
    }
}

struct World {
    server: Server<Link>,
    alice: Player,
    bob: Player,
}

fn world() -> World {
    let mut server = server();
    let mut alice = join(&mut server, "Alice");
    let mut bob = join(&mut server, "Bob");
    run_ticks(&mut server, &mut [&mut alice, &mut bob], 30);
    World { server, alice, bob }
}

impl World {
    fn settle(&mut self) {
        self.server.deliver();
        run_ticks(&mut self.server, &mut [&mut self.alice, &mut self.bob], 2);
    }

    fn console(&mut self, line: &str) {
        self.server.handle(Inbound::Console(line.to_owned()));
        self.settle();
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

    fn give(&mut self, item: &str) {
        self.console(&format!("give Alice minecraft:{item}"));
    }
}

fn soil(name: &str) -> BlockStateId {
    BlockKind::from_name(name)
        .expect("known block")
        .default_state()
}

fn heard(player: &Player, name: &str) -> bool {
    player
        .log
        .iter()
        .any(|event| matches!(event, ClientEvent::Sound { sound, .. } if *sound == name))
}

fn damage_in_slot(player: &Player, hotbar: usize) -> Option<i32> {
    player.log.iter().rev().find_map(|event| match event {
        ClientEvent::InventorySlot { slot, stack, .. }
            if usize::from(*slot as u16) == 36 + hotbar =>
        {
            Some(stack.as_ref().map_or(i32::MAX, |stack| {
                stack.components.get_i32("minecraft:damage").unwrap_or(0)
            }))
        }
        _ => None,
    })
}

fn level_event(player: &Player, event: i32, pos: BlockPos) -> bool {
    player.log.iter().any(|candidate| {
        matches!(
            candidate,
            ClientEvent::LevelEvent { event: seen, pos: at, .. } if *seen == event && *at == pos
        )
    })
}

fn state(text: &str) -> BlockStateId {
    let (name, props) = match text.split_once('[') {
        Some((name, rest)) => (name, rest.trim_end_matches(']')),
        None => (text, ""),
    };
    let mut state = soil(name);
    for pair in props.split(',').filter(|pair| !pair.is_empty()) {
        let (key, value) = pair.split_once('=').expect("key=value");
        state = state.with_property(key, value).expect("property");
    }
    state
}

const UPPER: BlockPos = BlockPos::new(2, 65, 2);
const NEIGHBOUR: BlockPos = BlockPos::new(3, 64, 2);

impl World {
    fn put(&mut self, pos: BlockPos, text: &str) {
        self.console(&format!(
            "setblock {} {} {} minecraft:{text}",
            pos.x, pos.y, pos.z
        ));
        assert_eq!(self.server.block_at(pos), Some(state(text)), "{text}");
    }

    fn sneak(&mut self, shift: bool) {
        self.server.handle(Inbound::Input {
            player: self.alice.id,
            input: PlayerInput::Input(InputState {
                shift,
                ..InputState::default()
            }),
        });
        self.settle();
    }

    fn hold(&mut self, item: &str) {
        self.give(item);
        self.select(0);
    }
}

fn door(name: &str, half: &str) -> String {
    format!("{name}[half={half},open=true,hinge=right,facing=east]")
}

#[test]
fn scraping_an_exposed_copper_door_changes_both_halves_and_keeps_the_properties() {
    let mut world = world();
    world.put(SOIL, &door("exposed_copper_door", "lower"));
    world.put(UPPER, &door("exposed_copper_door", "upper"));
    world.hold("iron_axe");
    world.sneak(true);
    world.use_on(SOIL, Direction::Up);

    assert_eq!(
        world.server.block_at(SOIL),
        Some(state(&door("copper_door", "lower")))
    );
    assert_eq!(
        world.server.block_at(UPPER),
        Some(state(&door("copper_door", "upper")))
    );
    assert!(heard(&world.bob, "minecraft:item.axe.scrape"));
    assert!(level_event(&world.bob, 3005, SOIL));
    assert_eq!(damage_in_slot(&world.alice, 0), Some(1));
}

#[test]
fn removing_wax_from_a_copper_door_gives_the_unwaxed_door_with_wax_off() {
    let mut world = world();
    world.put(SOIL, &door("waxed_copper_door", "lower"));
    world.put(UPPER, &door("waxed_copper_door", "upper"));
    world.hold("iron_axe");
    world.sneak(true);
    world.use_on(SOIL, Direction::Up);

    assert_eq!(
        world.server.block_at(SOIL),
        Some(state(&door("copper_door", "lower")))
    );
    assert_eq!(
        world.server.block_at(UPPER),
        Some(state(&door("copper_door", "upper")))
    );
    assert!(heard(&world.bob, "minecraft:item.axe.wax_off"));
    assert!(level_event(&world.bob, 3004, SOIL));
}

fn chest(name: &str, kind: &str) -> String {
    format!("{name}[type={kind},facing=north,waterlogged=true]")
}

fn stone_in_the_window(world: &mut World) -> usize {
    world.sneak(false);
    world.select(5);
    world.use_on(SOIL, Direction::Up);
    let opened = world.alice.log.iter().rev().find_map(|event| match event {
        ClientEvent::ContainerContent { slots, .. } => Some(slots.clone()),
        _ => None,
    });
    let stone = ItemKind::Stone.id();
    opened
        .unwrap_or_default()
        .iter()
        .take(54)
        .filter(|slot| slot.as_ref().is_some_and(|stack| stack.item == stone))
        .count()
}

#[test]
fn scraping_a_double_copper_chest_changes_both_halves_and_shows_both_particles() {
    let mut world = world();
    world.put(SOIL, &chest("exposed_copper_chest", "left"));
    world.put(NEIGHBOUR, &chest("exposed_copper_chest", "right"));
    world.hold("iron_axe");
    world.sneak(true);
    world.use_on(SOIL, Direction::Up);

    assert_eq!(
        world.server.block_at(SOIL),
        Some(state(&chest("copper_chest", "left")))
    );
    assert_eq!(
        world.server.block_at(NEIGHBOUR),
        Some(state(&chest("copper_chest", "right")))
    );
    assert!(level_event(&world.bob, 3005, SOIL));
    assert!(level_event(&world.bob, 3005, NEIGHBOUR));
}

#[test]
fn scraping_a_double_copper_chest_keeps_its_contents() {
    let mut world = world();
    world.put(SOIL, &chest("exposed_copper_chest", "left"));
    world.put(NEIGHBOUR, &chest("exposed_copper_chest", "right"));
    world.console("item replace block 2 64 2 container.0 with minecraft:stone 3");
    world.hold("iron_axe");
    world.sneak(true);
    world.use_on(SOIL, Direction::Up);

    assert_eq!(
        world.server.block_at(SOIL),
        Some(state(&chest("copper_chest", "left")))
    );
    assert!(world.server.ground_items().is_empty());
    assert_eq!(stone_in_the_window(&mut world), 1);
}

#[test]
fn scraping_a_single_copper_chest_makes_one_particle() {
    let mut world = world();
    world.put(SOIL, &chest("exposed_copper_chest", "single"));
    world.hold("iron_axe");
    world.sneak(true);
    world.use_on(SOIL, Direction::Up);

    assert_eq!(
        world.server.block_at(SOIL),
        Some(state(&chest("copper_chest", "single")))
    );
    assert!(level_event(&world.bob, 3005, SOIL));
    assert!(!level_event(&world.bob, 3005, NEIGHBOUR));
}

fn named_transformer(world: &mut World, item: &str, components: &str) {
    world.console(&format!("give Alice minecraft:{item}{components}"));
    world.select(0);
}

#[test]
fn a_stick_with_the_axe_block_transformer_strips_a_log() {
    let mut world = world();
    world.put(SOIL, "oak_log[axis=y]");
    named_transformer(
        &mut world,
        "stick",
        "[minecraft:block_transformer=\"minecraft:axe\"]",
    );
    world.use_on(SOIL, Direction::Up);

    assert_eq!(
        world.server.block_at(SOIL),
        Some(state("stripped_oak_log[axis=y]"))
    );
    assert!(heard(&world.bob, "minecraft:item.axe.strip"));
}

#[test]
fn an_iron_axe_without_its_block_transformer_changes_nothing() {
    let mut world = world();
    world.put(SOIL, "oak_log[axis=y]");
    world.console("gamemode creative Alice");
    let mut axe = ItemStack::new(ItemKind::IronAxe.id(), NonZeroU8::MIN);
    axe.components
        .insert("!minecraft:block_transformer", Compound::new());
    world.server.handle(Inbound::Input {
        player: world.alice.id,
        input: PlayerInput::CreativeSlot {
            slot: 36,
            stack: Some(axe),
        },
    });
    world.console("gamemode survival Alice");
    world.select(0);
    world.use_on(SOIL, Direction::Up);

    assert_eq!(world.server.block_at(SOIL), Some(state("oak_log[axis=y]")));
    assert!(!heard(&world.bob, "minecraft:item.axe.strip"));
}

#[test]
fn a_plain_iron_axe_still_strips_a_log() {
    let mut world = world();
    world.put(SOIL, "oak_log[axis=y]");
    world.hold("iron_axe");
    world.use_on(SOIL, Direction::Up);

    assert_eq!(
        world.server.block_at(SOIL),
        Some(state("stripped_oak_log[axis=y]"))
    );
    assert_eq!(damage_in_slot(&world.alice, 0), Some(1));
}
