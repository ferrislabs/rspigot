use std::collections::HashMap;

use rspigot_blocks::{BlockKind, Face};

use super::*;
use crate::{BlockPos, BlockStateId};

struct Level(HashMap<BlockPos, BlockStateId>);

impl Level {
    fn new() -> Self {
        Self(HashMap::new())
    }

    fn put(mut self, x: i32, y: i32, z: i32, kind: BlockKind) -> Self {
        self.0.insert(BlockPos::new(x, y, z), kind.default_state());
        self
    }

    fn with(mut self, x: i32, y: i32, z: i32, state: BlockStateId) -> Self {
        self.0.insert(BlockPos::new(x, y, z), state);
        self
    }

    fn at(&self) -> impl Fn(BlockPos) -> BlockStateId + '_ {
        |pos| self.0.get(&pos).copied().unwrap_or(BlockStateId::AIR)
    }
}

fn state(kind: BlockKind, properties: &[(&str, &str)]) -> BlockStateId {
    kind.state_with(properties).expect("state exists")
}

fn origin() -> BlockPos {
    BlockPos::new(0, 1, 0)
}

fn click(face: Face) -> Click {
    Click {
        face,
        cursor_y: 0.5,
        look: Look {
            yaw: 0.0,
            pitch: 0.0,
        },
        sneaking: false,
        replacing_clicked: false,
    }
}

#[test]
fn a_fence_connects_to_a_fence_a_solid_block_and_a_gate_but_not_to_air() {
    let level = Level::new()
        .put(0, 0, 0, BlockKind::Stone)
        .put(1, 1, 0, BlockKind::OakFence)
        .put(0, 1, 1, BlockKind::Stone)
        .with(
            -1,
            1,
            0,
            state(BlockKind::OakFenceGate, &[("facing", "north")]),
        );
    let block = level.at();
    let fence = connection_state(BlockKind::OakFence.default_state(), origin(), None, &block)
        .expect("a fence connects");
    assert_eq!(fence.property("east"), Some("true"));
    assert_eq!(fence.property("south"), Some("true"));
    assert_eq!(fence.property("west"), Some("true"));
    assert_eq!(fence.property("north"), Some("false"));
}

#[test]
fn a_wooden_fence_does_not_join_a_nether_brick_fence() {
    let level = Level::new().put(1, 1, 0, BlockKind::NetherBrickFence);
    let fence = connection_state(
        BlockKind::OakFence.default_state(),
        origin(),
        None,
        &level.at(),
    )
    .expect("a fence");
    assert_eq!(fence.property("east"), Some("false"));
}

#[test]
fn a_neighbour_change_updates_only_the_side_it_touches() {
    let level = Level::new().put(0, 1, -1, BlockKind::OakFence);
    let shaped = update_shape(
        BlockKind::OakFence.default_state(),
        origin(),
        Face::North,
        &level.at(),
    );
    let Shaped::Changed(next) = shaped else {
        panic!("the fence should connect north");
    };
    assert_eq!(next.property("north"), Some("true"));
    assert_eq!(next.property("east"), Some("false"));
}

#[test]
fn a_glass_pane_and_iron_bars_connect_to_solid_blocks_and_each_other() {
    let level = Level::new()
        .put(1, 1, 0, BlockKind::Stone)
        .put(0, 1, 1, BlockKind::IronBars);
    let pane = connection_state(
        BlockKind::GlassPane.default_state(),
        origin(),
        None,
        &level.at(),
    )
    .expect("a pane");
    assert_eq!(pane.property("east"), Some("true"));
    assert_eq!(pane.property("south"), Some("true"));
    assert_eq!(pane.property("north"), Some("false"));
}

#[test]
fn a_wall_is_low_beside_a_wall_tall_under_a_block_and_posted_at_a_corner() {
    let level = Level::new()
        .put(1, 1, 0, BlockKind::CobblestoneWall)
        .put(0, 1, 1, BlockKind::CobblestoneWall)
        .put(0, 2, 0, BlockKind::Stone);
    let wall = connection_state(
        BlockKind::CobblestoneWall.default_state(),
        origin(),
        None,
        &level.at(),
    )
    .expect("a wall");
    assert_eq!(wall.property("east"), Some("tall"));
    assert_eq!(wall.property("south"), Some("tall"));
    assert_eq!(wall.property("north"), Some("none"));
    assert_eq!(wall.property("up"), Some("true"));
    let open = Level::new().put(1, 1, 0, BlockKind::CobblestoneWall).put(
        -1,
        1,
        0,
        BlockKind::CobblestoneWall,
    );
    let straight = connection_state(
        BlockKind::CobblestoneWall.default_state(),
        origin(),
        None,
        &open.at(),
    )
    .expect("a wall");
    assert_eq!(straight.property("east"), Some("low"));
    assert_eq!(straight.property("up"), Some("false"));
}

fn stairs(facing: &str) -> BlockStateId {
    state(
        BlockKind::OakStairs,
        &[("facing", facing), ("half", "bottom")],
    )
}

#[test]
fn stairs_turn_into_inner_and_outer_corners() {
    let outer = Level::new().with(0, 1, -1, stairs("east"));
    assert_eq!(
        stairs_shape(stairs("north"), origin(), &outer.at()),
        "outer_right"
    );
    let outer_left = Level::new().with(0, 1, -1, stairs("west"));
    assert_eq!(
        stairs_shape(stairs("north"), origin(), &outer_left.at()),
        "outer_left"
    );
    let inner = Level::new().with(0, 1, 1, stairs("east"));
    assert_eq!(
        stairs_shape(stairs("north"), origin(), &inner.at()),
        "inner_right"
    );
    let none = Level::new().with(0, 1, -1, stairs("north"));
    assert_eq!(
        stairs_shape(stairs("north"), origin(), &none.at()),
        "straight"
    );
}

fn rail(shape: &str) -> BlockStateId {
    state(
        BlockKind::Rail,
        &[("shape", shape), ("waterlogged", "false")],
    )
}

#[test]
fn a_rail_placed_beside_a_rail_turns_both_into_a_curve() {
    let level = Level::new()
        .put(0, 0, 0, BlockKind::Stone)
        .put(1, 0, 0, BlockKind::Stone)
        .put(0, 0, 1, BlockKind::Stone)
        .with(1, 1, 0, rail("east_west"))
        .with(0, 1, 1, rail("north_south"));
    let changes = rail_placed(
        origin(),
        BlockKind::Rail.default_state(),
        false,
        &level.at(),
    );
    let own = changes
        .iter()
        .find(|c| c.pos == origin())
        .expect("own change");
    assert_eq!(own.state.property("shape"), Some("south_east"));
}

