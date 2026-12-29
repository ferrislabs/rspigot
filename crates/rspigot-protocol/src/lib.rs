pub mod codec;
pub mod common;
pub mod configuration;
pub mod crypto;
pub mod frame;
pub mod handshake;
pub mod ids;
pub mod login;
pub mod play;
pub mod status;
pub mod types;

pub use codec::{Decode, DecodeError, Encode, VarInt, VarLong};
pub use ids::{Direction, PacketKind, Protocol, State};

pub trait Packet: Encode {
    const KIND: PacketKind;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("packet {} does not exist in protocol {protocol:?}", .kind.name())]
pub struct AbsentPacket {
    pub kind: PacketKind,
    pub protocol: Protocol,
}

pub fn write_packet<P: Packet>(
    protocol: Protocol,
    packet: &P,
    out: &mut Vec<u8>,
) -> Result<(), AbsentPacket> {
    let id = P::KIND.id(protocol).ok_or(AbsentPacket {
        kind: P::KIND,
        protocol,
    })?;
    write_packet_with_id(protocol, id, packet, out);
    Ok(())
}

pub fn write_packet_with_id<P: Encode + ?Sized>(
    protocol: Protocol,
    id: i32,
    packet: &P,
    out: &mut Vec<u8>,
) {
    VarInt(id).encode(protocol, out);
    packet.encode(protocol, out);
}

pub fn split_packet_id(packet: &[u8]) -> Result<(i32, &[u8]), DecodeError> {
    let mut input = packet;
    let id = codec::read_varint(&mut input)?;
    Ok((id, input))
}

#[cfg(test)]
pub(crate) fn wire_id(kind: PacketKind) -> i32 {
    kind.id(Protocol::V26_3).unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    type Sizes = [(State, Direction, i32); 9];

    const TABLE_SIZES: Sizes = [
        (State::Handshake, Direction::Serverbound, 1),
        (State::Status, Direction::Clientbound, 2),
        (State::Status, Direction::Serverbound, 2),
        (State::Login, Direction::Clientbound, 6),
        (State::Login, Direction::Serverbound, 5),
        (State::Configuration, Direction::Clientbound, 21),
        (State::Configuration, Direction::Serverbound, 10),
        (State::Play, Direction::Clientbound, 144),
        (State::Play, Direction::Serverbound, 69),
    ];
    const TABLE_SIZES_26_4: Sizes = [
        (State::Handshake, Direction::Serverbound, 1),
        (State::Status, Direction::Clientbound, 2),
        (State::Status, Direction::Serverbound, 2),
        (State::Login, Direction::Clientbound, 7),
        (State::Login, Direction::Serverbound, 6),
        (State::Configuration, Direction::Clientbound, 22),
        (State::Configuration, Direction::Serverbound, 10),
        (State::Play, Direction::Clientbound, 145),
        (State::Play, Direction::Serverbound, 69),
    ];
    const TABLES: [(Protocol, Sizes); 3] = [
        (Protocol::V26_3, TABLE_SIZES),
        (Protocol::V26_4, TABLE_SIZES_26_4),
        (Protocol::V26_4_1, TABLE_SIZES_26_4),
    ];

    #[test]
    fn mv_1_every_kind_roundtrips_through_its_id() {
        for (protocol, sizes) in TABLES {
            for (state, direction, size) in sizes {
                for id in 0..size {
                    let kind = PacketKind::from_id(protocol, state, direction, id).unwrap();
                    assert_eq!(kind.id(protocol), Some(id));
                    assert_eq!(kind.state(), state);
                    assert_eq!(kind.direction(), direction);
                }
                assert_eq!(PacketKind::from_id(protocol, state, direction, size), None);
            }
        }
    }

    #[test]
    fn a_packet_absent_from_the_protocol_writes_nothing() {
        let packet = login::LoginCompression { threshold: 256 };
        for protocol in [Protocol::V26_4, Protocol::V26_4_1] {
            let mut out = Vec::new();
            assert_eq!(
                write_packet(protocol, &packet, &mut out),
                Err(AbsentPacket {
                    kind: ids::login::clientbound::LOGIN_COMPRESSION,
                    protocol,
                })
            );
            assert!(out.is_empty());
        }
        let mut out = Vec::new();
        assert_eq!(write_packet(Protocol::V26_3, &packet, &mut out), Ok(()));
        assert_eq!(out, [3, 128, 2]);
    }

    #[test]
    fn packet_ids_outside_the_table_have_no_kind() {
        for id in [-1, i32::MIN, i32::MAX, 144] {
            assert_eq!(
                PacketKind::from_id(Protocol::V26_3, State::Play, Direction::Clientbound, id),
                None
            );
        }
        assert_eq!(
            PacketKind::from_id(Protocol::V26_3, State::Handshake, Direction::Clientbound, 0),
            None
        );
    }

    #[test]
    fn protocol_numbers_roundtrip() {
        assert_eq!(Protocol::from_number(777), Some(Protocol::V26_3));
        assert_eq!(Protocol::from_number(780), None);
        assert_eq!(Protocol::from_number(-1), None);
        assert_eq!(Protocol::V26_3.number(), 777);
        assert_eq!(Protocol::V26_3.game_versions(), ["26.3"]);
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

    #[test]
    fn a_kind_knows_its_name() {
        assert_eq!(
            ids::handshake::serverbound::INTENTION.name(),
            "minecraft:intention"
        );
    }

    #[test]
    fn an_absent_packet_names_itself_and_the_protocol() {
        let absent = AbsentPacket {
            kind: ids::status::clientbound::PONG_RESPONSE,
            protocol: Protocol::V26_3,
        };
        assert_eq!(
            absent.to_string(),
            "packet minecraft:pong_response does not exist in protocol V26_3"
        );
    }
}
