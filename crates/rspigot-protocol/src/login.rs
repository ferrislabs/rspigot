use uuid::Uuid;

use crate::codec::{Decode, DecodeError, Encode, VarInt, decode_exact, decode_string, take};
use crate::common::{
    CookieResponse, Identifier, MAX_CLIENTBOUND_PAYLOAD_LEN, decode_bytes, decode_remaining,
    encode_bytes,
};
use crate::ids::login::{clientbound, serverbound};
use crate::types::{GameProfile, JsonText};
use crate::{Direction, Packet, PacketKind, Protocol, State};

pub const MAX_SERVER_ID_CHARS: usize = 20;
pub const MAX_PLAYER_NAME_CHARS: usize = 16;
pub const MAX_QUERY_PAYLOAD_LEN: usize = 1_048_576;
pub const MAX_EXCHANGE_KEY_LEN: usize = 384;
pub const INTEGRITY_SIGNATURE_LEN: usize = 32;
pub const OPTION_ENCRYPTION: u8 = 1;
pub const OPTION_COMPRESSION: u8 = 2;

fn has_session_id(protocol: Protocol) -> bool {
    protocol >= Protocol::V26_2
}

fn has_key_exchange(protocol: Protocol) -> bool {
    protocol >= Protocol::V26_4
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginDisconnect {
    pub reason: JsonText,
}

impl Encode for LoginDisconnect {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        self.reason.encode(protocol, out);
    }
}

impl Decode for LoginDisconnect {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self {
            reason: JsonText::decode(protocol, input)?,
        })
    }
}

impl Packet for LoginDisconnect {
    const KIND: PacketKind = clientbound::LOGIN_DISCONNECT;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientboundHello {
    pub server_id: String,
    pub public_key: Vec<u8>,
    pub challenge: Vec<u8>,
    pub should_authenticate: bool,
}

impl Encode for ClientboundHello {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        self.server_id.encode(protocol, out);
        encode_bytes(&self.public_key, out);
        encode_bytes(&self.challenge, out);
        self.should_authenticate.encode(protocol, out);
    }
}

impl Decode for ClientboundHello {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self {
            server_id: decode_string(input, MAX_SERVER_ID_CHARS)?,
            public_key: decode_bytes(input, input.len())?,
            challenge: decode_bytes(input, input.len())?,
            should_authenticate: bool::decode(protocol, input)?,
        })
    }
}

impl Packet for ClientboundHello {
    const KIND: PacketKind = clientbound::HELLO;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoginFinished {
    pub profile: GameProfile,
    pub session_id: Uuid,
    pub options: u8,
}

impl Encode for LoginFinished {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        self.profile.encode(protocol, out);
        if has_session_id(protocol) {
            self.session_id.encode(protocol, out);
        }
        if has_key_exchange(protocol) {
            self.options.encode(protocol, out);
        }
    }
}

impl Decode for LoginFinished {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self {
            profile: GameProfile::decode(protocol, input)?,
            session_id: if has_session_id(protocol) {
                Uuid::decode(protocol, input)?
            } else {
                Uuid::nil()
            },
            options: if has_key_exchange(protocol) {
                u8::decode(protocol, input)?
            } else {
                0
            },
        })
    }
}

impl Packet for LoginFinished {
    const KIND: PacketKind = clientbound::LOGIN_FINISHED;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LoginCompression {
    pub threshold: i32,
}

impl Encode for LoginCompression {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        VarInt(self.threshold).encode(protocol, out);
    }
}

impl Decode for LoginCompression {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self {
            threshold: VarInt::decode(protocol, input)?.0,
        })
    }
}

impl Packet for LoginCompression {
    const KIND: PacketKind = clientbound::LOGIN_COMPRESSION;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomQuery {
    pub transaction_id: i32,
    pub channel: Identifier,
    pub data: Vec<u8>,
}

impl Encode for CustomQuery {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        VarInt(self.transaction_id).encode(protocol, out);
        self.channel.encode(protocol, out);
        out.extend_from_slice(&self.data);
    }
}