#[test]
fn a_rail_climbs_toward_a_rail_one_block_higher() {
    let level = Level::new()
        .with(1, 2, 0, rail("east_west"))
        .with(-1, 1, 0, rail("east_west"));
    let changes = rail_placed(
        origin(),
        BlockKind::Rail.default_state(),
        false,
        &level.at(),
    );
    let own = changes
        .iter()
        .find(|c| c.pos == origin())
        .expect("own change");
    assert_eq!(own.state.property("shape"), Some("ascending_east"));
}

#[test]
fn a_lone_rail_stays_north_south() {
    let changes = rail_placed(
        origin(),
        BlockKind::Rail.default_state(),
        false,
        &Level::new().at(),
    );
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0].state.property("shape"), Some("north_south"));
}

#[test]
fn plants_torches_carpets_and_cacti_need_their_support() {
    let grass = Level::new().put(0, 0, 0, BlockKind::GrassBlock);
    let stone = Level::new().put(0, 0, 0, BlockKind::Stone);
    let poppy = BlockKind::Poppy.default_state();
    assert!(can_survive(poppy, origin(), &grass.at()));
    assert!(!can_survive(poppy, origin(), &stone.at()));
    assert!(!can_survive(poppy, origin(), &Level::new().at()));
    let torch = BlockKind::Torch.default_state();
    assert!(can_survive(torch, origin(), &stone.at()));
    assert!(!can_survive(torch, origin(), &Level::new().at()));
    let carpet = BlockKind::WhiteCarpet.default_state();
    assert!(can_survive(carpet, origin(), &stone.at()));
    assert!(!can_survive(carpet, origin(), &Level::new().at()));
    let sand = Level::new().put(0, 0, 0, BlockKind::Sand);
    let cactus = BlockKind::Cactus.default_state();
    assert!(can_survive(cactus, origin(), &sand.at()));
    let hemmed = Level::new()
        .put(0, 0, 0, BlockKind::Sand)
        .put(1, 1, 0, BlockKind::Stone);
    assert!(!can_survive(cactus, origin(), &hemmed.at()));
    let wall_torch = state(BlockKind::WallTorch, &[("facing", "north")]);
    let backed = Level::new().put(0, 1, 1, BlockKind::Stone);
    assert!(can_survive(wall_torch, origin(), &backed.at()));
    assert!(!can_survive(wall_torch, origin(), &stone.at()));
}

#[test]
fn sugar_cane_needs_water_beside_its_base() {
    let dry = Level::new().put(0, 0, 0, BlockKind::Sand);
    let wet = Level::new()
        .put(0, 0, 0, BlockKind::Sand)
        .put(1, 0, 0, BlockKind::Water);
    let cane = BlockKind::SugarCane.default_state();
    assert!(!can_survive(cane, origin(), &dry.at()));
    assert!(can_survive(cane, origin(), &wet.at()));
}

fn door(half: &str) -> BlockStateId {
    state(BlockKind::OakDoor, &[("half", half), ("facing", "north")])
}

#[test]
fn a_door_half_without_its_partner_or_floor_is_destroyed() {
    let lone_upper = Level::new().with(0, 1, 0, door("upper"));
    assert_eq!(
        update_shape(door("upper"), origin(), Face::Down, &lone_upper.at()),
        Shaped::Destroy
    );
    let floating_lower = Level::new()
        .with(0, 1, 0, door("lower"))
        .with(0, 2, 0, door("upper"));
    assert_eq!(
        update_shape(door("lower"), origin(), Face::Down, &floating_lower.at()),
        Shaped::Destroy
    );
    let standing = Level::new()
        .put(0, 0, 0, BlockKind::Stone)
        .with(0, 1, 0, door("lower"))
        .with(0, 2, 0, door("upper"));
    assert_eq!(
        update_shape(door("lower"), origin(), Face::Down, &standing.at()),
        Shaped::Same
    );
    assert_eq!(
        update_shape(
            door("upper"),
            origin().offset(0, 1, 0),
            Face::Down,
            &standing.at()
        ),
        Shaped::Same
    );
}

#[test]
fn a_tall_plant_loses_its_top_when_the_bottom_goes() {
    let sunflower = |half: &str| state(BlockKind::Sunflower, &[("half", half)]);
    let level = Level::new().with(0, 2, 0, sunflower("upper"));
    assert_eq!(
        update_shape(
            sunflower("upper"),
            BlockPos::new(0, 2, 0),
            Face::Down,
            &level.at()
        ),
        Shaped::Destroy
    );
}

fn slab(kind_type: &str) -> BlockStateId {
    state(
        BlockKind::StoneSlab,
        &[("type", kind_type), ("waterlogged", "false")],
    )
}

fn clicking(face: Face, cursor_y: f64, replacing_clicked: bool) -> Click {
    Click {
        face,
        cursor_y,
        replacing_clicked,
        ..click(face)
    }
}

#[test]
fn a_slab_is_replaced_by_the_same_slab_on_the_open_half() {
    let level = Level::new();
    let block = level.at();
    let held = BlockKind::StoneSlab;
    assert!(can_be_replaced(
        slab("bottom"),
        origin(),
        held,
        &clicking(Face::Up, 1.0, true),
        &block
    ));
    assert!(can_be_replaced(
        slab("bottom"),
        origin(),
        held,
        &clicking(Face::North, 0.75, true),
        &block
    ));
    assert!(!can_be_replaced(
        slab("bottom"),
        origin(),
        held,
        &clicking(Face::North, 0.25, true),
        &block
    ));
    assert!(can_be_replaced(
        slab("top"),
        origin(),
        held,
        &clicking(Face::Down, 0.0, true),
        &block
    ));
    assert!(!can_be_replaced(
        slab("double"),
        origin(),
        held,
        &clicking(Face::Up, 1.0, true),
        &block
    ));
    assert!(can_be_replaced(
        slab("bottom"),
        origin(),
        held,
        &clicking(Face::North, 0.25, false),
        &block
    ));
    assert!(!can_be_replaced(
        slab("bottom"),
        origin(),
        BlockKind::OakSlab,
        &clicking(Face::Up, 1.0, true),
        &block
    ));
}

