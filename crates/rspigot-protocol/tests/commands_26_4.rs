use rspigot_protocol::Protocol;
use rspigot_protocol::codec::{DecodeError, Encode, decode_exact};
use rspigot_protocol::play::commands::{
    ArgumentParser, CommandNode, CommandNodeKind, Commands, SimpleParser, StringKind, parser,
};

const IDS: [(i32, u8); 62] = [
    (0, 4),
    (1, 15),
    (2, 11),
    (3, 24),
    (4, 29),
    (5, 62),
    (6, 12),
    (7, 18),
    (8, 1),
    (9, 5),
    (10, 61),
    (11, 60),
    (12, 3),
    (13, 2),
    (14, 28),
    (15, 25),
    (16, 55),
    (17, 22),
    (18, 6),
    (19, 51),
    (20, 33),
    (21, 34),
    (22, 36),
    (23, 35),
    (24, 37),
    (25, 38),
    (26, 39),
    (27, 40),
    (28, 0),
    (29, 47),
    (30, 49),
    (31, 48),
    (32, 53),
    (33, 54),
    (34, 26),
    (35, 27),
    (36, 44),
    (37, 17),
    (38, 13),
    (39, 23),
    (40, 16),
    (41, 10),
    (42, 19),
    (43, 58),
    (44, 45),
    (45, 45),
    (46, 43),
    (47, 43),
    (48, 46),
    (49, 56),
    (50, 57),
    (51, 21),
    (52, 32),
    (53, 31),
    (54, 30),
    (55, 7),
    (56, 8),
    (57, 50),
    (58, 9),
    (59, 14),
    (60, 52),
    (61, 59),
];

const NEW_PROTOCOLS: [Protocol; 2] = [Protocol::V26_4, Protocol::V26_4_1];

fn simple(id: i32) -> ArgumentParser {
    ArgumentParser::Simple(SimpleParser::new(id).unwrap())
}

fn tree(arguments: Vec<(ArgumentParser, Option<&str>)>) -> Commands {
    let mut nodes = vec![CommandNode {
        kind: CommandNodeKind::Root,
        executable: false,
        restricted: false,
        children: (1..=arguments.len() as i32).collect(),
        redirect: None,
    }];
    nodes.extend(
        arguments
            .into_iter()
            .map(|(parser, suggestions)| CommandNode {
                kind: CommandNodeKind::Argument {
                    name: "a".into(),
                    parser,
                    suggestions: suggestions.map(str::to_owned),
                },
                executable: false,
                restricted: false,
                children: vec![],
                redirect: None,
            }),
    );
    Commands {
        nodes,
        root_index: 0,
    }
}

fn encode(commands: &Commands, protocol: Protocol) -> Vec<u8> {
    let mut out = Vec::new();
    commands.encode(protocol, &mut out);
    out
}

fn argument_bytes(
    parser: ArgumentParser,
    suggestions: Option<&str>,
    protocol: Protocol,
) -> Vec<u8> {
    let bytes = encode(&tree(vec![(parser, suggestions)]), protocol);
    bytes[8..bytes.len() - 1].to_vec()
}

fn raw_tree(flags: u8, argument: &[u8]) -> Vec<u8> {
    let mut bytes = vec![2, 0x00, 1, 1, flags, 0, 1, b'a'];
    bytes.extend_from_slice(argument);
    bytes.push(0);
    bytes
}

fn every_parser() -> Vec<ArgumentParser> {
    let registry = || "r".to_owned();
    vec![
        ArgumentParser::Float {
            min: Some(1.0),
            max: None,
        },
        ArgumentParser::Double {
            min: None,
            max: Some(2.0),
        },
        ArgumentParser::Integer {
            min: Some(3),
            max: Some(4),
        },
        ArgumentParser::Long {
            min: None,
            max: None,
        },
        ArgumentParser::String(StringKind::SingleWord),
        ArgumentParser::String(StringKind::QuotablePhrase),
        ArgumentParser::String(StringKind::GreedyPhrase),
        ArgumentParser::Entity {
            single: true,
            players_only: true,
        },
        ArgumentParser::ScoreHolder { multiple: true },
        ArgumentParser::Time { min: i32::MIN },
        ArgumentParser::Time { min: 0 },
        ArgumentParser::ResourceOrTag {
            registry: registry(),
        },
        ArgumentParser::Resource {
            registry: registry(),
        },
        ArgumentParser::ResourceSelector {
            registry: registry(),
        },
        simple(parser::BOOL),
        simple(parser::VEC3),
        simple(parser::VEC2),
        simple(parser::LOOT_TABLE),
        simple(parser::LOOT_PREDICATE),
        simple(parser::LOOT_MODIFIER),
        simple(parser::SLOT_SOURCE),
        simple(parser::CONTEXT_INT_PROVIDER),
        simple(parser::CONTEXT_FLOAT_PROVIDER),
    ]
}

