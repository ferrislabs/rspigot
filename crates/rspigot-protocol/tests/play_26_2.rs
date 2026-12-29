use std::fmt::Debug;

use rspigot_nbt::Tag;
use rspigot_protocol::codec::{Angle, Position, decode_exact};
use rspigot_protocol::ids::play::serverbound as sb;
use rspigot_protocol::play::chat::FilterMask;
use rspigot_protocol::play::chunk::LightData;
use rspigot_protocol::play::commands::{
    ArgumentParser, CommandNode, CommandNodeKind, SimpleParser, StringKind, parser,
};
use rspigot_protocol::play::entity::{
    Animate, DeltaStep, EntityPositionSync, MoveEntityPos, MoveEntityPosRot, MoveEntityRot,
    PositionPath, PositionStep, VecDelta,
};
use rspigot_protocol::play::inventory::SlotDisplay;
use rspigot_protocol::play::player::CommonPlayerSpawnInfo;
use rspigot_protocol::play::progress::{
    AdvancementData, AdvancementDisplay, PositionedAdvancement,
};
use rspigot_protocol::play::serverbound::{
    AcceptTeleportation, PlayerAction, PlayerActionKind, ServerboundPlay, SignTextSlot, SignUpdate,
    Swing,
};
use rspigot_protocol::play::slot::{DataComponentPatch, ItemStackTemplate};
use rspigot_protocol::play::types::{
    ByteBitSet, Direction, GameMode, Hand, Holder, HolderSet, Vec3,
};
use rspigot_protocol::play::world::{
    Explode, LevelParticles, ParticleOptions, ParticleRandomization,
};
use rspigot_protocol::types::Text;
use rspigot_protocol::{Decode, Encode, Protocol};

const OLD: Protocol = Protocol::V26_2;
const REFERENCE: Protocol = Protocol::V26_3;

fn bytes<T: Encode + ?Sized>(protocol: Protocol, value: &T) -> Vec<u8> {
    let mut out = Vec::new();
    value.encode(protocol, &mut out);
    out
}

fn assert_forms<T: Encode + Decode + PartialEq + Debug>(
    value: &T,
    reference: &[u8],
    old: &[u8],
    read_back: &T,
) {
    assert_eq!(bytes(REFERENCE, value), reference);
    assert_eq!(&decode_exact::<T>(REFERENCE, reference).unwrap(), value);
    assert_eq!(bytes(OLD, value), old);
    assert_eq!(&decode_exact::<T>(OLD, old).unwrap(), read_back);
}

