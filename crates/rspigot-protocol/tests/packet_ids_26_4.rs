use rspigot_protocol::Protocol;
use rspigot_protocol::ids::{configuration, login, play};

const NEW: [Protocol; 2] = [Protocol::V26_4, Protocol::V26_4_1];

#[test]
fn mv_10_packet_ids_of_778_and_779() {
    let added = [
        (play::clientbound::ADD_ENTITY_MOTION, 2),
        (login::clientbound::KEY, 1),
        (login::clientbound::SETUP_COMPRESSION, 3),
        (login::clientbound::APPLY_OPTIONS, 6),
        (login::serverbound::OPTIONS_APPLIED, 5),
        (configuration::clientbound::COMMANDS, 21),
    ];
    let removed = [
        (login::clientbound::HELLO, 1),
        (login::clientbound::LOGIN_COMPRESSION, 3),
    ];
    for protocol in NEW {
        for (kind, id) in added {
            assert_eq!(kind.id(protocol), Some(id), "{} {protocol:?}", kind.name());
        }
        for (kind, _) in removed {
            assert_eq!(kind.id(protocol), None, "{} {protocol:?}", kind.name());
        }
    }
    for (kind, _) in added {
        assert_eq!(kind.id(Protocol::V26_3), None, "{}", kind.name());
    }
    for (kind, id) in removed {
        assert_eq!(kind.id(Protocol::V26_3), Some(id), "{}", kind.name());
    }
}

#[test]
fn the_new_protocols_are_known() {
    assert_eq!(Protocol::from_number(778), Some(Protocol::V26_4));
    assert_eq!(Protocol::from_number(779), Some(Protocol::V26_4_1));
    assert_eq!(Protocol::from_number(780), None);
    assert_eq!(Protocol::V26_4.number(), 778);
    assert_eq!(Protocol::V26_4_1.number(), 779);
    assert_eq!(Protocol::V26_4.game_versions(), ["26.4"]);
    assert_eq!(Protocol::V26_4_1.game_versions(), ["26.4.1"]);
    assert_eq!(
        Protocol::ALL,
        [
            Protocol::V26_1,
            Protocol::V26_2,
            Protocol::V26_3,
            Protocol::V26_4,
            Protocol::V26_4_1
        ]
    );
}