fn key_parsers() -> [ArgumentParser; 2] {
    [
        ArgumentParser::ResourceOrTagKey {
            registry: "r".into(),
        },
        ArgumentParser::ResourceKey {
            registry: "r".into(),
        },
    ]
}

#[test]
fn mv_43_each_argument_type_writes_its_26_4_id() {
    for protocol in NEW_PROTOCOLS {
        for (old, new) in IDS {
            if SimpleParser::new(old).is_some() {
                assert_eq!(argument_bytes(simple(old), None, protocol)[0], new, "{old}");
            }
        }
        let registry = || "r".to_owned();
        let structured = [
            ArgumentParser::Float {
                min: None,
                max: None,
            },
            ArgumentParser::Double {
                min: None,
                max: None,
            },
            ArgumentParser::Integer {
                min: None,
                max: None,
            },
            ArgumentParser::Long {
                min: None,
                max: None,
            },
            ArgumentParser::String(StringKind::SingleWord),
            ArgumentParser::Entity {
                single: false,
                players_only: false,
            },
            ArgumentParser::ScoreHolder { multiple: false },
            ArgumentParser::Time { min: 0 },
            ArgumentParser::ResourceOrTag {
                registry: registry(),
            },
            ArgumentParser::ResourceOrTagKey {
                registry: registry(),
            },
            ArgumentParser::Resource {
                registry: registry(),
            },
            ArgumentParser::ResourceKey {
                registry: registry(),
            },
            ArgumentParser::ResourceSelector {
                registry: registry(),
            },
        ];
        for parser in structured {
            let (_, new) = IDS[parser.id() as usize];
            assert_eq!(argument_bytes(parser, None, protocol)[0], new);
        }
    }
}

#[test]
fn mv_43_a_string_becomes_one_of_three_types() {
    for (kind, id) in [
        (StringKind::SingleWord, 62),
        (StringKind::QuotablePhrase, 42),
        (StringKind::GreedyPhrase, 20),
    ] {
        let bytes = argument_bytes(ArgumentParser::String(kind), None, Protocol::V26_4);
        assert_eq!(bytes, [id]);
    }
}

#[test]
fn mv_43_time_writes_a_flags_byte() {
    let none = ArgumentParser::Time { min: i32::MIN };
    let zero = ArgumentParser::Time { min: 0 };
    assert_eq!(argument_bytes(none, None, Protocol::V26_4), [58, 0]);
    assert_eq!(
        argument_bytes(zero, None, Protocol::V26_4),
        [58, 1, 0, 0, 0, 0]
    );
}

#[test]
fn mv_43_vectors_write_true() {
    let vec3 = argument_bytes(simple(parser::VEC3), None, Protocol::V26_4);
    let vec2 = argument_bytes(simple(parser::VEC2), None, Protocol::V26_4);
    assert_eq!(vec3, [61, 1]);
    assert_eq!(vec2, [60, 1]);
}

#[test]
fn mv_43_the_six_context_types_write_their_key_set() {
    for (old, expected) in [
        (parser::LOOT_TABLE, [32, 2]),
        (parser::LOOT_PREDICATE, [31, 3]),
        (parser::LOOT_MODIFIER, [30, 4]),
        (parser::SLOT_SOURCE, [50, 5]),
        (parser::CONTEXT_INT_PROVIDER, [8, 6]),
        (parser::CONTEXT_FLOAT_PROVIDER, [7, 6]),
    ] {
        assert_eq!(argument_bytes(simple(old), None, Protocol::V26_4), expected);
    }
}

#[test]
fn mv_43_a_suggestion_is_a_number() {
    for (name, number) in [
        ("minecraft:ask_server", 0),
        ("minecraft:available_sounds", 1),
        ("minecraft:summonable_entities", 2),
        ("minecraft:post_effects", 3),
        ("example:other", 0),
    ] {
        let bytes = argument_bytes(simple(parser::BOOL), Some(name), Protocol::V26_4);
        assert_eq!(bytes, [4, number], "{name}");
    }
}

