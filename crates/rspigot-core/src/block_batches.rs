use std::collections::hash_map::Entry;

use rspigot_domain::{BlockPos, BlockStateId, ChunkPos};
use rustc_hash::FxHashMap;

use crate::events::ClientEvent;
use crate::server::Audience;

type SectionKey = (u32, ChunkPos, i32);

fn key_of(
    audience: &Audience,
    event: &ClientEvent,
) -> Option<(ChunkPos, i32, BlockPos, BlockStateId)> {
    match (audience, event) {
        (Audience::ChunkViewers(chunk), ClientEvent::BlockUpdate { pos, state }) => {
            Some((*chunk, pos.y >> 4, *pos, *state))
        }
        _ => None,
    }
}

impl ClientEvent {
    pub fn expanded(self) -> Vec<ClientEvent> {
        match self {
            ClientEvent::SectionBlocks { changes, .. } => changes
                .into_iter()
                .map(|(pos, state)| ClientEvent::BlockUpdate { pos, state })
                .collect(),
            other => vec![other],
        }
    }
}

pub(crate) fn batch_block_updates(outbox: &mut Vec<(Audience, ClientEvent)>) {
    let mut slots: FxHashMap<SectionKey, usize> = FxHashMap::default();
    let mut groups: Vec<(SectionKey, Vec<usize>)> = Vec::new();
    let mut run = 0u32;
    for (index, (audience, event)) in outbox.iter().enumerate() {
        let Some((chunk, section, _, _)) = key_of(audience, event) else {
            run += 1;
            continue;
        };
        let key = (run, chunk, section);
        let slot = *slots.entry(key).or_insert_with(|| {
            groups.push((key, Vec::new()));
            groups.len() - 1
        });
        groups[slot].1.push(index);
    }
    let mut removed: Vec<bool> = Vec::new();
    let mut seen: FxHashMap<BlockPos, usize> = FxHashMap::default();
    for ((_, chunk, section), members) in groups {
        if members.len() < 2 {
            continue;
        }
        seen.clear();
        let mut changes: Vec<(BlockPos, BlockStateId)> = Vec::with_capacity(members.len());
        for index in &members {
            let Some((_, _, pos, state)) = key_of(&outbox[*index].0, &outbox[*index].1) else {
                continue;
            };
            match seen.entry(pos) {
                Entry::Occupied(slot) => changes[*slot.get()].1 = state,
                Entry::Vacant(slot) => {
                    slot.insert(changes.len());
                    changes.push((pos, state));
                }
            }
        }
        if changes.len() < 2 {
            continue;
        }
        outbox[members[0]].1 = ClientEvent::SectionBlocks {
            chunk,
            section,
            changes,
        };
        if removed.is_empty() {
            removed = vec![false; outbox.len()];
        }
        for index in &members[1..] {
            removed[*index] = true;
        }
    }
    if removed.is_empty() {
        return;
    }
    let mut index = 0;
    outbox.retain(|_| {
        let keep = !removed[index];
        index += 1;
        keep
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn update(x: i32, y: i32, z: i32, state: u16) -> (Audience, ClientEvent) {
        let pos = BlockPos::new(x, y, z);
        (
            Audience::ChunkViewers(pos.chunk()),
            ClientEvent::BlockUpdate {
                pos,
                state: BlockStateId(state),
            },
        )
    }

    #[test]
    fn several_changes_in_one_section_become_one_event_at_the_first_position() {
        let mut outbox = vec![
            update(1, 64, 1, 1),
            update(2, 65, 1, 2),
            update(1, 64, 1, 3),
            (Audience::All, ClientEvent::Ping(1)),
        ];
        batch_block_updates(&mut outbox);
        assert_eq!(outbox.len(), 2);
        match &outbox[0].1 {
            ClientEvent::SectionBlocks {
                section, changes, ..
            } => {
                assert_eq!(*section, 4);
                assert_eq!(changes.len(), 2);
                assert_eq!(changes[0].1, BlockStateId(3));
            }
            other => panic!("{other:?}"),
        }
    }

    fn block_entity_update(x: i32, y: i32, z: i32) -> (Audience, ClientEvent) {
        let pos = BlockPos::new(x, y, z);
        (
            Audience::ChunkViewers(pos.chunk()),
            ClientEvent::BlockEntityUpdate {
                pos,
                kind: "minecraft:sign",
                data: rspigot_nbt::Compound::new(),
            },
        )
    }

    #[test]
    fn nothing_is_merged_across_an_event_in_between() {
        let mut outbox = vec![
            update(1, 64, 1, 1),
            update(2, 64, 1, 2),
            block_entity_update(2, 64, 1),
            update(3, 64, 1, 3),
            update(1, 64, 1, 4),
        ];
        batch_block_updates(&mut outbox);
        let kinds: Vec<&str> = outbox
            .iter()
            .map(|(_, event)| match event {
                ClientEvent::SectionBlocks { changes, .. } => {
                    assert_eq!(changes.len(), 2);
                    "section"
                }
                ClientEvent::BlockEntityUpdate { .. } => "entity",
                other => panic!("{other:?}"),
            })
            .collect();
        assert_eq!(kinds, ["section", "entity", "section"]);
    }

    #[test]
    fn a_block_change_its_entity_data_and_another_change_stay_in_order() {
        let mut outbox = vec![
            update(1, 64, 1, 1),
            block_entity_update(1, 64, 1),
            update(2, 64, 1, 2),
        ];
        let before = project(&outbox);
        batch_block_updates(&mut outbox);
        assert_eq!(project(&outbox), before);
    }

    #[test]
    fn a_run_merges_across_chunks_into_one_event_per_section() {
        let mut outbox = vec![
            update(1, 64, 1, 1),
            update(17, 64, 1, 2),
            update(2, 64, 1, 3),
            update(18, 64, 1, 4),
        ];
        batch_block_updates(&mut outbox);
        assert_eq!(outbox.len(), 2);
    }

    #[test]
    fn a_section_update_expands_back_into_block_updates() {
        let mut outbox = vec![update(1, 64, 1, 1), update(2, 65, 1, 2)];
        batch_block_updates(&mut outbox);
        let event = outbox.remove(0).1;
        assert_eq!(event.expanded().len(), 2);
    }

    #[test]
    fn a_lone_change_or_other_sections_stay_single_updates() {
        let mut outbox = vec![update(1, 64, 1, 1), update(1, 80, 1, 2)];
        batch_block_updates(&mut outbox);
        assert!(
            outbox
                .iter()
                .all(|(_, event)| matches!(event, ClientEvent::BlockUpdate { .. }))
        );
    }

    fn batch_block_updates_reference(outbox: &mut Vec<(Audience, ClientEvent)>) {
        let mut groups: Vec<(SectionKey, Vec<usize>)> = Vec::new();
        let mut run = 0u32;
        for (index, (audience, event)) in outbox.iter().enumerate() {
            let Some((chunk, section, _, _)) = key_of(audience, event) else {
                run += 1;
                continue;
            };
            let key = (run, chunk, section);
            match groups.iter_mut().find(|(found, _)| *found == key) {
                Some((_, members)) => members.push(index),
                None => groups.push((key, vec![index])),
            }
        }
        let mut removed = Vec::new();
        for ((_, chunk, section), members) in groups {
            if members.len() < 2 {
                continue;
            }
            let mut changes: Vec<(BlockPos, BlockStateId)> = Vec::new();
            for index in &members {
                let Some((_, _, pos, state)) = key_of(&outbox[*index].0, &outbox[*index].1) else {
                    continue;
                };
                match changes.iter_mut().find(|(known, _)| *known == pos) {
                    Some(entry) => entry.1 = state,
                    None => changes.push((pos, state)),
                }
            }
            if changes.len() < 2 {
                continue;
            }
            outbox[members[0]].1 = ClientEvent::SectionBlocks {
                chunk,
                section,
                changes,
            };
            removed.extend(members[1..].iter().copied());
        }
        if removed.is_empty() {
            return;
        }
        let mut index = 0;
        outbox.retain(|_| {
            let keep = !removed.contains(&index);
            index += 1;
            keep
        });
    }

    fn audience_tag(audience: &Audience) -> Option<ChunkPos> {
        match audience {
            Audience::ChunkViewers(chunk) => Some(*chunk),
            _ => None,
        }
    }

    fn project(outbox: &[(Audience, ClientEvent)]) -> Vec<(Option<ChunkPos>, ClientEvent)> {
        outbox
            .iter()
            .map(|(audience, event)| (audience_tag(audience), event.clone()))
            .collect()
    }

    fn changes_of(event: &ClientEvent) -> &[(BlockPos, BlockStateId)] {
        match event {
            ClientEvent::SectionBlocks { changes, .. } => changes,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn a_full_section_with_duplicates_becomes_one_event_in_first_seen_order() {
        let mut outbox = Vec::new();
        for x in 0..16 {
            for y in 0..16 {
                for z in 0..16 {
                    outbox.push(update(x, 64 + y, z, 1));
                }
            }
        }
        let mut cursor = 0;
        let mut duplicates = 0;
        while duplicates < 200 {
            cursor += 17;
            let index = cursor % 4000;
            let (_, event) = &outbox[index];
            if let ClientEvent::BlockUpdate { pos, .. } = event {
                let pos = *pos;
                outbox.push(update(pos.x, pos.y, pos.z, 7));
                duplicates += 1;
            }
        }
        let last_state = |pos: BlockPos| {
            outbox
                .iter()
                .filter_map(|(_, e)| match e {
                    ClientEvent::BlockUpdate { pos: p, state } if *p == pos => Some(*state),
                    _ => None,
                })
                .next_back()
                .unwrap()
        };
        let first_order: Vec<(BlockPos, BlockStateId)> = {
            let mut seen = Vec::new();
            for (_, e) in &outbox {
                if let ClientEvent::BlockUpdate { pos, .. } = e
                    && !seen.contains(pos)
                {
                    seen.push(*pos);
                }
            }
            seen.into_iter().map(|p| (p, last_state(p))).collect()
        };
        batch_block_updates(&mut outbox);
        assert_eq!(outbox.len(), 1);
        let merged = outbox
            .iter()
            .position(|(_, e)| matches!(e, ClientEvent::SectionBlocks { .. }))
            .unwrap();
        assert_eq!(merged, 0);
        assert_eq!(changes_of(&outbox[merged].1), first_order.as_slice());
        assert_eq!(first_order.len(), 4096);
    }

    #[test]
    fn a_thousand_distinct_sections_each_become_one_event_at_their_first_update() {
        let sections: Vec<(i32, i32, i32)> = (0..1000)
            .map(|i| (i % 10 - 5, (i / 10) % 10 - 5, i / 100))
            .collect();
        let mut outbox = Vec::new();
        for k in 0..3 {
            for (i, (cx, cz, sy)) in sections.iter().enumerate() {
                outbox.push(update(
                    cx * 16 + k,
                    sy * 16 + k,
                    cz * 16 + 1,
                    (i * 3) as u16 + k as u16,
                ));
            }
        }
        batch_block_updates(&mut outbox);
        assert_eq!(outbox.len(), 1000);
        for (i, (cx, cz, sy)) in sections.iter().enumerate() {
            match &outbox[i].1 {
                ClientEvent::SectionBlocks {
                    chunk,
                    section,
                    changes,
                } => {
                    assert_eq!(*chunk, ChunkPos::new(*cx, *cz));
                    assert_eq!(*section, *sy);
                    let expected: Vec<(BlockPos, BlockStateId)> = (0..3)
                        .map(|k| {
                            (
                                BlockPos::new(cx * 16 + k, sy * 16 + k, cz * 16 + 1),
                                BlockStateId((i * 3) as u16 + k as u16),
                            )
                        })
                        .collect();
                    assert_eq!(changes, &expected);
                }
                other => panic!("{other:?}"),
            }
        }
    }

    #[test]
    fn repeated_updates_of_one_position_stay_untouched() {
        let mut outbox = vec![
            update(1, 64, 1, 1),
            update(1, 64, 1, 2),
            update(1, 64, 1, 3),
        ];
        batch_block_updates(&mut outbox);
        assert_eq!(outbox.len(), 3);
        for (i, (_, event)) in outbox.iter().enumerate() {
            assert_eq!(
                event,
                &ClientEvent::BlockUpdate {
                    pos: BlockPos::new(1, 64, 1),
                    state: BlockStateId(i as u16 + 1),
                }
            );
        }
    }

    #[derive(Debug, Clone)]
    enum Entry {
        Viewers {
            chunk: ChunkPos,
            pos: BlockPos,
            state: u16,
        },
        All {
            pos: BlockPos,
            state: u16,
        },
        Ping(i32),
    }

    fn build(entries: &[Entry]) -> Vec<(Audience, ClientEvent)> {
        entries
            .iter()
            .map(|entry| match entry {
                Entry::Viewers { chunk, pos, state } => (
                    Audience::ChunkViewers(*chunk),
                    ClientEvent::BlockUpdate {
                        pos: *pos,
                        state: BlockStateId(*state),
                    },
                ),
                Entry::All { pos, state } => (
                    Audience::All,
                    ClientEvent::BlockUpdate {
                        pos: *pos,
                        state: BlockStateId(*state),
                    },
                ),
                Entry::Ping(n) => (Audience::All, ClientEvent::Ping(*n)),
            })
            .collect()
    }

    fn entries() -> impl proptest::strategy::Strategy<Value = Vec<Entry>> {
        use proptest::prelude::*;
        let pos = (0..3i32, 0..40i32, 0..3i32).prop_map(|(x, y, z)| BlockPos::new(x, y, z));
        let entry = prop_oneof![
            4 => (pos.clone(), 0..50u16).prop_map(|(pos, state)| Entry::Viewers {
                chunk: pos.chunk(),
                pos,
                state,
            }),
            1 => (pos.clone(), 0..50u16, 0..2i32).prop_map(|(pos, state, x)| Entry::Viewers {
                chunk: ChunkPos::new(x, 5),
                pos,
                state,
            }),
            1 => (pos, 0..50u16).prop_map(|(pos, state)| Entry::All { pos, state }),
            1 => (0..100i32).prop_map(Entry::Ping),
        ];
        proptest::collection::vec(entry, 0..400)
    }

    proptest::proptest! {
        #![proptest_config(proptest::prelude::ProptestConfig::with_cases(256))]

        #[test]
        fn batching_matches_the_reference_algorithm(description in entries()) {
            let mut fast = build(&description);
            let mut slow = build(&description);
            batch_block_updates(&mut fast);
            batch_block_updates_reference(&mut slow);
            proptest::prop_assert_eq!(project(&fast), project(&slow));
        }
    }
}
