use crate::Protocol;
use uuid::Uuid;

use crate::codec::{Decode, DecodeError, Encode, VarInt};
use crate::ids::play::clientbound as id;
use crate::play::wire::wire_enum;
use crate::types::Text;
use crate::{Packet, PacketKind};

wire_enum! {
    pub enum BossColor: Strict { Pink, Blue, Red, Green, Yellow, Purple, White }
}

wire_enum! {
    pub enum BossOverlay: Strict { Progress, Notched6, Notched10, Notched12, Notched20 }
}

pub const FLAG_DARKEN_SCREEN: u8 = 1;
pub const FLAG_PLAY_MUSIC: u8 = 2;
pub const FLAG_CREATE_WORLD_FOG: u8 = 4;

#[derive(Debug, Clone, PartialEq)]
pub enum BossOperation {
    Add {
        name: Text,
        progress: f32,
        color: BossColor,
        overlay: BossOverlay,
        flags: u8,
    },
    Remove,
    UpdateProgress(f32),
    UpdateName(Text),
    UpdateStyle {
        color: BossColor,
        overlay: BossOverlay,
    },
    UpdateProperties(u8),
}

impl BossOperation {
    const fn kind(&self) -> i32 {
        match self {
            Self::Add { .. } => 0,
            Self::Remove => 1,
            Self::UpdateProgress(_) => 2,
            Self::UpdateName(_) => 3,
            Self::UpdateStyle { .. } => 4,
            Self::UpdateProperties(_) => 5,
        }
    }
}

impl Encode for BossOperation {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        VarInt(self.kind()).encode(protocol, out);
        match self {
            Self::Add {
                name,
                progress,
                color,
                overlay,
                flags,
            } => {
                name.encode(protocol, out);
                progress.encode(protocol, out);
                color.encode(protocol, out);
                overlay.encode(protocol, out);
                flags.encode(protocol, out);
            }
            Self::Remove => {}
            Self::UpdateProgress(progress) => progress.encode(protocol, out),
            Self::UpdateName(name) => name.encode(protocol, out),
            Self::UpdateStyle { color, overlay } => {
                color.encode(protocol, out);
                overlay.encode(protocol, out);
            }
            Self::UpdateProperties(flags) => flags.encode(protocol, out),
        }
    }
}

impl Decode for BossOperation {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        let kind = VarInt::decode(protocol, input)?.0;
        Ok(match kind {
            0 => Self::Add {
                name: Text::decode(protocol, input)?,
                progress: f32::decode(protocol, input)?,
                color: BossColor::decode(protocol, input)?,
                overlay: BossOverlay::decode(protocol, input)?,
                flags: u8::decode(protocol, input)?,
            },
            1 => Self::Remove,
            2 => Self::UpdateProgress(f32::decode(protocol, input)?),
            3 => Self::UpdateName(Text::decode(protocol, input)?),
            4 => Self::UpdateStyle {
                color: BossColor::decode(protocol, input)?,
                overlay: BossOverlay::decode(protocol, input)?,
            },
            5 => Self::UpdateProperties(u8::decode(protocol, input)?),
            other => {
                return Err(DecodeError::InvalidValue {
                    field: "boss_event_operation",
                    value: i64::from(other),
                });
            }
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct BossEvent {
    pub id: Uuid,
    pub operation: BossOperation,
}

impl Encode for BossEvent {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        self.id.encode(protocol, out);
        self.operation.encode(protocol, out);
    }
}

impl Decode for BossEvent {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(Self {
            id: Uuid::decode(protocol, input)?,
            operation: BossOperation::decode(protocol, input)?,
        })
    }
}

impl Packet for BossEvent {
    const KIND: PacketKind = id::BOSS_EVENT;
}

#[cfg(test)]
mod tests {
    use crate::wire_id;
    use rspigot_nbt::Tag;

    use super::*;
    use crate::codec::decode_exact;
    use crate::play::wire::testing::{encoded, roundtrip};

    fn text(s: &str) -> Text {
        Text(Tag::String(s.into()))
    }

    #[test]
    fn the_packet_id_matches_the_packets_report() {
        assert_eq!(wire_id(<BossEvent as Packet>::KIND), 9);
    }

    #[test]
    fn the_add_operation_writes_name_progress_style_and_flags_after_operation_zero() {
        let packet = BossEvent {
            id: Uuid::from_u128(7),
            operation: BossOperation::Add {
                name: text("Wither"),
                progress: 0.5,
                color: BossColor::Purple,
                overlay: BossOverlay::Progress,
                flags: FLAG_DARKEN_SCREEN,
            },
        };
        let bytes = roundtrip(&packet);
        assert_eq!(&bytes[..16], Uuid::from_u128(7).as_bytes());
        assert_eq!(bytes[16], 0);
        let tail = &bytes[bytes.len() - 7..];
        assert_eq!(tail, &[0x3f, 0x00, 0x00, 0x00, 5, 0, 1]);
    }

    #[test]
    fn every_other_operation_round_trips_with_its_own_discriminant() {
        let id = Uuid::from_u128(1);
        let cases = [
            (BossOperation::Remove, 1u8, 0usize),
            (BossOperation::UpdateProgress(0.25), 2, 4),
            (BossOperation::UpdateName(text("x")), 3, 0),
            (
                BossOperation::UpdateStyle {
                    color: BossColor::Red,
                    overlay: BossOverlay::Notched20,
                },
                4,
                2,
            ),
            (BossOperation::UpdateProperties(6), 5, 1),
        ];
        for (operation, kind, payload) in cases {
            let packet = BossEvent { id, operation };
            let bytes = roundtrip(&packet);
            assert_eq!(bytes[16], kind);
            if payload > 0 {
                assert_eq!(bytes.len(), 17 + payload);
            }
        }
    }

    #[test]
    fn an_unknown_operation_is_refused() {
        let mut bytes = encoded(&Uuid::from_u128(1));
        bytes.push(6);
        assert!(decode_exact::<BossEvent>(Protocol::V26_3, &bytes).is_err());
    }
}