#[test]
fn mv_43_the_777_bytes_do_not_change() {
    let mut arguments: Vec<_> = every_parser()
        .into_iter()
        .chain(key_parsers())
        .map(|parser| (parser, None))
        .collect();
    arguments.push((simple(parser::BOOL), Some("minecraft:ask_server")));
    let expected: Vec<u8> = vec![
        27, 0, 26, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22,
        23, 24, 25, 26, 2, 0, 1, 97, 1, 1, 63, 128, 0, 0, 2, 0, 1, 97, 2, 2, 64, 0, 0, 0, 0, 0, 0,
        0, 2, 0, 1, 97, 3, 3, 0, 0, 0, 3, 0, 0, 0, 4, 2, 0, 1, 97, 4, 0, 2, 0, 1, 97, 5, 0, 2, 0,
        1, 97, 5, 1, 2, 0, 1, 97, 5, 2, 2, 0, 1, 97, 6, 3, 2, 0, 1, 97, 31, 1, 2, 0, 1, 97, 43,
        128, 0, 0, 0, 2, 0, 1, 97, 43, 0, 0, 0, 0, 2, 0, 1, 97, 44, 1, 114, 2, 0, 1, 97, 46, 1,
        114, 2, 0, 1, 97, 48, 1, 114, 2, 0, 1, 97, 0, 2, 0, 1, 97, 10, 2, 0, 1, 97, 11, 2, 0, 1,
        97, 52, 2, 0, 1, 97, 53, 2, 0, 1, 97, 54, 2, 0, 1, 97, 57, 2, 0, 1, 97, 56, 2, 0, 1, 97,
        55, 2, 0, 1, 97, 45, 1, 114, 2, 0, 1, 97, 47, 1, 114, 18, 0, 1, 97, 0, 20, 109, 105, 110,
        101, 99, 114, 97, 102, 116, 58, 97, 115, 107, 95, 115, 101, 114, 118, 101, 114, 0,
    ];
    assert_eq!(encode(&tree(arguments), Protocol::V26_3), expected);
}

#[test]
fn a_26_4_tree_decodes_to_the_same_value() {
    let mut arguments: Vec<_> = every_parser()
        .into_iter()
        .map(|parser| (parser, None))
        .collect();
    arguments.push((simple(parser::BOOL), Some("minecraft:post_effects")));
    let commands = tree(arguments);
    let bytes = encode(&commands, Protocol::V26_4);
    assert_eq!(
        decode_exact::<Commands>(Protocol::V26_4, &bytes),
        Ok(commands)
    );

    let [or_tag_key, key] = key_parsers();
    let sent = tree(vec![(or_tag_key, None), (key, None)]);
    let received = tree(vec![
        (
            ArgumentParser::ResourceOrTag {
                registry: "r".into(),
            },
            None,
        ),
        (
            ArgumentParser::Resource {
                registry: "r".into(),
            },
            None,
        ),
    ]);
    let bytes = encode(&sent, Protocol::V26_4);
    assert_eq!(
        decode_exact::<Commands>(Protocol::V26_4, &bytes),
        Ok(received)
    );
}

#[test]
fn the_literal_suggestion_type_is_read() {
    let bytes = raw_tree(0x12, &[4, 4, 2, 1, b'x', 1, b'y']);
    assert_eq!(
        decode_exact::<Commands>(Protocol::V26_4, &bytes),
        Ok(tree(vec![(
            simple(parser::BOOL),
            Some("minecraft:ask_server")
        )]))
    );
}

#[test]
fn an_unknown_argument_type_is_an_error() {
    for id in [41, 63] {
        assert_eq!(
            decode_exact::<Commands>(Protocol::V26_4, &raw_tree(0x02, &[id])),
            Err(DecodeError::InvalidValue {
                field: "command argument type",
                value: i64::from(id),
            })
        );
    }
}

#[test]
fn an_unknown_suggestion_type_is_an_error() {
    assert_eq!(
        decode_exact::<Commands>(Protocol::V26_4, &raw_tree(0x12, &[4, 5])),
        Err(DecodeError::InvalidValue {
            field: "command suggestion type",
            value: 5,
        })
    );
}