#[test]
fn placing_a_slab_on_a_slab_makes_a_double_slab() {
    let level = Level::new().with(0, 1, 0, slab("bottom"));
    let placed = adjust(
        BlockKind::StoneSlab.default_state(),
        origin(),
        &clicking(Face::Up, 1.0, true),
        &level.at(),
    )
    .expect("a double slab");
    assert_eq!(placed.state.property("type"), Some("double"));
}

#[test]
fn candles_turtle_eggs_petals_and_snow_stack_up_to_their_limit() {
    let candles = |n: &str| state(BlockKind::Candle, &[("candles", n)]);
    let level = Level::new()
        .put(0, 0, 0, BlockKind::Stone)
        .with(0, 1, 0, candles("3"));
    let block = level.at();
    let merged = adjust(candles("1"), origin(), &click(Face::Up), &block).expect("merge");
    assert_eq!(merged.state.property("candles"), Some("4"));
    assert!(can_be_replaced(
        candles("3"),
        origin(),
        BlockKind::Candle,
        &click(Face::Up),
        &block
    ));
    assert!(!can_be_replaced(
        candles("4"),
        origin(),
        BlockKind::Candle,
        &click(Face::Up),
        &block
    ));
    let sneaking = Click {
        sneaking: true,
        ..click(Face::Up)
    };
    assert!(!can_be_replaced(
        candles("2"),
        origin(),
        BlockKind::Candle,
        &sneaking,
        &block
    ));
    let egg = |n: &str| state(BlockKind::TurtleEgg, &[("eggs", n), ("hatch", "0")]);
    assert!(can_be_replaced(
        egg("3"),
        origin(),
        BlockKind::TurtleEgg,
        &click(Face::Up),
        &block
    ));
    assert!(!can_be_replaced(
        egg("4"),
        origin(),
        BlockKind::TurtleEgg,
        &click(Face::Up),
        &block
    ));
    let snow = |n: &str| state(BlockKind::Snow, &[("layers", n)]);
    assert!(can_be_replaced(
        snow("7"),
        origin(),
        BlockKind::Snow,
        &clicking(Face::Up, 1.0, true),
        &block
    ));
    assert!(!can_be_replaced(
        snow("7"),
        origin(),
        BlockKind::Snow,
        &clicking(Face::North, 0.5, true),
        &block
    ));
    assert!(!can_be_replaced(
        snow("8"),
        origin(),
        BlockKind::Snow,
        &clicking(Face::Up, 1.0, true),
        &block
    ));
    assert!(can_be_replaced(
        snow("1"),
        origin(),
        BlockKind::Stone,
        &click(Face::Up),
        &block
    ));
    assert!(!can_be_replaced(
        snow("2"),
        origin(),
        BlockKind::Stone,
        &click(Face::Up),
        &block
    ));
    let stacked = adjust(
        snow("1"),
        origin(),
        &clicking(Face::Up, 1.0, true),
        &Level::new()
            .put(0, 0, 0, BlockKind::Stone)
            .with(0, 1, 0, snow("5"))
            .at(),
    )
    .expect("snow stacks");
    assert_eq!(stacked.state.property("layers"), Some("6"));
    let petals = |n: &str| {
        state(
            BlockKind::PinkPetals,
            &[("flower_amount", n), ("facing", "north")],
        )
    };
    assert!(can_be_replaced(
        petals("3"),
        origin(),
        BlockKind::PinkPetals,
        &click(Face::Up),
        &block
    ));
    assert!(!can_be_replaced(
        petals("4"),
        origin(),
        BlockKind::PinkPetals,
        &click(Face::Up),
        &block
    ));
    let litter = |n: &str| {
        state(
            BlockKind::LeafLitter,
            &[("segment_amount", n), ("facing", "north")],
        )
    };
    assert!(can_be_replaced(
        litter("2"),
        origin(),
        BlockKind::LeafLitter,
        &click(Face::Up),
        &block
    ));
}

#[test]
fn glow_lichen_gains_a_face_toward_the_block_it_is_placed_against() {
    let level = Level::new()
        .put(0, 0, 0, BlockKind::Stone)
        .put(0, 1, -1, BlockKind::Stone)
        .with(
            0,
            1,
            0,
            state(
                BlockKind::GlowLichen,
                &[("down", "true"), ("waterlogged", "false")],
            ),
        );
    let block = level.at();
    let existing = block(origin());
    let looking_north = Click {
        look: Look {
            yaw: 180.0,
            pitch: 0.0,
        },
        replacing_clicked: true,
        ..click(Face::North)
    };
    assert!(can_be_replaced(
        existing,
        origin(),
        BlockKind::GlowLichen,
        &looking_north,
        &block
    ));
    let placed = adjust(
        BlockKind::GlowLichen.default_state(),
        origin(),
        &looking_north,
        &block,
    )
    .expect("a new face");
    assert_eq!(placed.state.property("north"), Some("true"));
    assert_eq!(placed.state.property("down"), Some("true"));
    let walled_in = Level::new()
        .with(0, 1, 0, existing)
        .put(0, 0, 0, BlockKind::Stone);
    let nowhere = Click {
        replacing_clicked: true,
        ..click(Face::Up)
    };
    let result = adjust(
        BlockKind::GlowLichen.default_state(),
        origin(),
        &nowhere,
        &walled_in.at(),
    );
    assert!(result.is_none());
}

#[test]
fn a_lantern_hangs_when_looked_up_and_stands_when_looked_down() {
    let level = Level::new()
        .put(0, 0, 0, BlockKind::Stone)
        .put(0, 2, 0, BlockKind::Stone);
    let block = level.at();
    let down = Click {
        look: Look {
            yaw: 0.0,
            pitch: 80.0,
        },
        replacing_clicked: true,
        ..click(Face::Up)
    };
    let up = Click {
        look: Look {
            yaw: 0.0,
            pitch: -80.0,
        },
        replacing_clicked: true,
        ..click(Face::Up)
    };
    let standing =
        adjust(BlockKind::Lantern.default_state(), origin(), &down, &block).expect("stands");
    let hanging = adjust(BlockKind::Lantern.default_state(), origin(), &up, &block).expect("hangs");
    assert_eq!(standing.state.property("hanging"), Some("false"));
    assert_eq!(hanging.state.property("hanging"), Some("true"));
    assert!(
        adjust(
            BlockKind::Lantern.default_state(),
            origin(),
            &down,
            &Level::new().at()
        )
        .is_none()
    );
}

