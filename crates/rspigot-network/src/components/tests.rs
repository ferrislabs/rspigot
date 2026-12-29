use rspigot_nbt::{Compound, Tag};
use rspigot_protocol::Protocol;
use rspigot_protocol::play::wire::write_var;
use rspigot_versions::{Ids, StaticRegistry};

use super::{Reg, component_name, component_type};
use super::{component_hasher, decode_components, encode_components, encode_value, schema};

fn ids() -> Ids {
    Ids::of(Protocol::V26_3)
}

const GOLDEN: &[(&str, &str)] = &[
    ("family1", include_str!("golden/family1.txt")),
    ("family2", include_str!("golden/family2.txt")),
    ("family3", include_str!("golden/family3.txt")),
];

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Vec<u8> {
    (0..text.len())
        .step_by(2)
        .map(|at| u8::from_str_radix(&text[at..at + 2], 16).unwrap())
        .collect()
}

fn parse(snbt: &str) -> Tag {
    rspigot_nbt::parse_tag(snbt).unwrap_or_else(|error| panic!("{snbt}: {error:?}"))
}

#[test]
fn every_golden_value_encodes_to_the_vanilla_bytes_and_decodes_back() {
    let mut checked = 0;
    for (family, text) in GOLDEN {
        for line in text.lines().filter(|line| !line.trim().is_empty()) {
            let mut parts = line.splitn(3, " | ");
            let (name, snbt, expected) = (
                parts.next().unwrap(),
                parts.next().unwrap(),
                parts.next().unwrap(),
            );
            let label = format!("{family}: {name} {snbt}");
            let value = parse(snbt);
            let encoded =
                encode_value(ids(), name, &value).unwrap_or_else(|| panic!("{label}: encode"));
            assert_eq!(hex(&encoded.data), expected, "{label}");
            let node = schema::node(name).unwrap();
            let bytes = unhex(expected);
            let mut input = bytes.as_slice();
            let decoded = node
                .decode(ids(), &mut input)
                .unwrap_or_else(|| panic!("{label}: decode"));
            assert!(input.is_empty(), "{label}: trailing bytes");
            let again =
                encode_value(ids(), name, &decoded).unwrap_or_else(|| panic!("{label}: re-encode"));
            assert_eq!(hex(&again.data), expected, "{label}: round trip");
            checked += 1;
        }
    }
    assert!(checked > 0);
}

#[test]
fn a_component_patch_round_trips_through_the_wire_and_marks_removals() {
    let components = parse(
        r#"{"minecraft:custom_name":"X","minecraft:max_stack_size":3,"!minecraft:rarity":{}}"#,
    );
    let Tag::Compound(components) = components else {
        panic!("compound");
    };
    let patch = encode_components(ids(), &components);
    assert_eq!(patch.added.len(), 2);
    assert_eq!(patch.removed.len(), 1);
    assert!(patch.added[0].type_id < patch.added[1].type_id);
    let decoded = decode_components(ids(), &patch);
    assert_eq!(decoded, components);
}