fn join(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn f64s(values: &[f64]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

fn f32s(values: &[f32]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

fn i16s(values: &[i16]) -> Vec<u8> {
    values.iter().flat_map(|v| v.to_be_bytes()).collect()
}

fn text(value: &str) -> Vec<u8> {
    let mut out = vec![value.len() as u8];
    out.extend(value.as_bytes());
    out
}

#[test]
fn mv_2_entity_position_sync_writes_the_end_position_and_a_zero_delta() {
    let end = Vec3::new(1.0, 2.0, 3.0);
    let packet = EntityPositionSync {
        entity_id: 7,
        position: PositionPath::Linear(end),
        y_rot: 90.0,
        x_rot: -45.0,
        y_head_rot: 0.0,
        on_ground: true,
    };
    let tail = join(&[&f32s(&[90.0, -45.0]), &[1]]);
    let reference = join(&[&[7, 0], &f64s(&[1.0, 2.0, 3.0]), &tail]);
    let old = join(&[&[7], &f64s(&[1.0, 2.0, 3.0, 0.0, 0.0, 0.0]), &tail]);
    assert_forms(&packet, &reference, &old, &packet);

    let stepped = EntityPositionSync {
        position: PositionPath::Stepped(vec![
            PositionStep {
                position: Vec3::new(9.0, 9.0, 9.0),
                tick_offset: 1,
            },
            PositionStep {
                position: end,
                tick_offset: 2,
            },
        ]),
        ..packet
    };
    assert_eq!(bytes(OLD, &stepped), old);
}

fn two_steps() -> VecDelta {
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

const LINEAR: VecDelta = VecDelta::Linear {
    xa: 5,
    ya: -6,
    za: 7,
};

#[test]
fn mv_2_move_entity_pos_has_no_properties_and_ends_with_on_ground() {
    let packet = MoveEntityPos {
        entity_id: 7,
        on_ground: true,
        delta: LINEAR,
    };
    let reference = join(&[&[7, 1], &i16s(&[5, -6, 7])]);
    let old = join(&[&[7], &i16s(&[5, -6, 7]), &[1]]);
    assert_forms(&packet, &reference, &old, &packet);

    let stepped = MoveEntityPos {
        delta: two_steps(),
        ..packet
    };
    assert_eq!(bytes(OLD, &stepped), join(&[&[7], &i16s(&[5, 7, 9]), &[1]]));
}

#[test]
fn mv_2_move_entity_pos_rot_has_no_properties_and_ends_with_on_ground() {
    let packet = MoveEntityPosRot {
        entity_id: 7,
        on_ground: false,
        delta: LINEAR,
        y_rot: Angle(10),
        x_rot: Angle(20),
    };
    let reference = join(&[&[7, 0], &i16s(&[5, -6, 7]), &[10, 20]]);
    let old = join(&[&[7], &i16s(&[5, -6, 7]), &[10, 20, 0]]);
    assert_forms(&packet, &reference, &old, &packet);
}

#[test]
fn mv_2_move_entity_rot_writes_on_ground_last() {
    let packet = MoveEntityRot {
        entity_id: 7,
        on_ground: true,
        y_rot: Angle(10),
        x_rot: Angle(20),
    };
    assert_forms(&packet, &[7, 1, 10, 20], &[7, 10, 20, 1], &packet);
}

#[test]
fn mv_2_level_particles_writes_the_particle_last_with_one_speed() {
    let packet = LevelParticles {
        particle: ParticleOptions {
            kind: 23,
            data: vec![0xAB],
        },
        override_limiter: true,
        always_show: false,
        x: 1.0,
        y: 2.0,
        z: 3.0,
        x_dist: 4.0,
        y_dist: 5.0,
        z_dist: 6.0,
        x_max_speed: 7.0,
        y_max_speed: 7.0,
        z_max_speed: 7.0,
        count: 300,
        randomization: ParticleRandomization::Default,
    };
    let position = join(&[&f64s(&[1.0, 2.0, 3.0]), &f32s(&[4.0, 5.0, 6.0])]);
    let reference = join(&[
        &[23, 0xAB, 1, 0],
        &position,
        &f32s(&[7.0, 7.0, 7.0]),
        &[0xAC, 0x02, 0],
    ]);
    let old = join(&[
        &[1, 0],
        &position,
        &f32s(&[7.0]),
        &300i32.to_be_bytes(),
        &[23, 0xAB],
    ]);
    assert_eq!(bytes(REFERENCE, &packet), reference);
    assert_eq!(bytes(OLD, &packet), old);
}

#[test]
fn mv_2_explode_has_no_play_sound_flag_and_is_silent_by_name() {
    let packet = Explode {
        x: 0.5,
        y: 64.0,
        z: -1.5,
        radius: 3.0,
        block_count: 7,
        knockback: None,
        particle: ParticleOptions {
            kind: 23,
            data: Vec::new(),
        },
        sound: Holder::Reference(511),
        block_particles: Vec::new(),
        play_sound: true,
    };
    let head = join(&[
        &f64s(&[0.5, 64.0, -1.5]),
        &f32s(&[3.0]),
        &7i32.to_be_bytes(),
        &[0, 23],
    ]);
    let loud = join(&[&head, &[0x80, 0x04, 0]]);
    assert_eq!(bytes(REFERENCE, &packet), join(&[&loud, &[1]]));
    assert_eq!(bytes(OLD, &packet), loud);

    let silent = Explode {
        play_sound: false,
        ..packet
    };
    assert_eq!(bytes(REFERENCE, &silent), join(&[&loud, &[0]]));
    assert_eq!(
        bytes(OLD, &silent),
        join(&[&head, &[0], &text("minecraft:intentionally_empty"), &[0, 0]])
    );
}

fn display() -> AdvancementDisplay {
    AdvancementDisplay {
        title: Text(Tag::String("t".into())),
        description: Text(Tag::String("d".into())),
        icon: ItemStackTemplate {
            item: 3,
            count: 1,
            components: DataComponentPatch::EMPTY,
        },
        frame: 1,
        show_toast: true,
        hidden: false,
        background: Some("b".to_owned()),
    }
}

#[test]
fn mv_2_update_advancements_moves_the_position_into_the_display() {
    let packet = PositionedAdvancement {
        id: "a:b".to_owned(),
        advancement: AdvancementData {
            parent: Some("a:a".to_owned()),
            display: Some(display()),
            requirements: vec![vec!["x".to_owned()]],
            telemetry: true,
        },
        x: 1.5,
        y: -2.0,
    };
    let head = join(&[
        &text("a:b"),
        &[1],
        &text("a:a"),
        &[1],
        &bytes(REFERENCE, &display()),
    ]);
    let tail = join(&[&[1, 1], &text("x"), &[1]]);
    let position = f32s(&[1.5, -2.0]);
    let reference = join(&[&head, &tail, &position]);
    let old = join(&[&head, &position, &tail]);
    assert_forms(&packet, &reference, &old, &packet);

    let hidden = PositionedAdvancement {
        advancement: AdvancementData {
            display: None,
            ..packet.advancement.clone()
        },
        ..packet
    };
    let head = join(&[&text("a:b"), &[1], &text("a:a"), &[0]]);
    let unplaced = PositionedAdvancement {
        x: 0.0,
        y: 0.0,
        ..hidden.clone()
    };
    assert_forms(
        &hidden,
        &join(&[&head, &tail, &position]),
        &join(&[&head, &tail]),
        &unplaced,
    );
}

#[test]
fn mv_2_login_writes_the_previous_game_mode_as_a_signed_byte() {
    let info = |previous| CommonPlayerSpawnInfo {
        dimension_type: 1,
        dimension: "a:b".to_owned(),
        seed: 5,
        game_mode: GameMode::Creative,
        previous_game_mode: previous,
        is_debug: false,
        is_flat: true,
        last_death_location: None,
        portal_cooldown: 2,
        sea_level: 63,
    };
    let head = join(&[&[1], &text("a:b"), &5i64.to_be_bytes(), &[1]]);
    let tail: &[u8] = &[0, 1, 0, 2, 63];
    for (previous, reference, old) in [
        (None, 0u8, 0xFFu8),
        (Some(GameMode::Survival), 1, 0),
        (Some(GameMode::Spectator), 4, 3),
    ] {
        let value = info(previous);
        assert_forms(
            &value,
            &join(&[&head, &[reference], tail]),
            &join(&[&head, &[old], tail]),
            &value,
        );
    }
}

fn parser_node(value: ArgumentParser) -> CommandNode {
    CommandNode {
        kind: CommandNodeKind::Argument {
            name: "a".to_owned(),
            parser: value,
            suggestions: None,
        },
        executable: true,
        restricted: false,
        children: Vec::new(),
        redirect: None,
    }
}

fn simple(id: i32) -> ArgumentParser {
    ArgumentParser::Simple(SimpleParser::new(id).unwrap())
}

#[test]
fn mv_2_commands_renumbers_the_dialog_and_uuid_parsers() {
    for (id, reference, old) in [
        (parser::LOOT_MODIFIER, 54u8, 54u8),
        (parser::DIALOG, 58, 55),
        (parser::UUID, 61, 56),
    ] {
        let value = parser_node(simple(id));
        assert_forms(
            &value,
            &[6, 0, 1, b'a', reference],
            &[6, 0, 1, b'a', old],
            &value,
        );
    }
}

#[test]
fn mv_2_commands_never_writes_a_parser_the_client_lacks() {
    for id in [
        parser::CONTEXT_FLOAT_PROVIDER,
        parser::CONTEXT_INT_PROVIDER,
        parser::SLOT_SOURCE,
        parser::FEATURE,
        parser::SWING_ANIMATION,
    ] {
        let value = simple(id);
        assert!(!value.exists_in(OLD));
        assert!(value.exists_in(REFERENCE));
        assert_eq!(bytes(REFERENCE, &value), [id as u8]);
        assert_eq!(
            bytes(OLD, &value),
            bytes(OLD, &ArgumentParser::String(StringKind::SingleWord))
        );
    }
    assert!(simple(parser::DIALOG).exists_in(OLD));
    for wire_id in [57u8, 61] {
        assert!(decode_exact::<ArgumentParser>(OLD, &[wire_id]).is_err());
    }
}

#[test]
fn mv_2_light_update_writes_the_masks_as_long_arrays() {
    let light = LightData {
        sky_y_mask: ByteBitSet::from_bits([3]),
        block_y_mask: ByteBitSet::default(),
        empty_sky_y_mask: ByteBitSet::from_bits([70]),
        empty_block_y_mask: ByteBitSet::from_bits([0, 9]),
        sky_updates: Vec::new(),
        block_updates: Vec::new(),
    };
    let reference: &[u8] = &[1, 8, 0, 9, 0, 0, 0, 0, 0, 0, 0, 0, 0x40, 2, 1, 2, 0, 0];
    let old = join(&[
        &[1],
        &8i64.to_be_bytes(),
        &[0, 2],
        &0i64.to_be_bytes(),
        &64i64.to_be_bytes(),
        &[1],
        &0x201i64.to_be_bytes(),
        &[0, 0],
    ]);
    assert_forms(&light, reference, &old, &light);
}

#[test]
fn mv_2_player_chat_writes_the_filter_mask_as_a_long_array() {
    let mask = FilterMask::PartiallyFiltered(ByteBitSet::from_bits([3]));
    let old = join(&[&[2, 1], &8i64.to_be_bytes()]);
    assert_forms(&mask, &[2, 1, 8], &old, &mask);
}

#[test]
fn mv_2_slot_display_tag_is_a_bare_identifier() {
    let tag = SlotDisplay::Tag(HolderSet::Tag("x:y".to_owned()));
    let reference = join(&[&[6, 0], &text("x:y")]);
    let old = join(&[&[6], &text("x:y")]);
    assert_forms(&tag, &reference, &old, &tag);

    let direct = SlotDisplay::Tag(HolderSet::Ids(vec![3, 300]));
    let composite = SlotDisplay::Composite(vec![SlotDisplay::Item(3), SlotDisplay::Item(300)]);
    assert_forms(
        &direct,
        &[6, 3, 3, 0xAC, 0x02],
        &[10, 2, 4, 3, 4, 0xAC, 0x02],
        &composite,
    );
}

#[test]
fn mv_2_animate_renumbers_the_actions() {
    for (action, old) in [
        (Animate::WAKE_UP, 2u8),
        (Animate::CRITICAL_HIT, 4),
        (Animate::MAGIC_CRITICAL_HIT, 5),
    ] {
        let value = Animate {
            entity_id: 7,
            action,
        };
        assert_forms(&value, &[7, action], &[7, old], &value);
    }
    for (action, old) in [
        (Animate::SWING_MAIN_HAND, 0u8),
        (Animate::SWING_OFF_HAND, 3),
    ] {
        let value = Animate {
            entity_id: 7,
            action,
        };
        assert_eq!(bytes(OLD, &value), [7, old]);
        assert_eq!(decode_exact::<Animate>(OLD, &[7, old]).unwrap(), value);
    }
}

#[test]
fn mv_2_accept_teleportation_reads_the_id_alone() {
    let packet = AcceptTeleportation {
        teleport_id: 300,
        x: 1.0,
        y: 2.0,
        z: 3.0,
        y_rot: 4.0,
        x_rot: 5.0,
    };
    let reference = join(&[&[0xAC, 0x02], &f64s(&[1.0, 2.0, 3.0]), &f32s(&[4.0, 5.0])]);
    let bare = AcceptTeleportation {
        teleport_id: 300,
        x: 0.0,
        y: 0.0,
        z: 0.0,
        y_rot: 0.0,
        x_rot: 0.0,
    };
    assert_forms(&packet, &reference, &[0xAC, 0x02], &bare);
}

#[test]
fn mv_2_sign_update_reads_the_side_before_the_lines() {
    for (slot, flag) in [(SignTextSlot::Front, 1u8), (SignTextSlot::Back, 0)] {
        let packet = SignUpdate {
            pos: Position { x: 1, y: 2, z: 3 },
            lines: ["a".into(), "b".into(), "".into(), "d".into()],
            slot,
        };
        let pos = bytes(REFERENCE, &packet.pos);
        let lines = join(&[&text("a"), &text("b"), &text(""), &text("d")]);
        let reference = join(&[&pos, &lines, &[flag]]);
        let old = join(&[&pos, &[flag], &lines]);
        assert_forms(&packet, &reference, &old, &packet);
    }
}

#[test]
fn mv_2_player_action_has_no_change_direction_rank() {
    let pos = Position { x: 1, y: 2, z: 3 };
    for (action, reference, old) in [
        (PlayerActionKind::StartDestroyBlock, 0u8, 0u8),
        (PlayerActionKind::AbortDestroyBlock, 2, 1),
        (PlayerActionKind::SwapItemWithOffhand, 7, 6),
        (PlayerActionKind::Stab, 8, 7),
    ] {
        let packet = PlayerAction {
            action,
            pos,
            direction: Direction::Up,
            sequence: 9,
        };
        let tail = join(&[&bytes(REFERENCE, &pos), &[1, 9]]);
        assert_forms(
            &packet,
            &join(&[&[reference], &tail]),
            &join(&[&[old], &tail]),
            &packet,
        );
    }
}

#[test]
fn mv_2_swing_is_decoded_for_26_2_alone() {
    let id = sb::SWING.id(OLD).unwrap();
    assert_eq!(
        ServerboundPlay::decode(OLD, id, &[1]).unwrap(),
        ServerboundPlay::Swing(Swing {
            hand: Hand::OffHand
        })
    );
    assert_eq!(
        bytes(
            OLD,
            &Swing {
                hand: Hand::MainHand
            }
        ),
        [0]
    );
    assert_eq!(sb::SWING.id(REFERENCE), None);
    assert_eq!(sb::PUNCH.id(OLD), None);
}