impl Decode for CustomQuery {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self {
            transaction_id: VarInt::decode(protocol, input)?.0,
            channel: Identifier::decode(protocol, input)?,
            data: decode_remaining(input, MAX_CLIENTBOUND_PAYLOAD_LEN)?,
        })
    }
}

impl Packet for CustomQuery {
    const KIND: PacketKind = clientbound::CUSTOM_QUERY;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ServerboundHello {
    pub name: String,
    pub profile_id: Uuid,
}

impl Encode for ServerboundHello {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        self.name.encode(protocol, out);
        self.profile_id.encode(protocol, out);
    }
}

impl Decode for ServerboundHello {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self {
            name: decode_string(input, MAX_PLAYER_NAME_CHARS)?,
            profile_id: Uuid::decode(protocol, input)?,
        })
    }
}

impl Packet for ServerboundHello {
    const KIND: PacketKind = serverbound::HELLO;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Key {
    pub encrypted_secret: Vec<u8>,
    pub encrypted_challenge: Vec<u8>,
}

impl Encode for Key {
    fn encode(&self, _protocol: Protocol, out: &mut Vec<u8>) {
        encode_bytes(&self.encrypted_secret, out);
        encode_bytes(&self.encrypted_challenge, out);
    }
}

impl Decode for Key {
    fn decode(_protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self {
            encrypted_secret: decode_bytes(input, input.len())?,
            encrypted_challenge: decode_bytes(input, input.len())?,
        })
    }
}

impl Packet for Key {
    const KIND: PacketKind = serverbound::KEY;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CustomQueryAnswer {
    pub transaction_id: i32,
    pub payload: Option<Vec<u8>>,
}

impl Encode for CustomQueryAnswer {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        VarInt(self.transaction_id).encode(protocol, out);
        match &self.payload {
            Some(payload) => {
                true.encode(protocol, out);
                out.extend_from_slice(payload);
            }
            None => false.encode(protocol, out),
        }
    }
}

impl Decode for CustomQueryAnswer {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        let transaction_id = VarInt::decode(protocol, input)?.0;
        if input.len() > MAX_QUERY_PAYLOAD_LEN {
            return Err(DecodeError::TooLong {
                len: input.len(),
                max: MAX_QUERY_PAYLOAD_LEN,
            });
        }
        let payload = if bool::decode(protocol, input)? {
            Some(std::mem::take(input).to_vec())
        } else {
            None
        };
        Ok(Self {
            transaction_id,
            payload,
        })
    }
}

impl Packet for CustomQueryAnswer {
    const KIND: PacketKind = serverbound::CUSTOM_QUERY_ANSWER;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct LoginAcknowledged;

impl Encode for LoginAcknowledged {
    fn encode(&self, _protocol: Protocol, _out: &mut Vec<u8>) {}
}

impl Decode for LoginAcknowledged {
    fn decode(_protocol: Protocol, _input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self)
    }
}

impl Packet for LoginAcknowledged {
    const KIND: PacketKind = serverbound::LOGIN_ACKNOWLEDGED;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientboundKey {
    pub salt: i64,
    pub server_id: String,
    pub server_key: Vec<u8>,
    pub should_authenticate: bool,
}

impl Encode for ClientboundKey {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        self.salt.encode(protocol, out);
        self.server_id.encode(protocol, out);
        encode_bytes(&self.server_key, out);
        self.should_authenticate.encode(protocol, out);
    }
}

impl Decode for ClientboundKey {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self {
            salt: i64::decode(protocol, input)?,
            server_id: decode_string(input, MAX_SERVER_ID_CHARS)?,
            server_key: decode_bytes(input, MAX_EXCHANGE_KEY_LEN)?,
            should_authenticate: bool::decode(protocol, input)?,
        })
    }
}