#[test]
fn styled_text_travels_as_network_nbt() {
    let styled = parse(r#"{text:"Hi",color:"gold",bold:1b}"#);
    let encoded = encode_value(ids(), "minecraft:custom_name", &styled).unwrap();
    let mut input = encoded.data.as_slice();
    let decoded = schema::node("minecraft:custom_name")
        .unwrap()
        .decode(ids(), &mut input)
        .unwrap();
    let compound = decoded.as_compound().unwrap();
    assert_eq!(compound.get_str("text"), Some("Hi"));
    assert_eq!(compound.get_str("color"), Some("gold"));
    assert_eq!(compound.get_bool("bold"), Some(true));
}

#[test]
fn a_hidden_effect_nests_inside_the_effect_details() {
    let effect = parse(
        r#"{custom_effects:[{id:"minecraft:speed",amplifier:2,duration:100,hidden_effect:{amplifier:1,duration:50}}]}"#,
    );
    let encoded = encode_value(ids(), "minecraft:potion_contents", &effect).unwrap();
    let mut input = encoded.data.as_slice();
    let decoded = schema::node("minecraft:potion_contents")
        .unwrap()
        .decode(ids(), &mut input)
        .unwrap();
    let effects = decoded
        .as_compound()
        .unwrap()
        .get_list("custom_effects")
        .unwrap();
    let hidden = effects[0]
        .as_compound()
        .unwrap()
        .get_compound("hidden_effect")
        .unwrap();
    assert_eq!(hidden.get_i32("duration"), Some(50));
    assert_eq!(hidden.get_i32("amplifier"), Some(1));
}

#[test]
fn a_map_post_processing_value_is_its_ordinal() {
    let encoded = encode_value(
        ids(),
        "minecraft:map_post_processing",
        &Tag::String("scale".to_owned()),
    );
    assert_eq!(encoded.unwrap().data, vec![1]);
}

const EAT: &str = "minecraft:entity.generic.eat";
const EQUIP: &str = "minecraft:item.armor.equip_generic";
const SNIP: &str = "minecraft:item.shears.snip";

fn holder(ids: Ids, sound: &str) -> Vec<u8> {
    let id = Reg::Static(StaticRegistry::SoundEvent)
        .index(ids, sound)
        .unwrap();
    let mut out = Vec::new();
    write_var(id + 1, &mut out);
    out
}

#[test]
fn mv_44_three_components_take_the_26_4_form() {
    let values = [
        ("minecraft:tooltip_display", "{}".to_owned()),
        ("minecraft:consumable", format!(r#"{{sound:"{EAT}"}}"#)),
        (
            "minecraft:equippable",
            format!(r#"{{slot:"head",equip_sound:"{EQUIP}",shearing_sound:"{SNIP}"}}"#),
        ),
    ];
    for protocol in [Protocol::V26_3, Protocol::V26_4] {
        let ids = Ids::of(protocol);
        let presence: &[u8] = if protocol == Protocol::V26_3 {
            &[]
        } else {
            &[1]
        };
        let expected = [
            [presence, &[0, 0]].concat(),
            [
                &[0x3f, 0xcc, 0xcc, 0xcd, 1],
                presence,
                &holder(ids, EAT),
                &[1, 0],
            ]
            .concat(),
            [
                &[4],
                presence,
                &holder(ids, EQUIP),
                &[0, 0, 0, 1, 1, 1, 0, 0],
                presence,
                &holder(ids, SNIP),
            ]
            .concat(),
        ];
        let mut stack = Compound::new();
        for ((name, snbt), bytes) in values.iter().zip(expected) {
            let value = parse(snbt);
            assert_eq!(
                encode_value(ids, name, &value).unwrap().data,
                bytes,
                "{name}"
            );
            stack.insert(*name, value);
        }
        let patch = encode_components(ids, &stack);
        let decoded = decode_components(ids, &patch);
        assert_eq!(decoded.len(), 3);
        assert_eq!(encode_components(ids, &decoded), patch);
    }
}

#[test]
fn a_sound_without_a_client_id_is_written_by_name() {
    const SILENT: &str = "minecraft:intentionally_empty";
    let value = parse(&format!(r#"{{slot:"head",equip_sound:"{SILENT}"}}"#));
    let tail = |ids: Ids, presence: &[u8]| {
        [&[0, 0, 0, 1, 1, 1, 0, 0], presence, &holder(ids, SNIP)].concat()
    };
    assert_eq!(
        encode_value(ids(), "minecraft:equippable", &value)
            .unwrap()
            .data,
        [&[4][..], &holder(ids(), SILENT), &tail(ids(), &[])].concat()
    );
    let ids = Ids::of(Protocol::V26_4_1);
    assert_eq!(
        Reg::Static(StaticRegistry::SoundEvent).index(ids, SILENT),
        None
    );
    let mut direct = vec![0];
    write_var(i32::try_from(SILENT.len()).unwrap(), &mut direct);
    direct.extend_from_slice(SILENT.as_bytes());
    direct.push(0);
    assert_eq!(
        encode_value(ids, "minecraft:equippable", &value)
            .unwrap()
            .data,
        [&[4, 1][..], &direct, &tail(ids, &[1])].concat()
    );
}

#[test]
fn a_sound_name_a_client_cannot_parse_drops_the_component() {
    let value = parse(r#"{slot:"head",equip_sound:"Boing Boing"}"#);
    for protocol in [Protocol::V26_3, Protocol::V26_4_1] {
        assert!(encode_value(Ids::of(protocol), "minecraft:equippable", &value).is_none());
    }
}

#[test]
fn mv_44_a_consumable_without_sound_reads_the_default() {
    let bytes = [0x3f, 0xcc, 0xcc, 0xcd, 1, 0, 1, 0];
    let mut input = bytes.as_slice();
    let decoded = schema::node("minecraft:consumable")
        .unwrap()
        .decode(Ids::of(Protocol::V26_4), &mut input)
        .unwrap();
    assert!(input.is_empty());
    assert_eq!(decoded.as_compound().unwrap().get_str("sound"), Some(EAT));
}

#[test]
fn a_dispense_behavior_from_the_client_is_dropped() {
    let ids = Ids::of(Protocol::V26_4);
    let mut bytes = Vec::new();
    write_var(
        Reg::Static(StaticRegistry::Item)
            .index(ids, "minecraft:stone")
            .unwrap(),
        &mut bytes,
    );
    bytes.extend([1, 2, 1, 45, 8, 0, 1, b'a']);
    write_var(
        component_type(ids, "minecraft:custom_name").unwrap(),
        &mut bytes,
    );
    bytes.extend([8, 0, 1, b'A', 45]);
    let mut input = bytes.as_slice();
    let decoded = schema::node("minecraft:use_remainder")
        .unwrap()
        .decode(ids, &mut input)
        .unwrap();
    assert!(input.is_empty());
    assert_eq!(
        decoded,
        parse(r#"{id:"minecraft:stone",count:1,components:{"minecraft:custom_name":"A"}}"#)
    );
}

#[test]
fn mv_44_the_hash_of_a_default_sound_is_written_for_26_4() {
    let plain =
        |snbt: &str| component_hasher(Protocol::V26_3)("minecraft:custom_data", &parse(snbt));
    let cases = [
        (
            "minecraft:consumable",
            "{}".to_owned(),
            format!(r#"{{sound:"{EAT}"}}"#),
        ),
        (
            "minecraft:equippable",
            r#"{slot:"head"}"#.to_owned(),
            format!(r#"{{slot:"head",equip_sound:"{EQUIP}",shearing_sound:"{SNIP}"}}"#),
        ),
    ];
    for (name, short, long) in cases {
        for snbt in [&short, &long] {
            let value = parse(snbt);
            assert_eq!(
                component_hasher(Protocol::V26_3)(name, &value),
                plain(&short)
            );
            assert_eq!(
                component_hasher(Protocol::V26_4)(name, &value),
                plain(&long)
            );
        }
    }
}

fn old() -> Ids {
    Ids::of(Protocol::V26_2)
}

fn client_index(ids: Ids, registry: StaticRegistry, name: &str) -> i32 {
    crate::registry::client_index(ids, registry, name).unwrap()
}

fn encoded(ids: Ids, name: &str, snbt: &str) -> Vec<u8> {
    encode_value(ids, name, &parse(snbt)).unwrap().data
}

fn decoded(ids: Ids, name: &str, bytes: &[u8]) -> Tag {
    let mut input = bytes;
    let value = schema::node(name).unwrap().decode(ids, &mut input).unwrap();
    assert!(input.is_empty(), "{name}: trailing bytes");
    value
}

fn var(value: i32) -> Vec<u8> {
    let mut out = Vec::new();
    write_var(value, &mut out);
    out
}

fn string(value: &str) -> Vec<u8> {
    let mut out = var(i32::try_from(value.len()).unwrap());
    out.extend_from_slice(value.as_bytes());
    out
}

fn compound(snbt: &str) -> rspigot_nbt::Compound {
    parse(snbt).as_compound().unwrap().clone()
}

#[test]
fn mv_2_attack_animation_is_written_as_the_swing_animation_of_26_2() {
    let components = compound(
        r#"{"minecraft:attack_animation":{type:"stab",duration:9},"minecraft:interact_animation":{type:"whack"}}"#,
    );
    let patch = encode_components(old(), &components);
    assert_eq!(patch.added.len(), 1);
    assert_eq!(patch.added[0].type_id, 40);
    assert_eq!(patch.added[0].data, [2, 9]);
    let back = decode_components(old(), &patch);
    assert_eq!(back.len(), 1);
    assert!(back.get("minecraft:attack_animation").is_some());
    assert_eq!(
        component_name(old(), 40),
        Some("minecraft:attack_animation")
    );
    assert_eq!(component_name(old(), 45), None);
}

#[test]
fn mv_2_the_instrument_has_no_durability_damage_in_26_2() {
    let snbt = r#"{sound_event:"minecraft:entity.generic.eat",use_duration:2.0f,range:3.0f,durability_damage:4,description:"d"}"#;
    let reference = encoded(ids(), "minecraft:instrument", snbt);
    let bytes = encoded(old(), "minecraft:instrument", snbt);
    assert_eq!(bytes.len(), reference.len() - 1);
    let back = decoded(old(), "minecraft:instrument", &bytes);
    assert_eq!(
        back.as_compound().unwrap().get_i32("durability_damage"),
        Some(0)
    );
}

#[test]
fn mv_2_teleport_randomly_has_no_directional_particles_in_26_2() {
    let snbt = r#"{death_effects:[{type:"minecraft:teleport_randomly",diameter:4.0f,directional_particles:0b}]}"#;
    let reference = encoded(ids(), "minecraft:death_protection", snbt);
    let bytes = encoded(old(), "minecraft:death_protection", snbt);
    assert_eq!(bytes, reference[..reference.len() - 1]);
    let back = decoded(old(), "minecraft:death_protection", &bytes);
    let effects = back
        .as_compound()
        .unwrap()
        .get_list("death_effects")
        .unwrap();
    assert_eq!(
        effects[0]
            .as_compound()
            .unwrap()
            .get_bool("directional_particles"),
        Some(true)
    );
}

#[test]
fn mv_2_an_inline_trim_material_names_its_asset() {
    let snbt = r#"{palette_id:"minecraft:trim/iron",description:"d"}"#;
    let bytes = encoded(old(), "minecraft:provides_trim_material", snbt);
    let mut expected = vec![0];
    expected.extend(string("iron"));
    expected.push(0);
    let mut description = Vec::new();
    rspigot_nbt::write_network(&mut description, &Tag::String("d".to_owned()));
    expected.extend(&description);
    assert_eq!(bytes, expected);
    assert_eq!(
        decoded(old(), "minecraft:provides_trim_material", &bytes),
        parse(snbt)
    );
    let mut with_override = vec![0];
    with_override.extend(string("iron"));
    with_override.push(1);
    with_override.extend(string("minecraft:iron"));
    with_override.extend(string("iron_darker"));
    with_override.extend(&description);
    assert_eq!(
        decoded(old(), "minecraft:provides_trim_material", &with_override),
        parse(snbt)
    );
}

#[test]
fn mv_2_pot_decorations_are_a_list_of_item_ids() {
    let snbt = r#"{back:{id:"minecraft:angler_pottery_sherd",count:3},front:{id:"minecraft:poplar_button"}}"#;
    let bytes = encoded(old(), "minecraft:pot_decorations", snbt);
    let id = |name| client_index(old(), StaticRegistry::Item, name);
    let mut expected = var(4);
    for name in [
        "minecraft:angler_pottery_sherd",
        "minecraft:brick",
        "minecraft:brick",
        "minecraft:poplar_button",
    ] {
        expected.extend(var(id(name)));
    }
    assert_eq!(bytes, expected);
    assert_eq!(
        decoded(old(), "minecraft:pot_decorations", &bytes),
        parse(
            r#"{back:{id:"minecraft:angler_pottery_sherd",count:1},front:{id:"minecraft:pale_oak_button",count:1}}"#
        )
    );
    let mut short = var(1);
    short.extend(var(id("minecraft:angler_pottery_sherd")));
    assert_eq!(
        decoded(old(), "minecraft:pot_decorations", &short),
        parse(r#"{back:{id:"minecraft:angler_pottery_sherd",count:1}}"#)
    );
    let mut long = var(5);
    long.extend([1; 5]);
    let mut input = long.as_slice();
    let node = schema::node("minecraft:pot_decorations").unwrap();
    assert_eq!(node.decode(old(), &mut input), None);
}

#[test]
fn mv_2_a_hidden_component_without_an_image_is_dropped() {
    let snbt =
        r#"{hidden_components:["minecraft:waxed","minecraft:attack_animation","minecraft:lore"]}"#;
    let bytes = encoded(old(), "minecraft:tooltip_display", snbt);
    let lore = component_type(old(), "minecraft:lore").unwrap();
    let mut expected = vec![0, 2];
    expected.extend(var(40));
    expected.extend(var(lore));
    assert_eq!(bytes, expected);
    let mut with_map_color = vec![0, 2];
    with_map_color.extend(var(45));
    with_map_color.extend(var(lore));
    let back = decoded(old(), "minecraft:tooltip_display", &with_map_color);
    assert_eq!(
        back.as_compound().unwrap().get_list("hidden_components"),
        Some(&[Tag::String("minecraft:lore".to_owned())][..])
    );
}

#[test]
fn mv_2_values_the_26_2_codec_refuses_are_clamped() {
    let zero = r#"{type:"stab",duration:0}"#;
    assert_eq!(encoded(old(), "minecraft:attack_animation", zero), [2, 1]);
    assert_eq!(encoded(ids(), "minecraft:attack_animation", zero), [2, 0]);
    let horn = r#"{sound_event:"minecraft:entity.generic.eat",use_duration:0.0f,range:3.0f,description:"d"}"#;
    let back = decoded(
        old(),
        "minecraft:instrument",
        &encoded(old(), "minecraft:instrument", horn),
    );
    let use_duration = back.as_compound().unwrap().get_f64("use_duration").unwrap();
    assert!(use_duration > 0.0);
}

#[test]
fn mv_2_hashes_follow_the_26_2_forms() {
    let hash = |protocol, name: &str, snbt: &str| component_hasher(protocol)(name, &parse(snbt));
    let old = Protocol::V26_2;
    let new = Protocol::V26_3;
    for (name, with, without) in [
        (
            "minecraft:instrument",
            r#"{sound_event:"minecraft:a",use_duration:1.0f,range:1.0f,durability_damage:4,description:"d"}"#,
            r#"{sound_event:"minecraft:a",use_duration:1.0f,range:1.0f,description:"d"}"#,
        ),
        (
            "minecraft:death_protection",
            r#"{death_effects:[{type:"minecraft:teleport_randomly",diameter:4.0f,directional_particles:0b}]}"#,
            r#"{death_effects:[{type:"minecraft:teleport_randomly",diameter:4.0f}]}"#,
        ),
    ] {
        assert_eq!(hash(old, name, with), hash(old, name, without), "{name}");
        assert_ne!(hash(new, name, with), hash(new, name, without), "{name}");
    }
    assert_eq!(
        hash(
            old,
            "minecraft:provides_trim_material",
            r#"{palette_id:"minecraft:trim/iron",description:"d"}"#
        ),
        hash(
            new,
            "minecraft:custom_data",
            r#"{asset_name:"iron",description:"d"}"#
        )
    );
    assert_eq!(
        hash(
            old,
            "minecraft:pot_decorations",
            r#"{back:{id:"minecraft:angler_pottery_sherd",count:3},front:{id:"minecraft:poplar_button"}}"#
        ),
        hash(
            new,
            "minecraft:lore",
            r#"["minecraft:angler_pottery_sherd","minecraft:brick","minecraft:brick","minecraft:pale_oak_button"]"#
        )
    );
    assert_eq!(
        hash(
            old,
            "minecraft:tooltip_display",
            r#"{hidden_components:["minecraft:waxed","minecraft:lore"]}"#
        ),
        hash(
            old,
            "minecraft:tooltip_display",
            r#"{hidden_components:["minecraft:lore"]}"#
        )
    );
    assert_eq!(
        hash(old, "minecraft:attack_animation", r#"{duration:0}"#),
        hash(old, "minecraft:attack_animation", r#"{duration:1}"#)
    );
    assert_eq!(
        hash(
            old,
            "minecraft:bundle_contents",
            r#"[{id:"minecraft:stone",components:{"minecraft:waxed":{},"minecraft:damage":1}}]"#
        ),
        hash(
            old,
            "minecraft:bundle_contents",
            r#"[{id:"minecraft:stone",components:{"minecraft:damage":1}}]"#
        )
    );
}

#[test]
fn mv_3_a_nested_stack_of_775_is_hashed_with_the_775_ids() {
    let name = "minecraft:bundle_contents";
    let with = parse(
        r#"[{id:"minecraft:stone",components:{"minecraft:max_stack_size":1,"minecraft:sulfur_cube_content":{id:"minecraft:stone"}}}]"#,
    );
    let without = parse(r#"[{id:"minecraft:stone",components:{"minecraft:max_stack_size":1}}]"#);
    let old = component_hasher(Protocol::V26_1);
    assert!(old(name, &with).is_some());
    assert_eq!(old(name, &with), old(name, &without));
    let newer = component_hasher(Protocol::V26_2);
    assert_ne!(newer(name, &with), newer(name, &without));
}
