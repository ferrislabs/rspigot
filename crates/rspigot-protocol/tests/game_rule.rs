use rspigot_protocol::Protocol;
use rspigot_protocol::codec::{Encode, decode_exact};
use rspigot_protocol::common::Identifier;
use rspigot_protocol::play::serverbound::{GameRuleEntry, GameRuleKey};

#[test]
fn mv_42_a_game_rule_key_is_an_id_from_779() {
    let name = GameRuleKey::Name(Identifier::parse("minecraft:keep_inventory").unwrap());
    let mut text = vec![24];
    text.extend_from_slice(b"minecraft:keep_inventory");
    let cases = [
        (Protocol::V26_3, name.clone(), text.clone()),
        (Protocol::V26_4, name, text),
        (Protocol::V26_4_1, GameRuleKey::Id(300), vec![0xAC, 0x02]),
    ];
    for (protocol, rule, key) in cases {
        let entry = GameRuleEntry {
            rule,
            value: "1".to_owned(),
        };
        let mut wire = key;
        wire.extend_from_slice(&[1, b'1']);
        let mut out = Vec::new();
        entry.encode(protocol, &mut out);
        assert_eq!(out, wire);
        assert_eq!(
            decode_exact::<GameRuleEntry>(protocol, &wire).unwrap(),
            entry
        );
    }
}