impl Packet for ClientboundKey {
    const KIND: PacketKind = clientbound::KEY;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SessionKey {
    pub client_key: Vec<u8>,
    pub signature: [u8; INTEGRITY_SIGNATURE_LEN],
}

impl Encode for SessionKey {
    fn encode(&self, _protocol: Protocol, out: &mut Vec<u8>) {
        encode_bytes(&self.client_key, out);
        out.extend_from_slice(&self.signature);
    }
}

impl Decode for SessionKey {
    fn decode(_protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        let client_key = decode_bytes(input, MAX_EXCHANGE_KEY_LEN)?;
        let mut signature = [0; INTEGRITY_SIGNATURE_LEN];
        signature.copy_from_slice(take(input, INTEGRITY_SIGNATURE_LEN)?);
        Ok(Self {
            client_key,
            signature,
        })
    }
}

impl Packet for SessionKey {
    const KIND: PacketKind = serverbound::KEY;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SetupCompression {
    pub threshold: i32,
}

impl Encode for SetupCompression {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        VarInt(self.threshold).encode(protocol, out);
    }
}

impl Decode for SetupCompression {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self {
            threshold: VarInt::decode(protocol, input)?.0,
        })
    }
}

impl Packet for SetupCompression {
    const KIND: PacketKind = clientbound::SETUP_COMPRESSION;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApplyOptions {
    pub options: u8,
}

impl Encode for ApplyOptions {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        self.options.encode(protocol, out);
    }
}

impl Decode for ApplyOptions {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self {
            options: u8::decode(protocol, input)?,
        })
    }
}

impl Packet for ApplyOptions {
    const KIND: PacketKind = clientbound::APPLY_OPTIONS;
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OptionsApplied;

impl Encode for OptionsApplied {
    fn encode(&self, _protocol: Protocol, _out: &mut Vec<u8>) {}
}

impl Decode for OptionsApplied {
    fn decode(_protocol: Protocol, _input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self)
    }
}

