use crate::Protocol;
use std::marker::PhantomData;

use crate::codec::{
    Decode, DecodeError, Encode, MAX_LIST_LEN, VarInt, VarLong, decode_len, decode_string,
    encode_len, read_varint, write_varint,
};

pub const UNBOUNDED: usize = MAX_LIST_LEN;

pub trait FieldCodec<T> {
    fn write(value: &T, protocol: Protocol, out: &mut Vec<u8>);
    fn read(protocol: Protocol, input: &mut &[u8]) -> Result<T, DecodeError>;
}

pub struct Plain;

impl<T: Encode + Decode> FieldCodec<T> for Plain {
    fn write(value: &T, protocol: Protocol, out: &mut Vec<u8>) {
        value.encode(protocol, out);
    }

    fn read(protocol: Protocol, input: &mut &[u8]) -> Result<T, DecodeError> {
        T::decode(protocol, input)
    }
}

pub struct Var;

impl FieldCodec<i32> for Var {
    fn write(value: &i32, protocol: Protocol, out: &mut Vec<u8>) {
        VarInt(*value).encode(protocol, out);
    }

    fn read(protocol: Protocol, input: &mut &[u8]) -> Result<i32, DecodeError> {
        VarInt::decode(protocol, input).map(|v| v.0)
    }
}

pub struct VarL;

impl FieldCodec<i64> for VarL {
    fn write(value: &i64, protocol: Protocol, out: &mut Vec<u8>) {
        VarLong(*value).encode(protocol, out);
    }

    fn read(protocol: Protocol, input: &mut &[u8]) -> Result<i64, DecodeError> {
        VarLong::decode(protocol, input).map(|v| v.0)
    }
}

pub struct Utf<const MAX_CHARS: usize>;

impl<const MAX_CHARS: usize> FieldCodec<String> for Utf<MAX_CHARS> {
    fn write(value: &String, protocol: Protocol, out: &mut Vec<u8>) {
        value.encode(protocol, out);
    }

    fn read(_protocol: Protocol, input: &mut &[u8]) -> Result<String, DecodeError> {
        decode_string(input, MAX_CHARS)
    }
}

pub struct Opt<C>(PhantomData<C>);

impl<T, C: FieldCodec<T>> FieldCodec<Option<T>> for Opt<C> {
    fn write(value: &Option<T>, protocol: Protocol, out: &mut Vec<u8>) {
        match value {
            Some(inner) => {
                true.encode(protocol, out);
                C::write(inner, protocol, out);
            }
            None => false.encode(protocol, out),
        }
    }

    fn read(protocol: Protocol, input: &mut &[u8]) -> Result<Option<T>, DecodeError> {
        if bool::decode(protocol, input)? {
            C::read(protocol, input).map(Some)
        } else {
            Ok(None)
        }
    }
}

pub struct List<C, const MAX: usize>(PhantomData<C>);

impl<T, C: FieldCodec<T>, const MAX: usize> FieldCodec<Vec<T>> for List<C, MAX> {
    fn write(value: &Vec<T>, protocol: Protocol, out: &mut Vec<u8>) {
        encode_len(value.len(), out);
        for item in value {
            C::write(item, protocol, out);
        }
    }

    fn read(protocol: Protocol, input: &mut &[u8]) -> Result<Vec<T>, DecodeError> {
        let len = decode_len(input, MAX)?;
        let mut items = Vec::with_capacity(len.min(input.len()));
        for _ in 0..len {
            items.push(C::read(protocol, input)?);
        }
        Ok(items)
    }
}

pub struct Bytes<const MAX: usize>;

impl<const MAX: usize> FieldCodec<Vec<u8>> for Bytes<MAX> {
    fn write(value: &Vec<u8>, _protocol: Protocol, out: &mut Vec<u8>) {
        encode_len(value.len(), out);
        out.extend_from_slice(value);
    }

    fn read(_protocol: Protocol, input: &mut &[u8]) -> Result<Vec<u8>, DecodeError> {
        let len = decode_len(input, MAX)?;
        Ok(crate::codec::take(input, len)?.to_vec())
    }
}