#[test]
fn a_crafter_a_sculk_sensor_a_grindstone_and_a_bell_take_their_orientation() {
    let level = Level::new()
        .put(0, 0, 0, BlockKind::Stone)
        .put(0, 1, 1, BlockKind::Stone);
    let block = level.at();
    let south = Click {
        look: Look {
            yaw: 0.0,
            pitch: 0.0,
        },
        replacing_clicked: true,
        ..click(Face::Up)
    };
    let crafter =
        adjust(BlockKind::Crafter.default_state(), origin(), &south, &block).expect("crafter");
    assert_eq!(crafter.state.property("orientation"), Some("north_up"));
    let down = Click {
        look: Look {
            yaw: 0.0,
            pitch: 80.0,
        },
        replacing_clicked: true,
        ..click(Face::Up)
    };
    let crafter =
        adjust(BlockKind::Crafter.default_state(), origin(), &down, &block).expect("crafter");
    assert_eq!(crafter.state.property("orientation"), Some("up_south"));
    let sensor = adjust(
        BlockKind::CalibratedSculkSensor.default_state(),
        origin(),
        &south,
        &block,
    )
    .expect("sensor");
    assert_eq!(sensor.state.property("facing"), Some("north"));
    let grindstone = adjust(
        BlockKind::Grindstone.default_state(),
        origin(),
        &down,
        &block,
    )
    .expect("grindstone");
    assert_eq!(grindstone.state.property("face"), Some("floor"));
    let wall = Click {
        look: Look {
            yaw: 0.0,
            pitch: 0.0,
        },
        replacing_clicked: false,
        ..click(Face::North)
    };
    let on_wall = adjust(
        BlockKind::Grindstone.default_state(),
        origin(),
        &wall,
        &block,
    )
    .expect("grindstone on a wall");
    assert_eq!(on_wall.state.property("face"), Some("wall"));
    assert_eq!(on_wall.state.property("facing"), Some("north"));
    let bell = adjust(
        BlockKind::Bell.default_state(),
        origin(),
        &click(Face::Up),
        &block,
    )
    .expect("bell");
    assert_eq!(bell.state.property("attachment"), Some("floor"));
    let hung = Level::new().put(0, 2, 0, BlockKind::Stone);
    let bell = adjust(
        BlockKind::Bell.default_state(),
        origin(),
        &click(Face::Down),
        &hung.at(),
    )
    .expect("bell");
    assert_eq!(bell.state.property("attachment"), Some("ceiling"));
}

#[test]
fn cocoa_faces_the_jungle_log_and_vines_attach_to_the_wall() {
    let level = Level::new().put(1, 1, 0, BlockKind::JungleLog);
    let east = Click {
        look: Look {
            yaw: -90.0,
            pitch: 0.0,
        },
        replacing_clicked: true,
        ..click(Face::North)
    };
    let cocoa = adjust(
        BlockKind::Cocoa.default_state(),
        origin(),
        &east,
        &level.at(),
    )
    .expect("cocoa");
    assert_eq!(cocoa.state.property("facing"), Some("east"));
    let vines = Level::new().put(0, 1, -1, BlockKind::Stone);
    let click_north = Click {
        replacing_clicked: false,
        ..click(Face::North)
    };
    let vine = adjust(
        BlockKind::Vine.default_state(),
        origin(),
        &click_north,
        &vines.at(),
    )
    .expect("vine");
    assert_eq!(vine.state.property("north"), Some("true"));
    assert!(
        adjust(
            BlockKind::Vine.default_state(),
            origin(),
            &click_north,
            &Level::new().at()
        )
        .is_none()
    );
}

#[test]
fn a_tall_plant_places_its_upper_half_and_needs_room() {
    let level = Level::new().put(0, 0, 0, BlockKind::GrassBlock);
    let placed = adjust(
        BlockKind::Sunflower.default_state(),
        origin(),
        &click(Face::Up),
        &level.at(),
    )
    .expect("a sunflower");
    assert_eq!(placed.state.property("half"), Some("lower"));
    assert_eq!(
        placed.upper.and_then(|upper| upper.property("half")),
        Some("upper")
    );
    let ceiling = Level::new()
        .put(0, 0, 0, BlockKind::GrassBlock)
        .put(0, 2, 0, BlockKind::Stone);
    assert!(
        adjust(
            BlockKind::Sunflower.default_state(),
            origin(),
            &click(Face::Up),
            &ceiling.at()
        )
        .is_none()
    );
}

#[test]
fn a_block_placed_in_water_is_waterlogged_and_a_block_without_support_is_refused() {
    let level = Level::new()
        .put(0, 0, 0, BlockKind::Stone)
        .put(0, 1, 0, BlockKind::Water);
    let placed = adjust(slab("bottom"), origin(), &click(Face::Up), &level.at()).expect("a slab");
    assert_eq!(placed.state.property("waterlogged"), Some("true"));
    let dry = Level::new().put(0, 0, 0, BlockKind::Stone);
    let placed = adjust(slab("bottom"), origin(), &click(Face::Up), &dry.at()).expect("a slab");
    assert_eq!(placed.state.property("waterlogged"), Some("false"));
    assert!(
        adjust(
            BlockKind::Torch.default_state(),
            origin(),
            &click(Face::Up),
            &Level::new().at()
        )
        .is_none()
    );
}

#[test]
fn farmland_under_a_solid_block_turns_back_to_dirt() {
    let level = Level::new().put(0, 2, 0, BlockKind::Stone);
    let farmland = BlockKind::Farmland.default_state();
    assert_eq!(
        update_shape(farmland, origin(), Face::Up, &level.at()),
        Shaped::Changed(BlockKind::Dirt.default_state())
    );
    assert_eq!(
        update_shape(farmland, origin(), Face::Up, &Level::new().at()),
        Shaped::Same
    );
    let placed = adjust(farmland, origin(), &click(Face::Up), &level.at()).expect("placed");
    assert_eq!(placed.state.kind(), Some(BlockKind::Dirt));
}

#[test]
fn look_ordering_puts_the_looked_at_direction_first() {
    let order = Look {
        yaw: 0.0,
        pitch: 0.0,
    }
    .nearest();
    assert_eq!(order[0], Face::South);
    assert_eq!(order[5], Face::North);
    let order = Look {
        yaw: 0.0,
        pitch: -90.0,
    }
    .nearest();
    assert_eq!(order[0], Face::Up);
    let order = Look {
        yaw: 90.0,
        pitch: 0.0,
    }
    .nearest();
    assert_eq!(order[0], Face::West);
}

