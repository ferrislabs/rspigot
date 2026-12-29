use rspigot_protocol::codec::{Angle, decode_exact};
use rspigot_protocol::common;
use rspigot_protocol::play::chunk::{
    ChunkSection, PaletteStrategy, PalettedContainer, decode_sections, pack_entries,
    unpack_entries, write_sections,
};
use rspigot_protocol::play::entity::{
    AddEntityMotion, DeltaStep, EntityPositionSync, MoveEntityPos, MoveEntityPosRot, PositionPath,
    PositionStep, VecDelta,
};
use rspigot_protocol::play::player::{CommonPlayerSpawnInfo, Login, Respawn, Transfer};
use rspigot_protocol::play::types::{GameMode, Holder, LpVec3, Vec3};
use rspigot_protocol::play::world::{Explode, ParticleOptions};
use rspigot_protocol::{Decode, Encode, Protocol};

const NEW: [Protocol; 2] = [Protocol::V26_4, Protocol::V26_4_1];

fn bytes<T: Encode>(protocol: Protocol, value: &T) -> Vec<u8> {
    let mut out = Vec::new();
    value.encode(protocol, &mut out);
    out
}

fn read<T: Decode>(protocol: Protocol, data: &[u8]) -> T {
    decode_exact(protocol, data).unwrap()
}

#[test]
fn mv_27_explode_in_the_26_4_form() {
    let packet = Explode {
        x: 0.5,
        y: 64.0,
        z: -1.5,
        radius: 3.0,
        block_count: 7,
        knockback: Some((0.25, 0.5, 0.0)),
        particle: ParticleOptions {
            kind: 23,
            data: Vec::new(),
        },
        sound: Holder::Reference(511),
        block_particles: Vec::new(),
        play_sound: true,
    };
    let silent = Explode {
        play_sound: false,
        ..packet.clone()
    };
    let mut head = Vec::new();
    for value in [0.5f64, 64.0, -1.5] {
        head.extend(value.to_be_bytes());
    }
    head.extend(3.0f32.to_be_bytes());
    head.extend(7i32.to_be_bytes());

    let mut old = head.clone();
    old.push(1);
    for value in [0.25f64, 0.5, 0.0] {
        old.extend(value.to_be_bytes());
    }
    old.extend([23, 0x80, 0x04, 0, 1]);
    assert_eq!(bytes(Protocol::V26_3, &packet), old);

    let mut loud = head.clone();
    loud.extend([1, 23, 1, 0x80, 0x04, 0]);
    let mut quiet = head;
    quiet.extend([1, 23, 0, 0]);
    for protocol in NEW {
        assert_eq!(bytes(protocol, &packet), loud);
        assert_eq!(bytes(protocol, &silent), quiet);
    }
}

fn steps() -> VecDelta {
    VecDelta::Stepped(vec![
        DeltaStep {
            ticks: 1,
            xa: 1,
            ya: 2,
            za: 3,
        },
        DeltaStep {
            ticks: 2,
            xa: 4,
            ya: 5,
            za: 6,
        },
    ])
}

const STEP_BYTES: [u8; 14] = [1, 0, 1, 0, 2, 0, 3, 2, 0, 4, 0, 5, 0, 6];

#[test]
fn mv_40_a_stepped_relative_move_starts_with_start_immediately() {
    let pos = MoveEntityPos {
        entity_id: 3,
        on_ground: false,
        delta: steps(),
    };
    let rot = MoveEntityPosRot {
        entity_id: 3,
        on_ground: false,
        delta: steps(),
        y_rot: Angle(10),
        x_rot: Angle(20),
    };
    let old = [&[3, 4][..], &STEP_BYTES].concat();
    assert_eq!(bytes(Protocol::V26_3, &pos), old);
    assert_eq!(bytes(Protocol::V26_3, &rot), [&old[..], &[10, 20]].concat());
    let linear = MoveEntityPos {
        delta: VecDelta::ZERO,
        ..pos.clone()
    };
    let new = [&[3, 4, 0][..], &STEP_BYTES].concat();
    for protocol in NEW {
        assert_eq!(bytes(protocol, &pos), new);
        assert_eq!(bytes(protocol, &rot), [&new[..], &[10, 20]].concat());
        assert_eq!(read::<MoveEntityPos>(protocol, &new), pos);
        assert_eq!(
            read::<MoveEntityPosRot>(protocol, &bytes(protocol, &rot)),
            rot
        );
        assert_eq!(bytes(protocol, &linear), [3, 0, 0, 0, 0, 0, 0, 0]);
    }
    assert_eq!(bytes(Protocol::V26_3, &linear), [3, 0, 0, 0, 0, 0, 0, 0]);
}

