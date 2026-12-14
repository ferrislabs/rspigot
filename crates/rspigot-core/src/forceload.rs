use std::sync::Arc;

use rspigot_domain::ChunkPos;
use rspigot_nbt::{Compound, Tag};

use crate::chunks::{ChunkJob, Priority};
use crate::ports::ClientLink;
use crate::server::Server;

pub(crate) const FORCED_DATA: &str = "chunk_tickets";
pub(crate) const LEGACY_FORCED_DATA: &str = "chunks";
const LEGACY_KEY: &str = "Forced";
const TICKETS_KEY: &str = "tickets";
const TYPE_KEY: &str = "type";
const LEVEL_KEY: &str = "level";
const TICKS_LEFT_KEY: &str = "ticks_left";
const POSITION_KEY: &str = "chunk_pos";
const FORCED_TYPE: &str = "minecraft:forced";
const FORCED_LEVEL: i32 = 31;

#[cfg(test)]
fn key_of(pos: ChunkPos) -> i64 {
    i64::from(pos.x as u32) | (i64::from(pos.z as u32) << 32)
}

fn pos_of(key: i64) -> ChunkPos {
    ChunkPos::new(key as i32, (key >> 32) as i32)
}

fn is_forced(ticket: &Compound) -> bool {
    matches!(ticket.get_str(TYPE_KEY), Some(FORCED_TYPE | "forced"))
}

fn ticket_position(ticket: &Compound) -> Option<ChunkPos> {
    match ticket.get(POSITION_KEY)? {
        Tag::IntArray(pair) => match pair.as_slice() {
            [x, z] => Some(ChunkPos::new(*x, *z)),
            _ => None,
        },
        Tag::Long(key) => Some(pos_of(*key)),
        _ => None,
    }
}

fn forced_ticket(pos: ChunkPos) -> Tag {
    Tag::Compound(
        Compound::new()
            .with(TYPE_KEY, FORCED_TYPE)
            .with(LEVEL_KEY, FORCED_LEVEL)
            .with(TICKS_LEFT_KEY, 0_i64)
            .with(POSITION_KEY, Tag::IntArray(vec![pos.x, pos.z])),
    )
}

pub(crate) fn forced_positions(data: &Compound) -> Vec<ChunkPos> {
    let legacy = data
        .get_long_array(LEGACY_KEY)
        .unwrap_or_default()
        .iter()
        .map(|key| pos_of(*key));
    let tickets = data
        .get_list(TICKETS_KEY)
        .unwrap_or_default()
        .iter()
        .filter_map(Tag::as_compound)
        .filter(|ticket| is_forced(ticket))
        .filter_map(ticket_position);
    legacy.chain(tickets).collect()
}

pub(crate) fn with_forced(existing: Option<&Compound>, forced: &[ChunkPos]) -> Compound {
    let mut data = existing.cloned().unwrap_or_default();
    data.remove(LEGACY_KEY);
    let mut tickets: Vec<Tag> = existing
        .and_then(|data| data.get_list(TICKETS_KEY))
        .unwrap_or_default()
        .iter()
        .filter(|ticket| !ticket.as_compound().is_some_and(is_forced))
        .cloned()
        .collect();
    tickets.extend(forced.iter().map(|pos| forced_ticket(*pos)));
    data.insert(TICKETS_KEY, Tag::List(tickets));
    data
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn load_forced_chunks(&mut self) {
        let Some(nbt) = self.world.level.forced_chunks.take() else {
            return;
        };
        for pos in forced_positions(&nbt) {
            self.world.chunks.set_forced(pos, true, &self.workers);
        }
        self.world.level.forced_chunks = Some(nbt);
    }

    pub(crate) fn save_forced_chunks(&mut self) {
        let forced = self.world.chunks.forced_chunks();
        self.world.level.forced_chunks = Some(with_forced(
            self.world.level.forced_chunks.as_ref(),
            &forced,
        ));
    }

    pub(crate) fn save_forced_chunks_data(&mut self) {
        self.save_forced_chunks();
        if let Some(data) = &self.world.level.forced_chunks {
            self.workers.submit(
                Priority::BACKGROUND,
                ChunkJob::SaveData {
                    dimension: Arc::clone(&self.world.dimension),
                    name: FORCED_DATA,
                    data: Arc::new(data.clone()),
                },
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chunk_key_packs_x_low_and_z_high_and_round_trips_negatives() {
        for (x, z) in [(0, 0), (1, 2), (-1, -1), (-30_000, 29_999)] {
            let pos = ChunkPos::new(x, z);
            assert_eq!(pos_of(key_of(pos)), pos);
        }
        assert_eq!(key_of(ChunkPos::new(1, 1)), 4_294_967_297);
        assert_eq!(key_of(ChunkPos::new(-1, 0)), 4_294_967_295);
    }

    fn vanilla_ticket(kind: &str, pos: [i32; 2]) -> Tag {
        Tag::Compound(
            Compound::new()
                .with("type", kind)
                .with("level", 31)
                .with("ticks_left", 0_i64)
                .with("chunk_pos", Tag::IntArray(pos.to_vec())),
        )
    }

    #[test]
    fn forced_tickets_are_read_by_their_type_and_int_array_position() {
        let data = Compound::new().with(
            "tickets",
            Tag::List(vec![
                vanilla_ticket("minecraft:forced", [-3, 7]),
                vanilla_ticket("minecraft:portal", [1, 1]),
            ]),
        );
        assert_eq!(forced_positions(&data), vec![ChunkPos::new(-3, 7)]);
    }

    #[test]
    fn the_legacy_forced_array_is_still_read() {
        let data =
            Compound::new().with("Forced", Tag::LongArray(vec![key_of(ChunkPos::new(-2, 5))]));
        assert_eq!(forced_positions(&data), vec![ChunkPos::new(-2, 5)]);
    }

    #[test]
    fn rewriting_keeps_other_tickets_and_drops_the_legacy_array() {
        let existing = Compound::new()
            .with("Forced", Tag::LongArray(vec![1]))
            .with(
                "tickets",
                Tag::List(vec![
                    vanilla_ticket("minecraft:portal", [1, 1]),
                    vanilla_ticket("minecraft:forced", [9, 9]),
                ]),
            );
        let written = with_forced(Some(&existing), &[ChunkPos::new(4, -4)]);
        assert!(!written.contains_key("Forced"));
        let tickets = written.get_list("tickets").expect("tickets");
        assert_eq!(tickets.len(), 2);
        assert_eq!(tickets[0], vanilla_ticket("minecraft:portal", [1, 1]));
        assert_eq!(tickets[1], vanilla_ticket("minecraft:forced", [4, -4]));
    }
}
