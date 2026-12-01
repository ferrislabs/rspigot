use rspigot_blocks::{BlockKind, StateFlags};
use rspigot_nbt::{Compound, Tag};

use crate::{BlockPos, BlockStateId, Vec3};

const UUID: &str = "UUID";

fn ints(values: [i32; 3]) -> Tag {
    Tag::List(values.into_iter().map(Tag::Int).collect())
}

fn palette_entry(state: BlockStateId, kind: BlockKind) -> Compound {
    let mut entry = Compound::new().with("Name", kind.name());
    let mut properties = Compound::new();
    for (name, value) in state.properties() {
        properties.insert(name, value);
    }
    if !properties.is_empty() {
        entry.insert("Properties", properties);
    }
    entry
}

struct Filled {
    pos: [i32; 3],
    state: BlockStateId,
    nbt: Option<Compound>,
}

fn class(filled: &Filled) -> u8 {
    match (
        &filled.nbt,
        filled
            .state
            .flags()
            .contains(StateFlags::FULL_COLLISION_CUBE),
    ) {
        (None, true) => 0,
        (Some(_), _) => 1,
        (None, false) => 2,
    }
}

pub fn capture(
    size: [i32; 3],
    block: impl Fn(BlockPos) -> BlockStateId,
    block_entity: impl Fn(BlockPos) -> Option<Compound>,
    entities: &[(Vec3, BlockPos, Compound)],
) -> Compound {
    let mut filled = Vec::new();
    for x in 0..size[0] {
        for y in 0..size[1] {
            for z in 0..size[2] {
                let at = BlockPos::new(x, y, z);
                let state = block(at);
                if state.kind() == Some(BlockKind::StructureVoid) {
                    continue;
                }
                let nbt = block_entity(at).map(|mut data| {
                    for key in ["x", "y", "z"] {
                        data.remove(key);
                    }
                    data
                });
                filled.push(Filled {
                    pos: [x, y, z],
                    state,
                    nbt,
                });
            }
        }
    }
    filled.sort_by_key(|entry| (class(entry), entry.pos[1], entry.pos[0], entry.pos[2]));
    let mut palette: Vec<BlockStateId> = Vec::new();
    let mut rows = Vec::with_capacity(filled.len());
    for entry in filled {
        let index = palette
            .iter()
            .position(|known| *known == entry.state)
            .unwrap_or_else(|| {
                palette.push(entry.state);
                palette.len() - 1
            });
        let mut row = Compound::new()
            .with("pos", ints(entry.pos))
            .with("state", i32::try_from(index).unwrap_or(0));
        if let Some(nbt) = entry.nbt {
            row.insert("nbt", nbt);
        }
        rows.push(Tag::Compound(row));
    }
    let palette: Vec<Tag> = palette
        .into_iter()
        .map(|state| Tag::Compound(palette_entry(state, state.kind().unwrap_or(BlockKind::Air))))
        .collect();
    let saved: Vec<Tag> = entities
        .iter()
        .map(|(pos, block_pos, nbt)| {
            let mut nbt = nbt.clone();
            nbt.remove(UUID);
            Tag::Compound(
                Compound::new()
                    .with(
                        "pos",
                        Tag::List(vec![
                            Tag::Double(pos.x),
                            Tag::Double(pos.y),
                            Tag::Double(pos.z),
                        ]),
                    )
                    .with("blockPos", ints([block_pos.x, block_pos.y, block_pos.z]))
                    .with("nbt", nbt),
            )
        })
        .collect();
    Compound::new()
        .with("size", ints(size))
        .with("palette", Tag::List(palette))
        .with("blocks", Tag::List(rows))
        .with("entities", Tag::List(saved))
}

#[cfg(test)]
mod tests {
    use rspigot_blocks::BlockKind;
    use rspigot_nbt::{Compound, Tag};

    use super::*;
    use crate::{BlockPos, BlockStateId, Vec3};

    fn state(kind: BlockKind) -> BlockStateId {
        kind.default_state()
    }

    fn block_rows(root: &Compound) -> Vec<(Vec<i32>, i32, bool)> {
        root.get_list("blocks")
            .expect("blocks")
            .iter()
            .filter_map(Tag::as_compound)
            .map(|row| {
                let pos = row
                    .get_list("pos")
                    .expect("pos")
                    .iter()
                    .map(|tag| match tag {
                        Tag::Int(n) => *n,
                        _ => panic!("pos is ints"),
                    })
                    .collect();
                (
                    pos,
                    row.get_i32("state").expect("state"),
                    row.contains_key("nbt"),
                )
            })
            .collect()
    }

    fn palette_names(root: &Compound) -> Vec<String> {
        root.get_list("palette")
            .expect("palette")
            .iter()
            .filter_map(Tag::as_compound)
            .map(|entry| entry.get_str("Name").expect("name").to_owned())
            .collect()
    }