#[test]
fn a_mangrove_propagule_hangs_when_clicked_from_below_and_a_dripleaf_follows_its_stem() {
    let leaves = Level::new().put(0, 2, 0, BlockKind::MangroveLeaves);
    let hanging = adjust(
        BlockKind::MangrovePropagule.default_state(),
        origin(),
        &click(Face::Down),
        &leaves.at(),
    )
    .expect("a hanging propagule");
    assert_eq!(hanging.state.property("hanging"), Some("true"));
    let level = Level::new().put(0, 0, 0, BlockKind::Clay);
    let leaf = adjust(
        BlockKind::BigDripleaf.default_state(),
        origin(),
        &click(Face::Up),
        &level.at(),
    )
    .expect("a dripleaf");
    assert_eq!(leaf.state.property("facing"), Some("north"));
    let stem = Level::new().with(
        0,
        0,
        0,
        state(BlockKind::BigDripleafStem, &[("facing", "east")]),
    );
    let top = adjust(
        BlockKind::BigDripleaf.default_state(),
        origin(),
        &click(Face::Up),
        &stem.at(),
    );
    assert!(top.is_some_and(|placed| placed.state.property("facing") == Some("east")));
}

#[test]
fn a_sea_pickle_can_stand_on_a_full_stack_of_pickles_in_water() {
    let pickles = state(
        BlockKind::SeaPickle,
        &[("pickles", "4"), ("waterlogged", "true")],
    );
    let level = Level::new()
        .with(0, 0, 0, pickles)
        .put(0, 1, 0, BlockKind::Water);
    let placed = adjust(
        BlockKind::SeaPickle.default_state(),
        origin(),
        &click(Face::Up),
        &level.at(),
    );
    assert!(placed.is_some());
}

fn down_to_air(plant: BlockStateId, level: &Level) -> Shaped {
    update_shape(plant, origin(), Face::Down, &level.at())
}

#[test]
fn kelp_rechecks_when_its_support_goes_and_cannot_rest_on_magma() {
    let kelp = BlockKind::Kelp.default_state();
    let on_stone = Level::new().put(0, 0, 0, BlockKind::Stone);
    assert!(can_survive(kelp, origin(), &on_stone.at()));
    assert_eq!(down_to_air(kelp, &Level::new()), Shaped::Recheck);
    assert_eq!(
        update_shape(kelp, origin(), Face::North, &Level::new().at()),
        Shaped::Same
    );
    let on_magma = Level::new().put(0, 0, 0, BlockKind::MagmaBlock);
    assert!(!can_survive(kelp, origin(), &on_magma.at()));
    let on_plant = Level::new().put(0, 0, 0, BlockKind::KelpPlant);
    assert!(can_survive(kelp, origin(), &on_plant.at()));
    assert!(is_deferred(kelp));
}

#[test]
fn hanging_and_twisting_vines_and_cave_vines_need_a_solid_support_or_their_own_plant() {
    let weeping = BlockKind::WeepingVines.default_state();
    let under_netherrack = Level::new().put(0, 2, 0, BlockKind::Netherrack);
    assert!(can_survive(weeping, origin(), &under_netherrack.at()));
    assert!(!can_survive(weeping, origin(), &Level::new().at()));
    assert_eq!(
        update_shape(weeping, origin(), Face::Up, &Level::new().at()),
        Shaped::Recheck
    );
    let hanging_body = Level::new().put(0, 2, 0, BlockKind::WeepingVines);
    assert!(can_survive(
        BlockKind::WeepingVinesPlant.default_state(),
        origin(),
        &hanging_body.at()
    ));
    let twisting = BlockKind::TwistingVines.default_state();
    let on_netherrack = Level::new().put(0, 0, 0, BlockKind::Netherrack);
    assert!(can_survive(twisting, origin(), &on_netherrack.at()));
    assert!(!can_survive(twisting, origin(), &under_netherrack.at()));
    assert_eq!(down_to_air(twisting, &Level::new()), Shaped::Recheck);
    let cave = BlockKind::CaveVines.default_state();
    let under_stone = Level::new().put(0, 2, 0, BlockKind::Stone);
    assert!(can_survive(cave, origin(), &under_stone.at()));
    assert!(!can_survive(cave, origin(), &on_netherrack.at()));
    assert_eq!(
        update_shape(cave, origin(), Face::Up, &Level::new().at()),
        Shaped::Recheck
    );
    assert!(is_deferred(cave));
}

#[test]
fn a_lily_pad_rests_on_any_water_or_ice_and_is_destroyed_when_the_water_goes() {
    let lily = BlockKind::LilyPad.default_state();
    let source = Level::new().put(0, 0, 0, BlockKind::Water);
    assert!(can_survive(lily, origin(), &source.at()));
    let flowing = Level::new().with(0, 0, 0, state(BlockKind::Water, &[("level", "1")]));
    assert!(!can_survive(lily, origin(), &flowing.at()));
    let logged = Level::new().with(
        0,
        0,
        0,
        state(
            BlockKind::OakSlab,
            &[("type", "bottom"), ("waterlogged", "true")],
        ),
    );
    assert!(can_survive(lily, origin(), &logged.at()));
    let ice = Level::new().put(0, 0, 0, BlockKind::Ice);
    assert!(can_survive(lily, origin(), &ice.at()));
    let dirt = Level::new().put(0, 0, 0, BlockKind::Dirt);
    assert!(!can_survive(lily, origin(), &dirt.at()));
    let drained = Level::new().with(0, 1, 0, lily);
    assert_eq!(down_to_air(lily, &drained), Shaped::Destroy);
    assert!(!is_deferred(lily));
}

#[test]
fn chorus_plant_survival_follows_the_vanilla_rules() {
    let plant = BlockKind::ChorusPlant.default_state();
    let on_end_stone = Level::new().put(0, 0, 0, BlockKind::EndStone);
    assert!(can_survive(plant, origin(), &on_end_stone.at()));
    let on_plant = Level::new().put(0, 0, 0, BlockKind::ChorusPlant);
    assert!(can_survive(plant, origin(), &on_plant.at()));
    assert!(!can_survive(plant, origin(), &Level::new().at()));
    let hanging =
        Level::new()
            .put(1, 1, 0, BlockKind::ChorusPlant)
            .put(1, 0, 0, BlockKind::EndStone);
    assert!(can_survive(plant, origin(), &hanging.at()));
    let boxed_in = Level::new()
        .put(1, 1, 0, BlockKind::ChorusPlant)
        .put(1, 0, 0, BlockKind::EndStone)
        .put(0, 0, 0, BlockKind::Stone)
        .put(0, 2, 0, BlockKind::Stone);
    assert!(!can_survive(plant, origin(), &boxed_in.at()));
    assert_eq!(
        update_shape(plant, origin(), Face::Down, &Level::new().at()),
        Shaped::Recheck
    );
    assert!(is_deferred(plant));
}