impl Packet for OptionsApplied {
    const KIND: PacketKind = serverbound::OPTIONS_APPLIED;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ServerboundLogin {
    Hello(ServerboundHello),
    Key(Key),
    SessionKey(SessionKey),
    OptionsApplied(OptionsApplied),
    CustomQueryAnswer(CustomQueryAnswer),
    LoginAcknowledged(LoginAcknowledged),
    CookieResponse(CookieResponse),
}

impl ServerboundLogin {
    pub fn decode(protocol: Protocol, id: i32, body: &[u8]) -> Result<Self, DecodeError> {
        match PacketKind::from_id(protocol, State::Login, Direction::Serverbound, id) {
            Some(serverbound::HELLO) => decode_exact(protocol, body).map(Self::Hello),
            Some(serverbound::KEY) if has_key_exchange(protocol) => {
                decode_exact(protocol, body).map(Self::SessionKey)
            }
            Some(serverbound::KEY) => decode_exact(protocol, body).map(Self::Key),
            Some(serverbound::OPTIONS_APPLIED) => {
                decode_exact(protocol, body).map(Self::OptionsApplied)
            }
            Some(serverbound::CUSTOM_QUERY_ANSWER) => {
                decode_exact(protocol, body).map(Self::CustomQueryAnswer)
            }
            Some(serverbound::LOGIN_ACKNOWLEDGED) => {
                decode_exact(protocol, body).map(Self::LoginAcknowledged)
            }
            Some(serverbound::COOKIE_RESPONSE) => {
                decode_exact(protocol, body).map(Self::CookieResponse)
            }
            _ => Err(DecodeError::UnknownPacket(id)),
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::wire_id;
    use uuid::Uuid;

    use super::*;
    use crate::codec::{Decode, DecodeError, Encode, decode_exact};
    use crate::common::{CookieResponse, Identifier};
    use crate::types::{GameProfile, JsonText, ProfileProperty};

    fn bytes<T: Encode>(value: &T) -> Vec<u8> {
        let mut out = Vec::new();
        value.encode(Protocol::V26_3, &mut out);
        out
    }

    fn roundtrip<T: Encode + Decode + PartialEq + std::fmt::Debug>(value: &T) -> Vec<u8> {
        let out = bytes(value);
        assert_eq!(&decode_exact::<T>(Protocol::V26_3, &out).unwrap(), value);
        out
    }

    fn string(text: &str) -> Vec<u8> {
        let mut out = vec![text.len() as u8];
        out.extend_from_slice(text.as_bytes());
        out
    }

    fn uuid(value: u128) -> Uuid {
        Uuid::from_u128(value)
    }

    #[test]
    fn packet_ids_match_generated_ids() {
        assert_eq!(wire_id(LoginDisconnect::KIND), 0);
        assert_eq!(wire_id(ClientboundHello::KIND), 1);
        assert_eq!(wire_id(LoginFinished::KIND), 2);
        assert_eq!(wire_id(LoginCompression::KIND), 3);
        assert_eq!(wire_id(CustomQuery::KIND), 4);
        assert_eq!(wire_id(ServerboundHello::KIND), 0);
        assert_eq!(wire_id(Key::KIND), 1);
        assert_eq!(wire_id(CustomQueryAnswer::KIND), 2);
        assert_eq!(wire_id(LoginAcknowledged::KIND), 3);
    }

    #[test]
    fn login_disconnect_is_json() {
        let packet = LoginDisconnect {
            reason: JsonText(String::from("{\"text\":\"x\"}")),
        };
        assert_eq!(roundtrip(&packet), string("{\"text\":\"x\"}"));
    }

    #[test]
    fn clientbound_hello_layout() {
        let packet = ClientboundHello {
            server_id: String::new(),
            public_key: vec![0x30, 0x81],
            challenge: vec![9, 9, 9, 9],
            should_authenticate: true,
        };
        assert_eq!(
            roundtrip(&packet),
            vec![0x00, 0x02, 0x30, 0x81, 0x04, 9, 9, 9, 9, 0x01]
        );
        let mut long_id = string(&"a".repeat(21));
        long_id.extend([0x00, 0x00, 0x00]);
        assert!(decode_exact::<ClientboundHello>(Protocol::V26_3, &long_id).is_err());
    }

    #[test]
    fn login_finished_carries_profile_then_session_id() {
        let packet = LoginFinished {
            profile: GameProfile {
                id: uuid(1),
                name: String::from("Notch"),
                properties: vec![ProfileProperty {
                    name: String::from("textures"),
                    value: String::from("v"),
                    signature: Some(String::from("s")),
                }],
            },
            session_id: uuid(2),
            options: 0,
        };
        let mut expected = uuid(1).as_bytes().to_vec();
        expected.extend(string("Notch"));
        expected.push(0x01);
        expected.extend(string("textures"));
        expected.extend(string("v"));
        expected.push(0x01);
        expected.extend(string("s"));
        expected.extend_from_slice(uuid(2).as_bytes());
        assert_eq!(roundtrip(&packet), expected);
    }

    #[test]
    fn login_compression_is_varint() {
        assert_eq!(
            roundtrip(&LoginCompression { threshold: 256 }),
            vec![0x80, 0x02]
        );
        assert_eq!(
            roundtrip(&LoginCompression { threshold: -1 }),
            vec![0xFF, 0xFF, 0xFF, 0xFF, 0x0F]
        );
    }

    #[test]
    fn custom_query_layout() {
        let packet = CustomQuery {
            transaction_id: 300,
            channel: Identifier::parse("velocity:player_info").unwrap(),
            data: vec![0x01, 0x02],
        };
        let mut expected = vec![0xAC, 0x02];
        expected.extend(string("velocity:player_info"));
        expected.extend([0x01, 0x02]);
        assert_eq!(roundtrip(&packet), expected);
    }

    #[test]
    fn serverbound_hello_layout() {
        let packet = ServerboundHello {
            name: String::from("Notch"),
            profile_id: uuid(7),
        };
        let mut expected = string("Notch");
        expected.extend_from_slice(uuid(7).as_bytes());
        assert_eq!(roundtrip(&packet), expected);
        let mut long_name = string(&"a".repeat(17));
        long_name.extend_from_slice(uuid(7).as_bytes());
        assert!(decode_exact::<ServerboundHello>(Protocol::V26_3, &long_name).is_err());
    }

    #[test]
    fn key_layout() {
        let packet = Key {
            encrypted_secret: vec![1, 2, 3],
            encrypted_challenge: vec![4, 5],
        };
        assert_eq!(roundtrip(&packet), vec![0x03, 1, 2, 3, 0x02, 4, 5]);
    }

    #[test]
    fn custom_query_answer_layout() {
        assert_eq!(
            roundtrip(&CustomQueryAnswer {
                transaction_id: 5,
                payload: None
            }),
            vec![0x05, 0x00]
        );
        assert_eq!(
            roundtrip(&CustomQueryAnswer {
                transaction_id: 5,
                payload: Some(vec![0xAA, 0xBB])
            }),
            vec![0x05, 0x01, 0xAA, 0xBB]
        );
        let mut huge = vec![0x05, 0x01];
        huge.extend(vec![0u8; 1_048_576]);
        assert!(decode_exact::<CustomQueryAnswer>(Protocol::V26_3, &huge).is_err());
    }

    #[test]
    fn login_acknowledged_is_empty() {
        assert!(roundtrip(&LoginAcknowledged).is_empty());
    }

    #[test]
    fn serverbound_login_decodes_every_packet() {
        let mut hello = string("Notch");
        hello.extend_from_slice(uuid(7).as_bytes());
        assert_eq!(
            ServerboundLogin::decode(Protocol::V26_3, 0, &hello).unwrap(),
            ServerboundLogin::Hello(ServerboundHello {
                name: String::from("Notch"),
                profile_id: uuid(7),
            })
        );
        assert!(matches!(
            ServerboundLogin::decode(Protocol::V26_3, 1, &[0x01, 0xAA, 0x01, 0xBB]).unwrap(),
            ServerboundLogin::Key(_)
        ));
        assert!(matches!(
            ServerboundLogin::decode(Protocol::V26_3, 2, &[0x01, 0x00]).unwrap(),
            ServerboundLogin::CustomQueryAnswer(_)
        ));
        assert_eq!(
            ServerboundLogin::decode(Protocol::V26_3, 3, &[]).unwrap(),
            ServerboundLogin::LoginAcknowledged(LoginAcknowledged)
        );
        let mut cookie = string("rspigot:c");
        cookie.push(0x00);
        assert_eq!(
            ServerboundLogin::decode(Protocol::V26_3, 4, &cookie).unwrap(),
            ServerboundLogin::CookieResponse(CookieResponse {
                key: Identifier::parse("rspigot:c").unwrap(),
                payload: None,
            })
        );
        assert_eq!(
            ServerboundLogin::decode(Protocol::V26_3, 5, &[]),
            Err(DecodeError::UnknownPacket(5))
        );
        assert_eq!(
            ServerboundLogin::decode(Protocol::V26_3, 3, &[0]),
            Err(DecodeError::TrailingBytes(1))
        );
    }

    const NEWER: [Protocol; 2] = [Protocol::V26_4, Protocol::V26_4_1];

    fn roundtrip_778<T: Encode + Decode + PartialEq + std::fmt::Debug>(value: &T) -> Vec<u8> {
        let mut out = Vec::new();
        value.encode(Protocol::V26_4, &mut out);
        assert_eq!(&decode_exact::<T>(Protocol::V26_4, &out).unwrap(), value);
        out
    }

    #[test]
    fn mv_10_login_kinds_of_778() {
        for protocol in NEWER {
            assert_eq!(ClientboundKey::KIND.id(protocol), Some(1));
            assert_eq!(SetupCompression::KIND.id(protocol), Some(3));
            assert_eq!(ApplyOptions::KIND.id(protocol), Some(6));
            assert_eq!(OptionsApplied::KIND.id(protocol), Some(5));
            assert_eq!(SessionKey::KIND.id(protocol), Some(1));
        }
    }

    #[test]
    fn clientbound_key_layout() {
        let packet = ClientboundKey {
            salt: 0x0102_0304_0506_0708,
            server_id: String::from("server"),
            server_key: vec![0x30, 0x2A],
            should_authenticate: true,
        };
        let mut expected = vec![1, 2, 3, 4, 5, 6, 7, 8];
        expected.extend(string("server"));
        expected.extend([0x02, 0x30, 0x2A, 0x01]);
        assert_eq!(roundtrip_778(&packet), expected);
        let mut long_key = vec![0; 8];
        long_key.extend(string(""));
        long_key.extend([0x81, 0x03]);
        long_key.extend([0; 385]);
        long_key.push(0);
        assert!(decode_exact::<ClientboundKey>(Protocol::V26_4, &long_key).is_err());
    }

    #[test]
    fn session_key_layout() {
        let packet = SessionKey {
            client_key: vec![0x30, 0x2A],
            signature: [7; 32],
        };
        let mut expected = vec![0x02, 0x30, 0x2A];
        expected.extend([7; 32]);
        assert_eq!(roundtrip_778(&packet), expected);
        assert!(decode_exact::<SessionKey>(Protocol::V26_4, &expected[..34]).is_err());
    }

    #[test]
    fn setup_compression_is_varint() {
        assert_eq!(
            roundtrip_778(&SetupCompression { threshold: 256 }),
            vec![0x80, 0x02]
        );
    }

    #[test]
    fn apply_options_is_one_byte() {
        let packet = ApplyOptions {
            options: OPTION_ENCRYPTION | OPTION_COMPRESSION,
        };
        assert_eq!(roundtrip_778(&packet), vec![0x03]);
    }

    #[test]
    fn options_applied_is_empty() {
        assert!(roundtrip_778(&OptionsApplied).is_empty());
    }

    #[test]
    fn login_finished_carries_options_from_778() {
        let packet = LoginFinished {
            profile: GameProfile {
                id: uuid(1),
                name: String::from("Notch"),
                properties: Vec::new(),
            },
            session_id: uuid(2),
            options: OPTION_COMPRESSION,
        };
        let mut old = uuid(1).as_bytes().to_vec();
        old.extend(string("Notch"));
        old.push(0x00);
        old.extend_from_slice(uuid(2).as_bytes());
        assert_eq!(bytes(&packet), old);
        assert_eq!(
            decode_exact::<LoginFinished>(Protocol::V26_3, &old)
                .unwrap()
                .options,
            0
        );
        let mut new = old;
        new.push(0x02);
        assert_eq!(roundtrip_778(&packet), new);
    }

    #[test]
    fn the_key_packet_has_two_shapes() {
        assert!(matches!(
            ServerboundLogin::decode(Protocol::V26_3, 1, &[0x01, 0xAA, 0x01, 0xBB]),
            Ok(ServerboundLogin::Key(_))
        ));
        let mut body = vec![0x01, 0xAA];
        body.extend([9; 32]);
        for protocol in NEWER {
            assert_eq!(
                ServerboundLogin::decode(protocol, 1, &body),
                Ok(ServerboundLogin::SessionKey(SessionKey {
                    client_key: vec![0xAA],
                    signature: [9; 32],
                }))
            );
            assert_eq!(
                ServerboundLogin::decode(protocol, 5, &[]),
                Ok(ServerboundLogin::OptionsApplied(OptionsApplied))
            );
        }
        assert_eq!(
            ServerboundLogin::decode(Protocol::V26_3, 5, &[]),
            Err(DecodeError::UnknownPacket(5))
        );
    }
}