#[test]
fn mv_40_a_stepped_position_path_ends_with_start_immediately() {
    let step = |tick_offset| PositionStep {
        position: Vec3::ZERO,
        tick_offset,
    };
    let sync = EntityPositionSync {
        entity_id: 2,
        position: PositionPath::Stepped(vec![step(3), step(4)]),
        y_rot: 0.0,
        x_rot: 0.0,
        y_head_rot: 0.0,
        on_ground: true,
    };
    let mut steps = vec![2, 1, 2];
    for tick in [3, 4] {
        steps.extend([0; 24]);
        steps.push(tick);
    }
    let tail = [0, 0, 0, 0, 0, 0, 0, 0, 1];
    assert_eq!(bytes(Protocol::V26_3, &sync), [&steps[..], &tail].concat());
    let new = [&steps[..], &[0], &tail[..8], &[0; 4], &tail[8..]].concat();
    for protocol in NEW {
        assert_eq!(bytes(protocol, &sync), new);
        assert_eq!(read::<EntityPositionSync>(protocol, &new), sync);
    }
}

#[test]
fn spawn_info_loses_the_seed_and_the_debug_flag() {
    let spawn_info = CommonPlayerSpawnInfo {
        dimension_type: 0,
        dimension: "a:b".into(),
        seed: 0x0102030405060708,
        game_mode: GameMode::Creative,
        previous_game_mode: None,
        is_debug: true,
        is_flat: true,
        last_death_location: None,
        portal_cooldown: 0,
        sea_level: 63,
    };
    let login = Login {
        player_id: 1,
        hardcore: false,
        levels: vec!["a:b".into()],
        max_players: 20,
        chunk_radius: 10,
        simulation_distance: 8,
        reduced_debug_info: false,
        show_death_screen: true,
        do_limited_crafting: false,
        spawn_info: spawn_info.clone(),
        online_mode: true,
        enforces_secure_chat: false,
    };
    let respawn = Respawn {
        spawn_info: spawn_info.clone(),
        data_to_keep: 3,
    };
    let old_info = [
        0, 3, b'a', b':', b'b', 1, 2, 3, 4, 5, 6, 7, 8, 1, 0, 1, 1, 0, 0, 63,
    ];
    let head = [0, 0, 0, 1, 0, 1, 3, b'a', b':', b'b', 20, 10, 8, 0, 1, 0];
    let old_login = [&head[..], &old_info, &[1, 0]].concat();
    let old_respawn = [&old_info[..], &[3]].concat();
    assert_eq!(bytes(Protocol::V26_3, &login), old_login);
    assert_eq!(bytes(Protocol::V26_3, &respawn), old_respawn);
    let trimmed = CommonPlayerSpawnInfo {
        seed: 0,
        is_debug: false,
        ..spawn_info
    };
    for protocol in NEW {
        let new_login = bytes(protocol, &login);
        let new_respawn = bytes(protocol, &respawn);
        assert_eq!(new_login.len(), old_login.len() - 9);
        assert_eq!(new_respawn.len(), old_respawn.len() - 9);
        assert_eq!(read::<Login>(protocol, &new_login).spawn_info, trimmed);
        assert_eq!(read::<Respawn>(protocol, &new_respawn).spawn_info, trimmed);
    }
}

#[test]
fn transfer_ends_with_an_empty_map() {
    let play = Transfer {
        host: "a.b".into(),
        port: 25565,
    };
    let config = common::Transfer {
        host: "a.b".into(),
        port: 25565,
    };
    let old = [3, b'a', b'.', b'b', 0xdd, 0xc7, 0x01];
    assert_eq!(bytes(Protocol::V26_3, &play), old);
    assert_eq!(bytes(Protocol::V26_3, &config), old);
    let new = [&old[..], &[0]].concat();
    let loaded = [&old[..], &[2, 1, b'k', 1, b'v', 1, b'l', 0]].concat();
    for protocol in NEW {
        assert_eq!(bytes(protocol, &play), new);
        assert_eq!(bytes(protocol, &config), new);
        assert_eq!(read::<Transfer>(protocol, &loaded), play);
        assert_eq!(read::<common::Transfer>(protocol, &loaded), config);
    }
}