#[test]
fn chorus_flower_survival_follows_the_vanilla_rules() {
    let flower = BlockKind::ChorusFlower.default_state();
    let on_end_stone = Level::new().put(0, 0, 0, BlockKind::EndStone);
    assert!(can_survive(flower, origin(), &on_end_stone.at()));
    let on_plant = Level::new().put(0, 0, 0, BlockKind::ChorusPlant);
    assert!(can_survive(flower, origin(), &on_plant.at()));
    let on_stone = Level::new().put(0, 0, 0, BlockKind::Stone);
    assert!(!can_survive(flower, origin(), &on_stone.at()));
    let side = Level::new().put(1, 1, 0, BlockKind::ChorusPlant);
    assert!(can_survive(flower, origin(), &side.at()));
    let two_sides =
        Level::new()
            .put(1, 1, 0, BlockKind::ChorusPlant)
            .put(-1, 1, 0, BlockKind::ChorusPlant);
    assert!(!can_survive(flower, origin(), &two_sides.at()));
    let blocked_side =
        Level::new()
            .put(1, 1, 0, BlockKind::ChorusPlant)
            .put(0, 1, 1, BlockKind::Stone);
    assert!(!can_survive(flower, origin(), &blocked_side.at()));
    assert!(!can_survive(flower, origin(), &Level::new().at()));
    assert_eq!(
        update_shape(flower, origin(), Face::Down, &Level::new().at()),
        Shaped::Recheck
    );
    assert_eq!(
        update_shape(flower, origin(), Face::Up, &Level::new().at()),
        Shaped::Same
    );
}

#[test]
fn hanging_roots_are_destroyed_at_once_and_hanging_moss_is_rechecked() {
    let roots = BlockKind::HangingRoots.default_state();
    let held = Level::new().put(0, 2, 0, BlockKind::Stone);
    assert!(can_survive(roots, origin(), &held.at()));
    assert_eq!(
        update_shape(roots, origin(), Face::Up, &Level::new().at()),
        Shaped::Destroy
    );
    let moss = BlockKind::PaleHangingMoss.default_state();
    assert!(can_survive(moss, origin(), &held.at()));
    assert_eq!(
        update_shape(moss, origin(), Face::Up, &Level::new().at()),
        Shaped::Recheck
    );
    let chained = Level::new().put(0, 2, 0, BlockKind::PaleHangingMoss);
    assert!(can_survive(moss, origin(), &chained.at()));
    assert!(is_deferred(moss));
}

#[test]
fn hooks_shelf_mushrooms_buttons_and_levers_are_destroyed_when_their_support_goes() {
    let backed = Level::new().put(0, 1, 1, BlockKind::Stone);
    let bare = Level::new();
    let hook = state(BlockKind::TripwireHook, &[("facing", "north")]);
    let shelf = state(BlockKind::ShelfMushroom, &[("facing", "north")]);
    let wall_button = state(
        BlockKind::StoneButton,
        &[("face", "wall"), ("facing", "north")],
    );
    let wall_lever = state(BlockKind::Lever, &[("face", "wall"), ("facing", "north")]);
    for attached in [hook, shelf, wall_button, wall_lever] {
        assert!(can_survive(attached, origin(), &backed.at()));
        assert_eq!(
            update_shape(attached, origin(), Face::South, &bare.at()),
            Shaped::Destroy
        );
    }
    let floor_button = state(
        BlockKind::StoneButton,
        &[("face", "floor"), ("facing", "north")],
    );
    let ceiling_button = state(
        BlockKind::StoneButton,
        &[("face", "ceiling"), ("facing", "north")],
    );
    let floor = Level::new().put(0, 0, 0, BlockKind::Stone);
    let roof = Level::new().put(0, 2, 0, BlockKind::Stone);
    assert!(can_survive(floor_button, origin(), &floor.at()));
    assert!(!can_survive(floor_button, origin(), &roof.at()));
    assert!(can_survive(ceiling_button, origin(), &roof.at()));
    assert_eq!(
        update_shape(floor_button, origin(), Face::Down, &bare.at()),
        Shaped::Destroy
    );
    assert_eq!(
        update_shape(ceiling_button, origin(), Face::Up, &bare.at()),
        Shaped::Destroy
    );
}

#[test]
fn a_shelf_mushroom_is_placed_against_the_first_looked_at_support() {
    let level = Level::new()
        .put(0, 1, 1, BlockKind::Stone)
        .put(0, 1, -1, BlockKind::Stone);
    let placed = adjust(
        BlockKind::ShelfMushroom.default_state(),
        origin(),
        &click(Face::Up),
        &level.at(),
    )
    .expect("a support exists");
    assert_eq!(placed.state.property("facing"), Some("north"));
    assert!(
        adjust(
            BlockKind::ShelfMushroom.default_state(),
            origin(),
            &click(Face::Up),
            &Level::new().at()
        )
        .is_none()
    );
}

#[test]
fn a_lichen_loses_the_face_whose_support_goes_and_dies_with_the_last_one() {
    for kind in [
        BlockKind::GlowLichen,
        BlockKind::SculkVein,
        BlockKind::ResinClump,
    ] {
        let both = state(
            kind,
            &[
                ("north", "true"),
                ("down", "true"),
                ("waterlogged", "false"),
            ],
        );
        let down_only = Level::new().put(0, 0, 0, BlockKind::Stone);
        assert!(!can_survive(both, origin(), &down_only.at()));
        let Shaped::Changed(next) = update_shape(both, origin(), Face::North, &down_only.at())
        else {
            panic!("the north face goes");
        };
        assert_eq!(next.property("north"), Some("false"));
        assert_eq!(next.property("down"), Some("true"));
        assert_eq!(
            update_shape(next, origin(), Face::Down, &Level::new().at()),
            Shaped::Destroy
        );
        assert_eq!(
            update_shape(next, origin(), Face::North, &down_only.at()),
            Shaped::Same
        );
    }
}

