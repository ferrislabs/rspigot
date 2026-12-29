use rspigot_protocol::Protocol;
use rspigot_protocol::codec::{Encode, decode_exact};
use rspigot_protocol::play::serverbound::PlayerActionKind as Kind;

#[test]
fn mv_41_player_action_ranks_follow_the_protocol() {
    let shared = [
        Kind::StartDestroyBlock,
        Kind::ChangeDestroyDirection,
        Kind::AbortDestroyBlock,
        Kind::StopDestroyBlock,
        Kind::DropAllItems,
        Kind::DropItem,
        Kind::ReleaseUseItem,
    ];
    let table = [
        (Protocol::V26_3, vec![Kind::SwapItemWithOffhand, Kind::Stab]),
        (
            Protocol::V26_4,
            vec![Kind::CancelUseItem, Kind::SwapItemWithOffhand, Kind::Stab],
        ),
        (
            Protocol::V26_4_1,
            vec![Kind::CancelUseItem, Kind::SwapItemWithOffhand, Kind::Stab],
        ),
    ];
    for (protocol, tail) in table {
        let kinds: Vec<Kind> = shared.into_iter().chain(tail).collect();
        for (rank, kind) in kinds.iter().enumerate() {
            let wire = [u8::try_from(rank).unwrap()];
            assert_eq!(decode_exact::<Kind>(protocol, &wire).unwrap(), *kind);
            let mut out = Vec::new();
            kind.encode(protocol, &mut out);
            assert_eq!(out, wire);
        }
        let past = [u8::try_from(kinds.len()).unwrap()];
        assert!(decode_exact::<Kind>(protocol, &past).is_err());
    }
}