#[test]
fn mv_27_add_entity_motion_bytes() {
    let still = AddEntityMotion {
        entity_id: 300,
        impulse: LpVec3(Vec3::ZERO),
    };
    let moving = AddEntityMotion {
        entity_id: 300,
        impulse: LpVec3(Vec3::new(1.0, 0.0, 0.0)),
    };
    for protocol in NEW {
        assert_eq!(bytes(protocol, &still), [0xAC, 0x02, 0x00]);
        assert_eq!(
            read::<AddEntityMotion>(protocol, &bytes(protocol, &moving)),
            moving
        );
    }
}

fn two_biomes() -> PalettedContainer<'static> {
    let mut cells = [1; 64];
    cells[1] = 5;
    PalettedContainer::from_entries(&PaletteStrategy::biomes(67), &cells)
}

fn encoded_biomes(protocol: Protocol, container: &PalettedContainer<'_>) -> Vec<u8> {
    let mut out = Vec::new();
    container.encode_biomes(protocol, &mut out);
    out
}

fn longs(data: &[u8]) -> Vec<u64> {
    data.as_chunks::<8>()
        .0
        .iter()
        .map(|word| u64::from_be_bytes(*word))
        .collect()
}

#[test]
fn mv_28_a_two_biome_section_is_written_with_4096_entries() {
    let container = two_biomes();
    let old = [1, 2, 1, 5, 0, 0, 0, 0, 0, 0, 0, 2];
    assert_eq!(bytes(Protocol::V26_3, &container), old);
    assert_eq!(encoded_biomes(Protocol::V26_3, &container), old);
    for protocol in NEW {
        let out = encoded_biomes(protocol, &container);
        assert_eq!(&out[..4], &[1, 2, 1, 5]);
        assert_eq!(out.len(), 4 + 64 * 8);
        let bits = unpack_entries(1, 4096, &longs(&out[4..]));
        let at = |x: usize, y: usize, z: usize| bits[(((y << 4) | z) << 4) | x];
        for (x, y, z) in [(4, 0, 0), (7, 0, 0), (4, 3, 0), (7, 3, 3)] {
            assert_eq!(at(x, y, z), 1);
        }
        for (x, y, z) in [(3, 0, 0), (8, 0, 0), (4, 4, 0), (4, 0, 4)] {
            assert_eq!(at(x, y, z), 0);
        }
        assert_eq!(bits.iter().filter(|bit| **bit == 1).count(), 64);
    }
}

#[test]
fn mv_28_a_single_biome_section_does_not_change() {
    let container = PalettedContainer::single(5);
    for protocol in [Protocol::V26_3, Protocol::V26_4, Protocol::V26_4_1] {
        assert_eq!(encoded_biomes(protocol, &container), [0, 5]);
    }
}

#[test]
fn a_direct_biome_container_becomes_indirect_for_26_4() {
    let cells: Vec<u32> = (0..64).map(|cell| cell % 9).collect();
    let packed = pack_entries(7, &cells);
    let container = PalettedContainer::direct(7, &packed);
    let old = bytes(Protocol::V26_3, &container);
    assert_eq!(old[0], 7);
    assert_eq!(longs(&old[1..]), packed);
    assert_eq!(encoded_biomes(Protocol::V26_3, &container), old);
    for protocol in NEW {
        let out = encoded_biomes(protocol, &container);
        assert_eq!(&out[..11], &[4, 9, 0, 1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(out.len(), 11 + 256 * 8);
    }
}

#[test]
fn a_chunk_section_writes_its_biomes_for_the_protocol() {
    let section = ChunkSection {
        non_empty_block_count: 0,
        fluid_count: 0,
        blocks: PalettedContainer::single(0),
        biomes: two_biomes(),
    };
    let sections = std::slice::from_ref(&section);
    let mut old = Vec::new();
    write_sections(sections, Protocol::V26_3, &mut old);
    assert_eq!(old, [0, 0, 0, 0, 0, 0, 1, 2, 1, 5, 0, 0, 0, 0, 0, 0, 0, 2]);
    for protocol in NEW {
        let strategy = PaletteStrategy::biomes_for(protocol, 67);
        let mut out = Vec::new();
        write_sections(sections, protocol, &mut out);
        assert!(out.ends_with(&encoded_biomes(protocol, &section.biomes)));
        let read = decode_sections(
            protocol,
            &out,
            1,
            &PaletteStrategy::VANILLA_BLOCKS,
            &strategy,
        )
        .unwrap();
        assert_eq!(read[0].biomes.entries(&strategy).len(), 4096);
    }
}