#[test]
fn a_kelp_outside_full_water_and_a_lily_pad_without_water_are_refused() {
    let stone = Level::new().put(0, 0, 0, BlockKind::Stone);
    assert!(
        adjust(
            BlockKind::Kelp.default_state(),
            origin(),
            &click(Face::Up),
            &stone.at()
        )
        .is_none()
    );
    let flowing = Level::new().put(0, 0, 0, BlockKind::Stone).with(
        0,
        1,
        0,
        state(BlockKind::Water, &[("level", "2")]),
    );
    assert!(
        adjust(
            BlockKind::Kelp.default_state(),
            origin(),
            &click(Face::Up),
            &flowing.at()
        )
        .is_none()
    );
    let still = Level::new()
        .put(0, 0, 0, BlockKind::Stone)
        .put(0, 1, 0, BlockKind::Water);
    assert!(
        adjust(
            BlockKind::Kelp.default_state(),
            origin(),
            &click(Face::Up),
            &still.at()
        )
        .is_some()
    );
    assert!(
        adjust(
            BlockKind::LilyPad.default_state(),
            origin(),
            &click(Face::Up),
            &stone.at()
        )
        .is_none()
    );
    let pond = Level::new().put(0, 0, 0, BlockKind::Water);
    assert!(
        adjust(
            BlockKind::LilyPad.default_state(),
            origin(),
            &click(Face::Up),
            &pond.at()
        )
        .is_some()
    );
}

fn grown_kelp_head() -> BlockStateId {
    state(BlockKind::Kelp, &[("age", "7")])
}

#[test]
fn a_kelp_body_under_a_broken_head_becomes_a_head() {
    let body = BlockKind::KelpPlant.default_state();
    let level = Level::new().put(0, 0, 0, BlockKind::Stone);
    let shaped = update_shape(body, origin(), Face::Up, &level.at());
    let Shaped::Changed(next) = shaped else {
        panic!("{shaped:?}");
    };
    assert_eq!(next.kind(), Some(BlockKind::Kelp));
    assert!(is_growing_plant_head(next));
    assert!(!is_growing_plant_head(body));
    let rolled = growing_plant_head_age(next, 52);
    assert_eq!(rolled.property("age"), Some("2"));
    assert_eq!(growing_plant_head_age(body, 52), body);
}

#[test]
fn a_kelp_head_under_a_new_head_becomes_a_body() {
    let head = grown_kelp_head();
    let level = Level::new()
        .put(0, 0, 0, BlockKind::Stone)
        .put(0, 2, 0, BlockKind::Kelp);
    assert_eq!(
        update_shape(head, origin(), Face::Up, &level.at()),
        Shaped::Changed(BlockKind::KelpPlant.default_state())
    );
    let beside = update_shape(head, origin(), Face::North, &level.at());
    assert_eq!(beside, Shaped::Same);
    let capped = Level::new()
        .put(0, 0, 0, BlockKind::Stone)
        .put(0, 2, 0, BlockKind::KelpPlant);
    assert_eq!(
        update_shape(head, origin(), Face::Up, &capped.at()),
        Shaped::Changed(BlockKind::KelpPlant.default_state())
    );
}

#[test]
fn cave_vines_copy_their_berries_between_head_and_body() {
    let berried_body = state(BlockKind::CaveVinesPlant, &[("berries", "true")]);
    let held = Level::new().put(0, 2, 0, BlockKind::Stone);
    let Shaped::Changed(head) = update_shape(berried_body, origin(), Face::Down, &held.at()) else {
        panic!("body not converted");
    };
    assert_eq!(head.kind(), Some(BlockKind::CaveVines));
    assert_eq!(head.property("berries"), Some("true"));
    let berried_head = state(BlockKind::CaveVines, &[("berries", "true"), ("age", "3")]);
    let below = Level::new()
        .put(0, 2, 0, BlockKind::Stone)
        .put(0, 0, 0, BlockKind::CaveVines);
    let Shaped::Changed(body) = update_shape(berried_head, origin(), Face::Down, &below.at())
    else {
        panic!("head not converted");
    };
    assert_eq!(body.kind(), Some(BlockKind::CaveVinesPlant));
    assert_eq!(body.property("berries"), Some("true"));
}

#[test]
fn weeping_vines_grow_downward_and_a_head_placed_on_a_head_makes_a_body() {
    let level =
        Level::new()
            .put(0, 2, 0, BlockKind::Netherrack)
            .put(0, 0, 0, BlockKind::WeepingVines);
    let placed = adjust(
        BlockKind::WeepingVines.default_state(),
        origin(),
        &click(Face::Down),
        &level.at(),
    )
    .expect("placed");
    assert_eq!(placed.state.kind(), Some(BlockKind::WeepingVinesPlant));
    let lone = Level::new().put(0, 2, 0, BlockKind::Netherrack);
    let placed = adjust(
        BlockKind::WeepingVines.default_state(),
        origin(),
        &click(Face::Down),
        &lone.at(),
    )
    .expect("placed");
    assert_eq!(placed.state.kind(), Some(BlockKind::WeepingVines));
}

#[test]
fn kelp_placed_below_a_kelp_stem_continues_the_stem() {
    let level = Level::new()
        .put(0, 0, 0, BlockKind::Stone)
        .put(0, 1, 0, BlockKind::Water)
        .put(0, 2, 0, BlockKind::KelpPlant);
    let placed = adjust(
        BlockKind::Kelp.default_state(),
        origin(),
        &click(Face::Up),
        &level.at(),
    )
    .expect("placed");
    assert_eq!(placed.state.kind(), Some(BlockKind::KelpPlant));
}

fn connected(state: BlockStateId, face: Face) -> bool {
    state.property(face.name()) == Some("true")
}

#[test]
fn a_chorus_plant_connects_toward_plants_flowers_and_its_end_stone_floor() {
    let plant = state(
        BlockKind::ChorusPlant,
        &[
            ("north", "false"),
            ("east", "false"),
            ("south", "false"),
            ("west", "false"),
            ("up", "false"),
            ("down", "false"),
        ],
    );
    let level = Level::new()
        .put(0, 0, 0, BlockKind::EndStone)
        .put(0, 1, -1, BlockKind::ChorusPlant)
        .put(1, 1, 0, BlockKind::ChorusFlower)
        .put(0, 1, 1, BlockKind::Stone);
    let shaped = |face| update_shape(plant, origin(), face, &level.at());
    let Shaped::Changed(north) = shaped(Face::North) else {
        panic!("north");
    };
    assert!(connected(north, Face::North));
    let Shaped::Changed(east) = shaped(Face::East) else {
        panic!("east");
    };
    assert!(connected(east, Face::East));
    let Shaped::Changed(down) = shaped(Face::Down) else {
        panic!("down");
    };
    assert!(connected(down, Face::Down));
    assert_eq!(shaped(Face::South), Shaped::Same);
    assert_eq!(shaped(Face::Up), Shaped::Same);
    let unsupported = Level::new().put(0, 1, -1, BlockKind::ChorusPlant);
    assert_eq!(
        update_shape(plant, origin(), Face::North, &unsupported.at()),
        Shaped::Recheck
    );
}

