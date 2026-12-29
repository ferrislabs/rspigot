use crate::codec::{Decode, DecodeError, Encode, decode_exact, decode_string};
use crate::ids::status::{clientbound, serverbound};
use crate::{Direction, Packet, PacketKind, Protocol, State};

pub const MAX_STATUS_JSON_CHARS: usize = 32_767;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct StatusRequest;

impl Encode for StatusRequest {
    fn encode(&self, _protocol: Protocol, _out: &mut Vec<u8>) {}
}

impl Decode for StatusRequest {
    fn decode(_protocol: Protocol, _input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self)
    }
}

impl Packet for StatusRequest {
    const KIND: PacketKind = serverbound::STATUS_REQUEST;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StatusResponse {
    pub json: String,
}

impl Encode for StatusResponse {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        self.json.encode(protocol, out);
    }
}

impl Decode for StatusResponse {
    fn decode(_protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self {
            json: decode_string(input, MAX_STATUS_JSON_CHARS)?,
        })
    }
}

impl Packet for StatusResponse {
    const KIND: PacketKind = clientbound::STATUS_RESPONSE;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PingRequest {
    pub time: i64,
}

impl Encode for PingRequest {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        self.time.encode(protocol, out);
    }
}

impl Decode for PingRequest {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self {
            time: i64::decode(protocol, input)?,
        })
    }
}

impl Packet for PingRequest {
    const KIND: PacketKind = serverbound::PING_REQUEST;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PongResponse {
    pub time: i64,
}

impl Encode for PongResponse {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        self.time.encode(protocol, out);
    }
}

impl Decode for PongResponse {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self {
            time: i64::decode(protocol, input)?,
        })
    }
}

impl Packet for PongResponse {
    const KIND: PacketKind = clientbound::PONG_RESPONSE;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ServerboundStatus {
    StatusRequest(StatusRequest),
    PingRequest(PingRequest),
}

impl ServerboundStatus {
    pub fn decode(protocol: Protocol, id: i32, body: &[u8]) -> Result<Self, DecodeError> {
        match PacketKind::from_id(protocol, State::Status, Direction::Serverbound, id) {
            Some(serverbound::STATUS_REQUEST) => {
                decode_exact(protocol, body).map(Self::StatusRequest)
            }
            Some(serverbound::PING_REQUEST) => decode_exact(protocol, body).map(Self::PingRequest),
            _ => Err(DecodeError::UnknownPacket(id)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::codec::{DecodeError, Encode, decode_exact};
    use crate::wire_id;

    fn bytes<T: Encode>(value: &T) -> Vec<u8> {
        let mut out = Vec::new();
        value.encode(Protocol::V26_3, &mut out);
        out
    }

    #[test]
    fn status_packets_layout() {
        assert!(bytes(&StatusRequest).is_empty());
        let response = StatusResponse {
            json: String::from("{}"),
        };
        assert_eq!(bytes(&response), vec![0x02, b'{', b'}']);
        assert_eq!(
            decode_exact::<StatusResponse>(Protocol::V26_3, &bytes(&response)).unwrap(),
            response
        );
        let ping = PingRequest {
            time: 0x0102_0304_0506_0708,
        };
        assert_eq!(bytes(&ping), vec![1, 2, 3, 4, 5, 6, 7, 8]);
        let pong = PongResponse { time: -1 };
        assert_eq!(bytes(&pong), vec![0xFF; 8]);
        assert_eq!(
            decode_exact::<PongResponse>(Protocol::V26_3, &bytes(&pong)).unwrap(),
            pong
        );
    }

    #[test]
    fn packet_ids_match_generated_ids() {
        assert_eq!(wire_id(StatusResponse::KIND), 0);
        assert_eq!(wire_id(PongResponse::KIND), 1);
    }

    #[test]
    fn serverbound_status_decodes_by_id() {
        assert_eq!(
            ServerboundStatus::decode(Protocol::V26_3, 0, &[]).unwrap(),
            ServerboundStatus::StatusRequest(StatusRequest)
        );
        assert_eq!(
            ServerboundStatus::decode(Protocol::V26_3, 1, &[0, 0, 0, 0, 0, 0, 0, 9]).unwrap(),
            ServerboundStatus::PingRequest(PingRequest { time: 9 })
        );
        assert_eq!(
            ServerboundStatus::decode(Protocol::V26_3, 2, &[]),
            Err(DecodeError::UnknownPacket(2))
        );
        assert_eq!(
            ServerboundStatus::decode(Protocol::V26_3, 0, &[0]),
            Err(DecodeError::TrailingBytes(1))
        );
    }

    #[test]
    fn status_response_is_limited_to_32767_chars() {
        let mut body = Vec::new();
        "a".repeat(32768).encode(Protocol::V26_3, &mut body);
        assert!(decode_exact::<StatusResponse>(Protocol::V26_3, &body).is_err());
    }
}