    fn world(pos: BlockPos) -> BlockStateId {
        match (pos.x, pos.y, pos.z) {
            (0, 0, 0) => state(BlockKind::Chest),
            (1, 0, 0) => state(BlockKind::StructureVoid),
            (0, 0, 1) => state(BlockKind::Torch),
            (1, 1, 1) => state(BlockKind::Stone),
            (0, 1, 0) => state(BlockKind::Stone),
            (1, 0, 1) => state(BlockKind::Dirt),
            _ => BlockStateId::AIR,
        }
    }

    fn chest_entity(pos: BlockPos) -> Option<Compound> {
        (pos == BlockPos::new(0, 0, 0)).then(|| {
            Compound::new()
                .with("id", "minecraft:chest")
                .with("x", 5)
                .with("y", 6)
                .with("z", 7)
                .with("Items", Tag::List(Vec::new()))
        })
    }

    #[test]
    fn capture_orders_full_blocks_then_block_entities_then_others_each_by_y_x_z() {
        let root = capture([2, 2, 2], world, chest_entity, &[]);
        let rows = block_rows(&root);
        let order: Vec<Vec<i32>> = rows.iter().map(|row| row.0.clone()).collect();
        assert_eq!(
            order,
            vec![
                vec![1, 0, 1],
                vec![0, 1, 0],
                vec![1, 1, 1],
                vec![0, 0, 0],
                vec![0, 0, 1],
                vec![0, 1, 1],
                vec![1, 1, 0],
            ]
        );
        assert_eq!(
            rows.iter().map(|row| row.2).collect::<Vec<_>>(),
            vec![false, false, false, true, false, false, false]
        );
    }

    #[test]
    fn capture_skips_structure_void_and_numbers_the_palette_by_first_appearance() {
        let root = capture([2, 2, 2], world, chest_entity, &[]);
        let names = palette_names(&root);
        assert_eq!(
            names,
            vec![
                "minecraft:dirt",
                "minecraft:stone",
                "minecraft:chest",
                "minecraft:torch",
                "minecraft:air"
            ]
        );
        assert!(!names.iter().any(|name| name.contains("structure_void")));
        let rows = block_rows(&root);
        assert_eq!(
            rows.iter().map(|row| row.1).collect::<Vec<_>>(),
            vec![0, 1, 1, 2, 3, 4, 4]
        );
        assert_eq!(root.get_list("size").map(<[Tag]>::len), Some(3));
    }

    #[test]
    fn capture_strips_the_coordinates_of_block_entity_data_and_keeps_its_id() {
        let root = capture([2, 2, 2], world, chest_entity, &[]);
        let nbt = root
            .get_list("blocks")
            .expect("blocks")
            .iter()
            .filter_map(Tag::as_compound)
            .find_map(|row| row.get_compound("nbt"))
            .expect("chest nbt");
        assert_eq!(nbt.get_str("id"), Some("minecraft:chest"));
        assert!(nbt.contains_key("Items"));
        assert!(!nbt.contains_key("x") && !nbt.contains_key("y") && !nbt.contains_key("z"));
    }

    #[test]
    fn capture_writes_entities_with_relative_positions_and_no_uuid() {
        let entity = Compound::new()
            .with("id", "minecraft:pig")
            .with("UUID", vec![1, 2, 3, 4]);
        let entities = [(
            Vec3 {
                x: 0.5,
                y: 1.0,
                z: 1.5,
            },
            BlockPos::new(0, 1, 1),
            entity,
        )];
        let root = capture([2, 2, 2], world, chest_entity, &entities);
        let listed = root.get_list("entities").expect("entities");
        assert_eq!(listed.len(), 1);
        let row = listed[0].as_compound().expect("compound");
        assert_eq!(
            row.get_list("pos")
                .map(|list| list.iter().filter_map(Tag::as_f64).collect::<Vec<_>>()),
            Some(vec![0.5, 1.0, 1.5])
        );
        assert_eq!(row.get_list("blockPos").map(<[Tag]>::len), Some(3));
        let nbt = row.get_compound("nbt").expect("nbt");
        assert_eq!(nbt.get_str("id"), Some("minecraft:pig"));
        assert!(!nbt.contains_key("UUID"));
    }

    #[test]
    fn capture_without_entities_leaves_the_entity_list_empty() {
        let root = capture([2, 2, 2], world, chest_entity, &[]);
        assert_eq!(root.get_list("entities").map(<[Tag]>::len), Some(0));
    }

    #[test]
    fn capture_writes_properties_in_the_palette() {
        let lit = BlockKind::Furnace
            .state_with(&[("lit", "true"), ("facing", "south")])
            .expect("state");
        let root = capture([1, 1, 1], |_| lit, |_| None, &[]);
        let entry = root
            .get_list("palette")
            .and_then(|list| list.first())
            .and_then(Tag::as_compound)
            .expect("entry");
        let properties = entry.get_compound("Properties").expect("properties");
        assert_eq!(properties.get_str("lit"), Some("true"));
        assert_eq!(properties.get_str("facing"), Some("south"));
    }
}