#[test]
fn a_placed_chorus_plant_sets_all_six_connections() {
    let level = Level::new()
        .put(0, 0, 0, BlockKind::EndStone)
        .put(0, 2, 0, BlockKind::ChorusPlant)
        .put(-1, 1, 0, BlockKind::ChorusFlower)
        .put(0, 1, 1, BlockKind::Stone);
    let placed = adjust(
        BlockKind::ChorusPlant.default_state(),
        origin(),
        &click(Face::Up),
        &level.at(),
    )
    .expect("placed")
    .state;
    for (face, expected) in [
        (Face::Down, true),
        (Face::Up, true),
        (Face::West, true),
        (Face::North, false),
        (Face::East, false),
        (Face::South, false),
    ] {
        assert_eq!(connected(placed, face), expected, "{face:?}");
    }
}

fn moss(tip: &str) -> BlockStateId {
    state(BlockKind::PaleHangingMoss, &[("tip", tip)])
}

#[test]
fn stacked_hanging_moss_keeps_the_tip_only_on_the_lowest() {
    let level = Level::new().put(0, 2, 0, BlockKind::Stone);
    let placed = adjust(
        BlockKind::PaleHangingMoss.default_state(),
        origin(),
        &click(Face::Down),
        &level.at(),
    )
    .expect("placed")
    .state;
    assert_eq!(placed.property("tip"), Some("true"));
    let stacked = Level::new().put(0, 2, 0, BlockKind::Stone).with(
        0,
        0,
        0,
        BlockKind::PaleHangingMoss.default_state(),
    );
    let placed = adjust(
        BlockKind::PaleHangingMoss.default_state(),
        origin(),
        &click(Face::Down),
        &stacked.at(),
    )
    .expect("placed")
    .state;
    assert_eq!(placed.property("tip"), Some("false"));
    assert_eq!(
        update_shape(moss("true"), origin(), Face::Down, &stacked.at()),
        Shaped::Changed(moss("false"))
    );
    let open = Level::new().put(0, 2, 0, BlockKind::Stone);
    assert_eq!(
        update_shape(moss("false"), origin(), Face::Down, &open.at()),
        Shaped::Changed(moss("true"))
    );
    assert_eq!(
        update_shape(moss("true"), origin(), Face::Down, &open.at()),
        Shaped::Same
    );
}

#[test]
fn a_dirt_path_is_rechecked_under_a_solid_block_but_not_under_a_gate() {
    let path = BlockKind::DirtPath.default_state();
    assert!(is_deferred(path));
    assert!(can_survive(path, origin(), &Level::new().at()));
    let capped = Level::new().put(0, 2, 0, BlockKind::Stone);
    assert!(!can_survive(path, origin(), &capped.at()));
    assert_eq!(
        update_shape(path, origin(), Face::Up, &capped.at()),
        Shaped::Recheck
    );
    assert_eq!(
        update_shape(path, origin(), Face::North, &capped.at()),
        Shaped::Same
    );
    let gate = Level::new().put(0, 2, 0, BlockKind::OakFenceGate);
    assert!(can_survive(path, origin(), &gate.at()));
    assert_eq!(
        update_shape(path, origin(), Face::Up, &gate.at()),
        Shaped::Same
    );
    assert_eq!(
        survival_replacement(path),
        Some(BlockKind::Dirt.default_state())
    );
    assert_eq!(survival_replacement(BlockKind::Kelp.default_state()), None);
}

#[test]
fn a_dirt_path_placed_under_a_solid_block_becomes_dirt() {
    let capped = Level::new().put(0, 2, 0, BlockKind::Stone);
    let placed = adjust(
        BlockKind::DirtPath.default_state(),
        origin(),
        &click(Face::Up),
        &capped.at(),
    )
    .expect("placed");
    assert_eq!(placed.state, BlockKind::Dirt.default_state());
    let open = adjust(
        BlockKind::DirtPath.default_state(),
        origin(),
        &click(Face::Up),
        &Level::new().at(),
    )
    .expect("placed");
    assert_eq!(open.state, BlockKind::DirtPath.default_state());
}

#[test]
fn a_huge_mushroom_hides_the_faces_it_shares_with_its_own_kind_only() {
    let level = Level::new().put(-1, 1, 0, BlockKind::RedMushroomBlock).put(
        0,
        1,
        1,
        BlockKind::BrownMushroomBlock,
    );
    let placed = adjust(
        BlockKind::RedMushroomBlock.default_state(),
        origin(),
        &click(Face::East),
        &level.at(),
    )
    .expect("placed")
    .state;
    assert_eq!(placed.property("west"), Some("false"));
    assert_eq!(placed.property("south"), Some("true"));
    assert_eq!(placed.property("east"), Some("true"));
    let first = BlockKind::RedMushroomBlock.default_state();
    let beside = Level::new().put(1, 1, 0, BlockKind::RedMushroomBlock);
    let Shaped::Changed(next) = update_shape(first, origin(), Face::East, &beside.at()) else {
        panic!("not hidden");
    };
    assert_eq!(next.property("east"), Some("false"));
    let hidden = next;
    let other = Level::new().put(1, 1, 0, BlockKind::BrownMushroomBlock);
    assert_eq!(
        update_shape(hidden, origin(), Face::East, &other.at()),
        Shaped::Same
    );
    assert_eq!(
        update_shape(first, origin(), Face::East, &other.at()),
        Shaped::Same
    );
    let stem = BlockKind::MushroomStem.default_state();
    let stem_beside = Level::new().put(0, 1, 1, BlockKind::MushroomStem);
    let Shaped::Changed(next) = update_shape(stem, origin(), Face::South, &stem_beside.at()) else {
        panic!("stem");
    };
    assert_eq!(next.property("south"), Some("false"));
}