pub fn write_var(value: i32, out: &mut Vec<u8>) {
    write_varint(value, out);
}

pub fn read_var(input: &mut &[u8]) -> Result<i32, DecodeError> {
    read_varint(input)
}

pub fn read_count(input: &mut &[u8], max: usize) -> Result<usize, DecodeError> {
    decode_len(input, max)
}

pub fn read_array<const N: usize>(input: &mut &[u8]) -> Result<[u8; N], DecodeError> {
    let bytes = crate::codec::take(input, N)?;
    let mut out = [0u8; N];
    out.copy_from_slice(bytes);
    Ok(out)
}

macro_rules! field_codec {
    () => {
        $crate::play::wire::Plain
    };
    ($codec:ty) => {
        $codec
    };
}

pub(crate) use field_codec;

macro_rules! conditional {
    (@holds $protocol:ident, since $since:ident) => {
        $protocol >= $crate::Protocol::$since
    };
    (@holds $protocol:ident, until $until:ident) => {
        $protocol < $crate::Protocol::$until
    };
    (@holds $protocol:ident, since $since:ident, until $until:ident) => {
        $protocol >= $crate::Protocol::$since && $protocol < $crate::Protocol::$until
    };
    (write $protocol:ident, $body:expr) => {
        $body
    };
    (write $protocol:ident, $body:expr, $($condition:tt)+) => {
        if $crate::play::wire::conditional!(@holds $protocol, $($condition)+) {
            $body
        }
    };
    (read $protocol:ident, $body:expr) => {
        $body
    };
    (read $protocol:ident, $body:expr, $($condition:tt)+) => {
        if $crate::play::wire::conditional!(@holds $protocol, $($condition)+) {
            $body
        } else {
            ::core::default::Default::default()
        }
    };
}

pub(crate) use conditional;

