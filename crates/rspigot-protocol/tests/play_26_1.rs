use rspigot_nbt::Tag;
use rspigot_protocol::codec::decode_exact;
use rspigot_protocol::ids::play::serverbound as sb;
use rspigot_protocol::login::LoginFinished;
use rspigot_protocol::play::player::{CommonPlayerSpawnInfo, Login};
use rspigot_protocol::play::scoreboard::{SetPlayerTeam, TEAM_CHANGE, TeamParameters};
use rspigot_protocol::play::serverbound::{ServerboundPlay, SpectateEntity};
use rspigot_protocol::play::types::GameMode;
use rspigot_protocol::types::{GameProfile, Text};
use rspigot_protocol::{Encode, Protocol};
use uuid::Uuid;

const OLD: Protocol = Protocol::V26_1;
const NEXT: Protocol = Protocol::V26_2;
const REFERENCE: Protocol = Protocol::V26_3;

fn bytes<T: Encode>(protocol: Protocol, value: &T) -> Vec<u8> {
    let mut out = Vec::new();
    value.encode(protocol, &mut out);
    out
}

fn join(parts: &[&[u8]]) -> Vec<u8> {
    parts.concat()
}

fn string(value: &str) -> Vec<u8> {
    let mut out = vec![value.len() as u8];
    out.extend(value.as_bytes());
    out
}

fn text_nbt(value: &str) -> Vec<u8> {
    let mut out = vec![8, 0, value.len() as u8];
    out.extend(value.as_bytes());
    out
}

fn login() -> Login {
    Login {
        player_id: 1,
        hardcore: false,
        levels: vec!["a:b".to_owned()],
        max_players: 20,
        chunk_radius: 10,
        simulation_distance: 8,
        reduced_debug_info: false,
        show_death_screen: true,
        do_limited_crafting: false,
        spawn_info: CommonPlayerSpawnInfo {
            dimension_type: 1,
            dimension: "a:b".to_owned(),
            seed: 5,
            game_mode: GameMode::Creative,
            previous_game_mode: Some(GameMode::Survival),
            is_debug: false,
            is_flat: true,
            last_death_location: None,
            portal_cooldown: 2,
            sea_level: 63,
        },
        online_mode: true,
        enforces_secure_chat: false,
    }
}

fn login_bytes(previous_game_mode: u8, ending: &[u8]) -> Vec<u8> {
    join(&[
        &1i32.to_be_bytes(),
        &[0, 1],
        &string("a:b"),
        &[20, 10, 8, 0, 1, 0],
        &[1],
        &string("a:b"),
        &5i64.to_be_bytes(),
        &[1, previous_game_mode, 0, 1, 0, 2, 63],
        ending,
    ])
}

#[test]
fn mv_3_login_reference_bytes_keep_online_mode() {
    assert_eq!(bytes(REFERENCE, &login()), login_bytes(1, &[1, 0]));
    assert_eq!(bytes(NEXT, &login()), login_bytes(0, &[1, 0]));
}

#[test]
fn mv_3_login_has_no_online_mode_before_26_2() {
    let old = login_bytes(0, &[0]);
    assert_eq!(bytes(OLD, &login()), old);
    let read = decode_exact::<Login>(OLD, &old).unwrap();
    assert!(!read.online_mode);
    assert_eq!(
        read,
        Login {
            online_mode: false,
            ..login()
        }
    );
}

fn team(color: Option<i32>) -> SetPlayerTeam {
    let text = |value: &str| Text(Tag::String(value.into()));
    SetPlayerTeam {
        name: "t".to_owned(),
        method: TEAM_CHANGE,
        parameters: Some(TeamParameters {
            display_name: text("D"),
            prefix: text("P"),
            suffix: text("S"),
            nametag_visibility: 1,
            collision_rule: 2,
            color,
            options: 3,
        }),
        players: Vec::new(),
    }
}

fn team_bytes(rest: &[&[u8]]) -> Vec<u8> {
    let mut out = join(&[&string("t"), &[TEAM_CHANGE]]);
    out.extend(join(rest));
    out
}

#[test]
fn mv_3_set_player_team_reference_bytes_do_not_change() {
    for protocol in [NEXT, REFERENCE] {
        for (color, encoded) in [(Some(12), &[1u8, 12] as &[u8]), (None, &[0])] {
            assert_eq!(
                bytes(protocol, &team(color)),
                team_bytes(&[
                    &text_nbt("D"),
                    &text_nbt("P"),
                    &text_nbt("S"),
                    &[1, 2],
                    encoded,
                    &[3],
                ])
            );
        }
    }
}

#[test]
fn mv_3_set_player_team_uses_the_26_1_order_and_chat_formatting_color() {
    for (color, ordinal) in [(Some(0), 0u8), (Some(12), 12), (Some(15), 15), (None, 21)] {
        assert_eq!(
            bytes(OLD, &team(color)),
            team_bytes(&[
                &text_nbt("D"),
                &[3, 1, 2, ordinal],
                &text_nbt("P"),
                &text_nbt("S"),
            ])
        );
    }
}

fn login_finished() -> LoginFinished {
    LoginFinished {
        profile: GameProfile {
            id: Uuid::from_u128(1),
            name: "Notch".to_owned(),
            properties: Vec::new(),
        },
        session_id: Uuid::from_u128(2),
        options: 0,
    }
}

fn profile_bytes() -> Vec<u8> {
    join(&[Uuid::from_u128(1).as_bytes(), &string("Notch"), &[0]])
}

#[test]
fn mv_3_login_finished_reference_bytes_end_with_the_session_id() {
    let expected = join(&[&profile_bytes(), Uuid::from_u128(2).as_bytes()]);
    for protocol in [NEXT, REFERENCE] {
        assert_eq!(bytes(protocol, &login_finished()), expected);
        assert_eq!(
            decode_exact::<LoginFinished>(protocol, &expected).unwrap(),
            login_finished()
        );
    }
}

#[test]
fn mv_3_login_finished_has_no_session_id_before_26_2() {
    assert_eq!(bytes(OLD, &login_finished()), profile_bytes());
    assert_eq!(
        decode_exact::<LoginFinished>(OLD, &profile_bytes()).unwrap(),
        LoginFinished {
            session_id: Uuid::nil(),
            ..login_finished()
        }
    );
}

#[test]
fn mv_3_spectate_entity_is_a_bare_var_int_in_26_1() {
    let id = sb::SPECTATE_ENTITY.id(OLD).unwrap();
    for (body, entity_id) in [(&[0u8] as &[u8], 0), (&[6], 6), (&[0xAC, 0x02], 300)] {
        assert_eq!(
            ServerboundPlay::decode(OLD, id, body).unwrap(),
            ServerboundPlay::SpectateEntity(SpectateEntity { entity_id })
        );
        assert_eq!(bytes(OLD, &SpectateEntity { entity_id }), body);
    }
    assert!(ServerboundPlay::decode(OLD, id, &[]).is_err());
    assert!(ServerboundPlay::decode(OLD, id, &[6, 0]).is_err());
}

#[test]
fn mv_3_spectate_entity_exists_only_in_26_1() {
    assert_eq!(sb::SPECTATOR_ACTION.id(OLD), None);
    for protocol in Protocol::ALL.iter().copied() {
        assert_eq!(sb::SPECTATE_ENTITY.id(protocol).is_some(), protocol == OLD);
    }
}
