use crate::codec::{
    Decode, DecodeError, Encode, MAX_STRING_CHARS, VarInt, decode_exact, decode_string,
};
use crate::ids;
use crate::{Direction, Packet, PacketKind, Protocol, State};

const HANDSHAKE_PROTOCOL: Protocol = Protocol::V26_3;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClientIntent {
    Status,
    Login,
    Transfer,
}

impl ClientIntent {
    pub const fn id(self) -> i32 {
        match self {
            Self::Status => 1,
            Self::Login => 2,
            Self::Transfer => 3,
        }
    }

    pub fn from_id(id: i32) -> Result<Self, DecodeError> {
        match id {
            1 => Ok(Self::Status),
            2 => Ok(Self::Login),
            3 => Ok(Self::Transfer),
            other => Err(DecodeError::InvalidValue {
                field: "client intent",
                value: i64::from(other),
            }),
        }
    }
}

impl Encode for ClientIntent {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        VarInt(self.id()).encode(protocol, out);
    }
}

impl Decode for ClientIntent {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Self::from_id(VarInt::decode(protocol, input)?.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Intention {
    pub protocol_version: i32,
    pub host: String,
    pub port: u16,
    pub intent: ClientIntent,
}

impl Encode for Intention {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        VarInt(self.protocol_version).encode(protocol, out);
        self.host.encode(protocol, out);
        self.port.encode(protocol, out);
        self.intent.encode(protocol, out);
    }
}

impl Decode for Intention {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self {
            protocol_version: VarInt::decode(protocol, input)?.0,
            host: decode_string(input, MAX_STRING_CHARS)?,
            port: u16::decode(protocol, input)?,
            intent: ClientIntent::decode(protocol, input)?,
        })
    }
}

impl Packet for Intention {
    const KIND: PacketKind = ids::handshake::serverbound::INTENTION;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerboundHandshake {
    Intention(Intention),
}

impl ServerboundHandshake {
    pub fn decode(id: i32, body: &[u8]) -> Result<Self, DecodeError> {
        match PacketKind::from_id(
            HANDSHAKE_PROTOCOL,
            State::Handshake,
            Direction::Serverbound,
            id,
        ) {
            Some(ids::handshake::serverbound::INTENTION) => {
                decode_exact(HANDSHAKE_PROTOCOL, body).map(Self::Intention)
            }
            _ => Err(DecodeError::UnknownPacket(id)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{DecodeError, Encode};
    use crate::wire_id;

    fn intention() -> Intention {
        Intention {
            protocol_version: 777,
            host: String::from("localhost"),
            port: 25565,
            intent: ClientIntent::Login,
        }
    }

    #[test]
    fn intention_layout() {
        let mut out = Vec::new();
        intention().encode(Protocol::V26_3, &mut out);
        let mut expected = vec![0x89, 0x06, 0x09];
        expected.extend_from_slice(b"localhost");
        expected.extend([0x63, 0xDD, 0x02]);
        assert_eq!(out, expected);
        assert_eq!(
            ServerboundHandshake::decode(wire_id(Intention::KIND), &out).unwrap(),
            ServerboundHandshake::Intention(intention())
        );
    }

    #[test]
    fn intent_ids_match_vanilla() {
        for (intent, id) in [
            (ClientIntent::Status, 1),
            (ClientIntent::Login, 2),
            (ClientIntent::Transfer, 3),
        ] {
            assert_eq!(intent.id(), id);
            assert_eq!(ClientIntent::from_id(id).unwrap(), intent);
        }
        assert!(ClientIntent::from_id(0).is_err());
        assert!(ClientIntent::from_id(4).is_err());
    }

    #[test]
    fn decode_rejects_unknown_ids_and_trailing_bytes() {
        let mut out = Vec::new();
        intention().encode(Protocol::V26_3, &mut out);
        assert_eq!(
            ServerboundHandshake::decode(1, &out),
            Err(DecodeError::UnknownPacket(1))
        );
        out.push(0);
        assert_eq!(
            ServerboundHandshake::decode(wire_id(Intention::KIND), &out),
            Err(DecodeError::TrailingBytes(1))
        );
    }
}