macro_rules! wire_struct {
    (
        $(#[$meta:meta])*
        pub struct $name:ident $(= $id:path)? {
            $( $(#[$fmeta:meta])* pub $field:ident : $ty:ty $(as $codec:ty)? $([ $($condition:tt)+ ])? ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        pub struct $name {
            $( $(#[$fmeta])* pub $field: $ty, )+
        }

        impl $crate::codec::Encode for $name {
            fn encode(&self, protocol: $crate::Protocol, out: &mut Vec<u8>) {
                $(
                    $crate::play::wire::conditional!(
                        write protocol,
                        <$crate::play::wire::field_codec!($($codec)?) as $crate::play::wire::FieldCodec<$ty>>::write(&self.$field, protocol, out)
                        $(, $($condition)+)?
                    );
                )+
            }
        }

        impl $crate::codec::Decode for $name {
            fn decode(protocol: $crate::Protocol, input: &mut &[u8]) -> Result<Self, $crate::codec::DecodeError> {
                Ok(Self {
                    $(
                        $field: $crate::play::wire::conditional!(
                            read protocol,
                            <$crate::play::wire::field_codec!($($codec)?) as $crate::play::wire::FieldCodec<$ty>>::read(protocol, input)?
                            $(, $($condition)+)?
                        ),
                    )+
                })
            }
        }

        $(
            impl $crate::Packet for $name {
                const KIND: $crate::PacketKind = $id;
            }
        )?
    };
}

pub(crate) use wire_struct;

macro_rules! unit_packet {
    ($(#[$meta:meta])* pub struct $name:ident = $id:path;) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
        pub struct $name;

        impl $crate::codec::Encode for $name {
            fn encode(&self, _protocol: $crate::Protocol, _out: &mut Vec<u8>) {}
        }

        impl $crate::codec::Decode for $name {
            fn decode(_protocol: $crate::Protocol, _input: &mut &[u8]) -> Result<Self, $crate::codec::DecodeError> {
                Ok(Self)
            }
        }

        impl $crate::Packet for $name {
            const KIND: $crate::PacketKind = $id;
        }
    };
}

pub(crate) use unit_packet;

macro_rules! wire_enum {
    (@fallback Strict, $name:ident, $id:ident) => {
        Self::from_id($id).ok_or($crate::codec::DecodeError::InvalidValue {
            field: stringify!($name),
            value: i64::from($id),
        })
    };
    (@fallback Zero, $name:ident, $id:ident) => {
        Ok(Self::from_id($id).unwrap_or(Self::ALL[0]))
    };
    (@fallback Wrap, $name:ident, $id:ident) => {
        Ok(Self::from_id($id.rem_euclid(Self::ALL.len() as i32)).unwrap_or(Self::ALL[0]))
    };
    (
        $(#[$meta:meta])*
        pub enum $name:ident : $fallback:ident {
            $( $(#[$vmeta:meta])* $variant:ident ),+ $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
        pub enum $name {
            $( $(#[$vmeta])* $variant, )+
        }

        impl $name {
            pub const ALL: &'static [Self] = &[$( Self::$variant, )+];

            pub const fn id(self) -> i32 {
                self as i32
            }

            pub fn from_id(id: i32) -> Option<Self> {
                usize::try_from(id).ok().and_then(|index| Self::ALL.get(index).copied())
            }
        }

        impl $crate::codec::Encode for $name {
            fn encode(&self, protocol: $crate::Protocol, out: &mut Vec<u8>) {
                $crate::codec::VarInt(self.id()).encode(protocol, out);
            }
        }

        impl $crate::codec::Decode for $name {
            fn decode(protocol: $crate::Protocol, input: &mut &[u8]) -> Result<Self, $crate::codec::DecodeError> {
                let id = $crate::codec::VarInt::decode(protocol, input)?.0;
                $crate::play::wire::wire_enum!(@fallback $fallback, $name, id)
            }
        }
    };
}

pub(crate) use wire_enum;

#[cfg(test)]
pub(crate) mod testing {
    use crate::Protocol;
    use crate::codec::{Decode, Encode, decode_exact};

    pub fn roundtrip<T: Encode + Decode + PartialEq + std::fmt::Debug>(value: &T) -> Vec<u8> {
        let mut out = Vec::new();
        value.encode(Protocol::V26_3, &mut out);
        assert_eq!(&decode_exact::<T>(Protocol::V26_3, &out).unwrap(), value);
        out
    }

    pub fn encoded<T: Encode>(value: &T) -> Vec<u8> {
        let mut out = Vec::new();
        value.encode(Protocol::V26_3, &mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::testing::{encoded, roundtrip};
    use super::*;
    use crate::Protocol;
    use crate::codec::decode_exact;

    wire_struct! {
        #[derive(Debug, Clone, PartialEq)]
        pub struct Sample {
            pub id: i32 as Var,
            pub name: String as Utf<4>,
            pub flags: u8,
            pub tags: Vec<i32> as List<Var, 3>,
            pub extra: Option<i64> as Opt<VarL>,
        }
    }

    wire_struct! {
        pub struct Gated {
            pub first: u8,
            pub kept: u8 [since V26_3],
            pub dropped: u8 [until V26_3],
            pub last: u8,
        }
    }

    wire_struct! {
        pub struct GatedVar {
            pub before: u8,
            pub count: i32 as Var [since V26_3],
            pub after: u8,
        }
    }

    wire_struct! {
        pub struct Windowed {
            pub first: u8,
            pub window: u8 [since V26_3, until V26_3],
            pub last: u8,
        }
    }

    wire_enum! {
        pub enum Mode: Zero { First, Second }
    }

    wire_enum! {
        pub enum Turn: Wrap { North, East, South, West }
    }

    wire_enum! {
        pub enum Strict: Strict { Only }
    }

    #[test]
    fn struct_fields_encode_in_declaration_order() {
        let sample = Sample {
            id: 300,
            name: "ab".into(),
            flags: 7,
            tags: vec![1, 2],
            extra: Some(-1),
        };
        let bytes = roundtrip(&sample);
        assert_eq!(&bytes[..6], &[0xAC, 0x02, 0x02, b'a', b'b', 0x07]);
        assert_eq!(&bytes[6..9], &[0x02, 0x01, 0x02]);
        assert_eq!(bytes[9], 0x01);
        assert_eq!(bytes.len(), 20);
    }

    #[test]
    fn bounded_fields_reject_oversized_input() {
        let mut long_name = Vec::new();
        Sample {
            id: 0,
            name: "abcde".into(),
            flags: 0,
            tags: vec![],
            extra: None,
        }
        .encode(Protocol::V26_3, &mut long_name);
        assert!(decode_exact::<Sample>(Protocol::V26_3, &long_name).is_err());
        let mut many_tags = Vec::new();
        Sample {
            id: 0,
            name: String::new(),
            flags: 0,
            tags: vec![0; 4],
            extra: None,
        }
        .encode(Protocol::V26_3, &mut many_tags);
        assert!(matches!(
            decode_exact::<Sample>(Protocol::V26_3, &many_tags),
            Err(DecodeError::TooLong { len: 4, max: 3 })
        ));
    }

    #[test]
    fn enum_fallback_strategies_match_vanilla_by_id_map() {
        assert_eq!(
            decode_exact::<Mode>(Protocol::V26_3, &[1]).unwrap(),
            Mode::Second
        );
        assert_eq!(
            decode_exact::<Mode>(Protocol::V26_3, &[9]).unwrap(),
            Mode::First
        );
        assert_eq!(
            decode_exact::<Turn>(Protocol::V26_3, &[6]).unwrap(),
            Turn::South
        );
        assert_eq!(
            decode_exact::<Turn>(Protocol::V26_3, &[0xFF, 0xFF, 0xFF, 0xFF, 0x0F]).unwrap(),
            Turn::West
        );
        assert!(decode_exact::<Strict>(Protocol::V26_3, &[1]).is_err());
        assert_eq!(roundtrip(&Turn::West), vec![3]);
    }

    #[test]
    fn mv_2_conditional_fields_follow_the_protocol() {
        let value = Gated {
            first: 1,
            kept: 2,
            dropped: 3,
            last: 4,
        };
        let mut out = Vec::new();
        value.encode(Protocol::V26_3, &mut out);
        assert_eq!(out, [1, 2, 4]);
        let mut input: &[u8] = &[1, 2, 4];
        let decoded = Gated::decode(Protocol::V26_3, &mut input).unwrap();
        assert_eq!(decoded.first, 1);
        assert_eq!(decoded.kept, 2);
        assert_eq!(decoded.dropped, 0);
        assert_eq!(decoded.last, 4);
        assert!(input.is_empty());
    }

    #[test]
    fn a_conditional_field_keeps_its_codec() {
        let bytes = encoded(&GatedVar {
            before: 1,
            count: 300,
            after: 2,
        });
        assert_eq!(bytes, [1, 0xAC, 0x02, 2]);
    }

    #[test]
    fn a_field_past_the_end_of_its_window_is_absent() {
        let value = Windowed {
            first: 1,
            window: 2,
            last: 3,
        };
        let mut out = Vec::new();
        value.encode(Protocol::V26_3, &mut out);
        assert_eq!(out, [1, 3]);
        let mut input: &[u8] = &[1, 3];
        let decoded = Windowed::decode(Protocol::V26_3, &mut input).unwrap();
        assert_eq!(decoded.first, 1);
        assert_eq!(decoded.window, 0);
        assert_eq!(decoded.last, 3);
        assert!(input.is_empty());
    }

    #[test]
    fn a_field_without_condition_is_always_present() {
        let bytes = encoded(&Sample {
            id: 300,
            name: "ab".into(),
            flags: 7,
            tags: vec![1, 2],
            extra: Some(-1),
        });
        assert_eq!(&bytes[..6], &[0xAC, 0x02, 0x02, b'a', b'b', 0x07]);
        assert_eq!(&bytes[6..9], &[0x02, 0x01, 0x02]);
        assert_eq!(bytes[9], 0x01);
        assert_eq!(bytes.len(), 20);
    }
}
