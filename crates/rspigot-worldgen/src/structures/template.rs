use std::io::Read;

use flate2::read::GzDecoder;
use rspigot_nbt::{Compound, Tag};
use serde_json::{Map, Value, json};

use rspigot_blocks::StateId;
use rspigot_core::ports::{TemplateMirror, TemplateRotation};

use super::blueprint::Blueprint;
use super::pack::PackError;
use super::render::template_blocks;

type Pos = (i32, i32, i32);

pub(crate) fn saved_blocks(
    data: &Compound,
    origin: Pos,
    rotation: TemplateRotation,
    mirror: TemplateMirror,
    integrity: f32,
    seed: i32,
) -> Result<Vec<(Pos, StateId)>, PackError> {
    let value = decode_compound(data)?;
    let blueprint = Blueprint::parse(&value).ok_or_else(|| invalid("palette"))?;
    Ok(template_blocks(
        &blueprint, origin, rotation, mirror, integrity, seed,
    ))
}

fn typed(kind: &str, value: Value) -> Value {
    let mut map = Map::new();
    map.insert(format!("${kind}"), value);
    Value::Object(map)
}

fn convert(tag: &Tag) -> Value {
    match tag {
        Tag::Byte(n) => typed("b", json!(n)),
        Tag::Short(n) => typed("s", json!(n)),
        Tag::Int(n) => json!(n),
        Tag::Long(n) => typed("l", json!(n)),
        Tag::Float(n) => typed("f", json!(f64::from(*n))),
        Tag::Double(n) => json!(n),
        Tag::ByteArray(items) => typed(
            "ba",
            Value::Array(items.iter().map(|n| json!(*n as i8)).collect()),
        ),
        Tag::String(text) => json!(text),
        Tag::List(items) => Value::Array(items.iter().map(convert).collect()),
        Tag::Compound(compound) => compound_json(compound),
        Tag::IntArray(items) => typed("ia", json!(items)),
        Tag::LongArray(items) => typed("la", json!(items)),
    }
}

fn compound_json(compound: &Compound) -> Value {
    Value::Object(
        compound
            .iter()
            .map(|(key, value)| (key.to_owned(), convert(value)))
            .collect(),
    )
}

fn invalid(what: &str) -> PackError {
    PackError::Invalid(format!("template has no valid {what}"))
}

fn triple(tag: Option<&[Tag]>, what: &str) -> Result<Vec<Value>, PackError> {
    let items = tag
        .filter(|items| items.len() == 3)
        .ok_or_else(|| invalid(what))?;
    Ok(items.iter().map(convert).collect())
}

fn palette(entries: &[Tag]) -> Value {
    Value::Array(
        entries
            .iter()
            .filter_map(Tag::as_compound)
            .map(|entry| {
                let name = entry
                    .get_str("Name")
                    .or_else(|| entry.get_str("id"))
                    .unwrap_or("minecraft:air");
                let mut row = vec![json!(name)];
                let properties = entry
                    .get_compound("Properties")
                    .or_else(|| entry.get_compound("properties"));
                if let Some(properties) = properties {
                    let mut pairs: Vec<(&str, &str)> = properties
                        .iter()
                        .filter_map(|(key, value)| Some((key, value.as_str()?)))
                        .collect();
                    pairs.sort_unstable();
                    row.extend(pairs.into_iter().map(|(key, value)| json!([key, value])));
                }
                Value::Array(row)
            })
            .collect(),
    )
}

pub(crate) fn decode(bytes: &[u8]) -> Result<Value, PackError> {
    let mut raw = Vec::new();
    if bytes.starts_with(&[0x1f, 0x8b]) {
        GzDecoder::new(bytes).read_to_end(&mut raw)?;
    } else {
        raw.extend_from_slice(bytes);
    }
    let mut input = raw.as_slice();
    let (_, root) = rspigot_nbt::read_named(&mut input)?;
    decode_compound(&root)
}

pub(crate) fn decode_compound(root: &Compound) -> Result<Value, PackError> {
    let size = triple(root.get_list("size"), "size")?;
    let palettes: Vec<Value> = match root.get_list("palettes") {
        Some(lists) => lists.iter().filter_map(Tag::as_list).map(palette).collect(),
        None => vec![palette(
            root.get_list("palette").ok_or_else(|| invalid("palette"))?,
        )],
    };
    let mut blocks = Vec::new();
    for block in root.get_list("blocks").ok_or_else(|| invalid("blocks"))? {
        let block = block.as_compound().ok_or_else(|| invalid("block"))?;
        let mut row = triple(block.get_list("pos"), "block position")?;
        row.push(json!(
            block
                .get_i32("state")
                .ok_or_else(|| invalid("block state"))?
        ));
        if let Some(nbt) = block.get_compound("nbt") {
            row.push(compound_json(nbt));
        }
        blocks.push(Value::Array(row));
    }
    let entities: Vec<Value> = root
        .get_list("entities")
        .unwrap_or_default()
        .iter()
        .filter_map(Tag::as_compound)
        .filter_map(|entity| {
            Some(json!({
                "pos": Value::Array(entity.get_list("pos")?.iter().map(convert).collect()),
                "block_pos": Value::Array(entity.get_list("blockPos")?.iter().map(convert).collect()),
                "nbt": compound_json(entity.get_compound("nbt")?),
            }))
        })
        .collect();
    Ok(json!({
        "size": size,
        "palettes": palettes,
        "blocks": blocks,
        "entities": entities,
    }))
}

#[cfg(test)]
mod tests {
    use rspigot_nbt::write_named;

    use super::*;

    fn saved() -> Compound {
        let ints = |values: [i32; 3]| Tag::List(values.into_iter().map(Tag::Int).collect());
        Compound::new()
            .with("size", ints([2, 1, 1]))
            .with(
                "palette",
                Tag::List(vec![Tag::Compound(
                    Compound::new().with("Name", "minecraft:stone"),
                )]),
            )
            .with(
                "blocks",
                Tag::List(vec![
                    Tag::Compound(
                        Compound::new()
                            .with("pos", ints([0, 0, 0]))
                            .with("state", 0),
                    ),
                    Tag::Compound(
                        Compound::new()
                            .with("pos", ints([1, 0, 0]))
                            .with("state", 0),
                    ),
                ]),
            )
            .with("entities", Tag::List(Vec::new()))
    }

    #[test]
    fn decode_compound_reads_a_saved_template_like_a_datapack_file() {
        let value = decode_compound(&saved()).expect("decodes");
        assert_eq!(value["size"], json!([2, 1, 1]));
        assert_eq!(value["palettes"], json!([[["minecraft:stone"]]]));
        assert_eq!(value["blocks"], json!([[0, 0, 0, 0], [1, 0, 0, 0]]));
    }

    #[test]
    fn decode_compound_agrees_with_decode_on_the_same_file() {
        let mut raw = Vec::new();
        write_named(&mut raw, "", &saved());
        assert_eq!(
            decode(&raw).expect("bytes"),
            decode_compound(&saved()).expect("compound")
        );
    }

    #[test]
    fn decode_compound_rejects_a_template_without_size() {
        assert!(decode_compound(&Compound::new()).is_err());
    }
}
