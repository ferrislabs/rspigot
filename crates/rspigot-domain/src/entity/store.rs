use std::mem;

use rustc_hash::FxHashMap;
use uuid::Uuid;

use super::{Aabb, Entity};
use crate::{ChunkPos, EntityId};

const INDEX_MARGIN: f64 = 8.0;
const COMPACT_MIN_VACANT: usize = 32;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("an entity with uuid {0} already exists")]
pub struct DuplicateUuid(pub Uuid);

#[derive(Debug)]
#[allow(clippy::large_enum_variant)]
enum Slot {
    Live(Entity),
    Borrowed,
    Vacant,
}

#[derive(Debug, Default)]
pub struct Entities {
    slots: Vec<Slot>,
    slot_ids: Vec<EntityId>,
    slot_of: FxHashMap<EntityId, u32>,
    vacant: usize,
    borrowed: usize,
    by_uuid: FxHashMap<Uuid, EntityId>,
    by_chunk: FxHashMap<ChunkPos, Vec<EntityId>>,
    chunk_of: FxHashMap<EntityId, ChunkPos>,
}

impl Entities {
    pub fn insert(&mut self, entity: Entity) -> Result<EntityId, Box<(DuplicateUuid, Entity)>> {
        let uuid = entity.base.uuid;
        if self.by_uuid.contains_key(&uuid) {
            return Err(Box::new((DuplicateUuid(uuid), entity)));
        }
        let id = entity.base.id;
        if self.slot_of.contains_key(&id) {
            self.remove(id);
        }
        let chunk = entity.base.chunk();
        self.by_uuid.insert(uuid, id);
        self.by_chunk.entry(chunk).or_default().push(id);
        self.chunk_of.insert(id, chunk);
        self.place(id, entity);
        Ok(id)
    }

    fn place(&mut self, id: EntityId, entity: Entity) {
        if self.slot_ids.last().is_none_or(|last| id > *last) {
            self.slot_of.insert(id, self.slots.len() as u32);
            self.slots.push(Slot::Live(entity));
            self.slot_ids.push(id);
            return;
        }
        match self.slot_ids.binary_search(&id) {
            Ok(at) => {
                self.slots[at] = Slot::Live(entity);
                self.vacant -= 1;
                self.slot_of.insert(id, at as u32);
            }
            Err(at) => {
                self.slots.insert(at, Slot::Live(entity));
                self.slot_ids.insert(at, id);
                for (offset, (slot, shifted)) in self.slots[at..]
                    .iter()
                    .zip(&self.slot_ids[at..])
                    .enumerate()
                {
                    if !matches!(slot, Slot::Vacant) {
                        self.slot_of.insert(*shifted, (at + offset) as u32);
                    }
                }
            }
        }
    }

    pub fn remove(&mut self, id: EntityId) -> Option<Entity> {
        let at = *self.slot_of.get(&id)? as usize;
        if matches!(self.slots[at], Slot::Borrowed) {
            debug_assert!(false, "entity {} is borrowed", id.0);
            return None;
        }
        let Slot::Live(entity) = mem::replace(&mut self.slots[at], Slot::Vacant) else {
            return None;
        };
        self.slot_of.remove(&id);
        self.vacant += 1;
        self.by_uuid.remove(&entity.base.uuid);
        if let Some(chunk) = self.chunk_of.remove(&id) {
            self.unindex(chunk, id);
        }
        self.compact_if_sparse();
        Some(entity)
    }

    fn compact_if_sparse(&mut self) {
        if self.borrowed != 0
            || self.vacant <= COMPACT_MIN_VACANT
            || self.vacant * 2 <= self.slots.len()
        {
            return;
        }
        let live = self.slots.len() - self.vacant;
        let slots = mem::replace(&mut self.slots, Vec::with_capacity(live));
        let ids = mem::replace(&mut self.slot_ids, Vec::with_capacity(live));
        for (slot, id) in slots.into_iter().zip(ids) {
            if !matches!(slot, Slot::Vacant) {
                self.slot_of.insert(id, self.slots.len() as u32);
                self.slots.push(slot);
                self.slot_ids.push(id);
            }
        }
        self.vacant = 0;
    }

    fn unindex(&mut self, chunk: ChunkPos, id: EntityId) {
        if let Some(ids) = self.by_chunk.get_mut(&chunk) {
            ids.retain(|candidate| *candidate != id);
            if ids.is_empty() {
                self.by_chunk.remove(&chunk);
            }
        }
    }

    pub fn reindex(&mut self, id: EntityId) -> Option<(ChunkPos, ChunkPos)> {
        let current = self.get(id)?.base.chunk();
        let previous = *self.chunk_of.get(&id)?;
        if previous == current {
            return None;
        }
        self.unindex(previous, id);
        self.by_chunk.entry(current).or_default().push(id);
        self.chunk_of.insert(id, current);
        Some((previous, current))
    }

    pub fn borrow(&mut self, id: EntityId) -> Option<Entity> {
        let at = *self.slot_of.get(&id)? as usize;
        let slot = &mut self.slots[at];
        match mem::replace(slot, Slot::Borrowed) {
            Slot::Live(entity) => {
                self.borrowed += 1;
                Some(entity)
            }
            other => {
                *slot = other;
                None
            }
        }
    }

    pub fn restore(&mut self, entity: Entity) {
        let id = entity.base.id;
        let at = self.slot_of.get(&id).map(|at| *at as usize);
        match at {
            Some(at) if matches!(self.slots[at], Slot::Borrowed) => {
                self.slots[at] = Slot::Live(entity);
                self.borrowed -= 1;
            }
            _ => {
                debug_assert!(false, "entity {} was not borrowed", id.0);
                let _ = self.insert(entity);
            }
        }
    }

    pub fn get(&self, id: EntityId) -> Option<&Entity> {
        let at = *self.slot_of.get(&id)? as usize;
        match &self.slots[at] {
            Slot::Live(entity) => Some(entity),
            Slot::Borrowed => {
                debug_assert!(false, "entity {} is borrowed", id.0);
                None
            }
            Slot::Vacant => None,
        }
    }

    pub fn get_mut(&mut self, id: EntityId) -> Option<&mut Entity> {
        let at = *self.slot_of.get(&id)? as usize;
        match &mut self.slots[at] {
            Slot::Live(entity) => Some(entity),
            Slot::Borrowed => {
                debug_assert!(false, "entity {} is borrowed", id.0);
                None
            }
            Slot::Vacant => None,
        }
    }

    fn live(&self, id: EntityId) -> Option<&Entity> {
        let at = *self.slot_of.get(&id)? as usize;
        match &self.slots[at] {
            Slot::Live(entity) => Some(entity),
            Slot::Borrowed | Slot::Vacant => None,
        }
    }

    pub fn by_uuid(&self, uuid: Uuid) -> Option<EntityId> {
        self.by_uuid.get(&uuid).copied()
    }

    pub fn in_chunk(&self, chunk: ChunkPos) -> &[EntityId] {
        self.by_chunk.get(&chunk).map_or(&[], Vec::as_slice)
    }

    pub fn touching(&self, area: Aabb) -> impl Iterator<Item = &Entity> {
        let wide = area.inflate(INDEX_MARGIN);
        let (x0, x1) = (
            (wide.min_x.floor() as i32) >> 4,
            (wide.max_x.floor() as i32) >> 4,
        );
        let (z0, z1) = (
            (wide.min_z.floor() as i32) >> 4,
            (wide.max_z.floor() as i32) >> 4,
        );
        (x0..=x1)
            .flat_map(move |x| (z0..=z1).map(move |z| ChunkPos::new(x, z)))
            .flat_map(|chunk| self.in_chunk(chunk))
            .filter_map(|id| self.live(*id))
            .filter(move |entity| entity.base.bounding_box().intersects(&area))
    }

    pub fn chunks(&self) -> impl Iterator<Item = ChunkPos> + '_ {
        self.by_chunk.keys().copied()
    }

    pub fn ids(&self) -> Vec<EntityId> {
        let mut ids = Vec::with_capacity(self.slot_of.len());
        self.ids_into(&mut ids);
        ids
    }

    pub fn ids_into(&self, out: &mut Vec<EntityId>) {
        out.clear();
        out.extend(
            self.slots
                .iter()
                .zip(&self.slot_ids)
                .filter(|(slot, _)| !matches!(slot, Slot::Vacant))
                .map(|(_, id)| *id),
        );
    }

    pub fn iter(&self) -> impl Iterator<Item = &Entity> {
        self.slots.iter().filter_map(|slot| match slot {
            Slot::Live(entity) => Some(entity),
            Slot::Borrowed | Slot::Vacant => None,
        })
    }

    pub fn len(&self) -> usize {
        self.slot_of.len()
    }

    pub fn is_empty(&self) -> bool {
        self.slot_of.is_empty()
    }

    pub fn count_where(&self, predicate: impl Fn(&Entity) -> bool) -> usize {
        self.iter().filter(|e| predicate(e)).count()
    }

    #[cfg(test)]
    fn slot_count(&self) -> usize {
        self.slots.len()
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use proptest::prelude::*;
    use rspigot_entities::EntityKind;

    use super::*;
    use crate::Vec3;
    use crate::entity::{EntityBase, EntityState};

    fn marker(id: i32, uuid: u128, x: f64) -> Entity {
        let mut base = EntityBase::new(EntityId(id), Uuid::from_u128(uuid), EntityKind::Marker);
        base.position = Vec3::new(x, 0.0, 0.0);
        Entity::new(base, EntityState::Inert(rspigot_nbt::Compound::new()))
    }

    #[test]
    fn chunk_index_follows_moves_and_uuids_stay_unique() {
        let mut store = Entities::default();
        store.insert(marker(1, 1, 1.0)).ok();
        assert!(store.insert(marker(2, 1, 1.0)).is_err());
        assert_eq!(store.in_chunk(ChunkPos::new(0, 0)), &[EntityId(1)]);
        if let Some(entity) = store.get_mut(EntityId(1)) {
            entity.base.position.x = 17.0;
        }
        assert_eq!(
            store.reindex(EntityId(1)),
            Some((ChunkPos::new(0, 0), ChunkPos::new(1, 0)))
        );
        assert!(store.in_chunk(ChunkPos::new(0, 0)).is_empty());
        assert_eq!(store.in_chunk(ChunkPos::new(1, 0)), &[EntityId(1)]);
        assert!(store.remove(EntityId(1)).is_some());
        assert!(store.by_uuid(Uuid::from_u128(1)).is_none());
        assert!(store.is_empty());
    }
    #[test]
    fn touching_finds_the_entities_of_an_area_across_chunk_borders_only() {
        let mut store = Entities::default();
        for (id, x) in [(1, 15.9), (2, 16.1), (3, 40.0), (4, -0.2)] {
            store.insert(marker(id, id as u128, x)).ok();
        }
        let area = Aabb::new(15.5, -1.0, -1.0, 16.5, 1.0, 1.0);
        let mut found: Vec<EntityId> = store.touching(area).map(|e| e.base.id).collect();
        found.sort_unstable();
        assert_eq!(found, vec![EntityId(1), EntityId(2)]);
        let everywhere: Vec<EntityId> = store
            .iter()
            .filter(|e| e.base.bounding_box().intersects(&area))
            .map(|e| e.base.id)
            .collect();
        assert_eq!(found, everywhere);
    }

    #[derive(Default)]
    struct OldEntities {
        by_id: BTreeMap<EntityId, Entity>,
        by_uuid: FxHashMap<Uuid, EntityId>,
        by_chunk: FxHashMap<ChunkPos, Vec<EntityId>>,
        chunk_of: FxHashMap<EntityId, ChunkPos>,
    }

    impl OldEntities {
        fn insert(&mut self, entity: Entity) -> bool {
            let uuid = entity.base.uuid;
            if self.by_uuid.contains_key(&uuid) {
                return false;
            }
            let id = entity.base.id;
            let chunk = entity.base.chunk();
            self.by_uuid.insert(uuid, id);
            self.by_chunk.entry(chunk).or_default().push(id);
            self.chunk_of.insert(id, chunk);
            self.by_id.insert(id, entity);
            true
        }

        fn unindex(&mut self, chunk: ChunkPos, id: EntityId) {
            if let Some(ids) = self.by_chunk.get_mut(&chunk) {
                ids.retain(|candidate| *candidate != id);
                if ids.is_empty() {
                    self.by_chunk.remove(&chunk);
                }
            }
        }

        fn remove(&mut self, id: EntityId) -> Option<Entity> {
            let entity = self.by_id.remove(&id)?;
            self.by_uuid.remove(&entity.base.uuid);
            if let Some(chunk) = self.chunk_of.remove(&id) {
                self.unindex(chunk, id);
            }
            Some(entity)
        }

        fn reindex(&mut self, id: EntityId) -> Option<(ChunkPos, ChunkPos)> {
            let current = self.by_id.get(&id)?.base.chunk();
            let previous = *self.chunk_of.get(&id)?;
            if previous == current {
                return None;
            }
            self.unindex(previous, id);
            self.by_chunk.entry(current).or_default().push(id);
            self.chunk_of.insert(id, current);
            Some((previous, current))
        }
    }

    #[derive(Debug, Clone)]
    enum Op {
        Insert(i32, u128, f64),
        Remove(i32),
        Move(i32, f64),
        BorrowRestore(i32, f64),
    }

    fn op_strategy() -> impl Strategy<Value = Op> {
        let id = 0..60i32;
        let x = -20.0..80.0f64;
        prop_oneof![
            (id.clone(), 0..60u128, x.clone()).prop_map(|(i, u, x)| Op::Insert(i, u, x)),
            id.clone().prop_map(Op::Remove),
            (id.clone(), x.clone()).prop_map(|(i, x)| Op::Move(i, x)),
            (id, x).prop_map(|(i, x)| Op::BorrowRestore(i, x)),
        ]
    }

    fn assert_same(new: &Entities, old: &OldEntities) {
        assert_eq!(new.len(), old.by_id.len());
        assert_eq!(new.ids(), old.by_id.keys().copied().collect::<Vec<_>>());
        let new_order: Vec<(EntityId, f64)> =
            new.iter().map(|e| (e.base.id, e.base.position.x)).collect();
        let old_order: Vec<(EntityId, f64)> = old
            .by_id
            .values()
            .map(|e| (e.base.id, e.base.position.x))
            .collect();
        assert_eq!(new_order, old_order);
        for id in 0..60 {
            let id = EntityId(id);
            assert_eq!(
                new.get(id).map(|e| e.base.position.x),
                old.by_id.get(&id).map(|e| e.base.position.x)
            );
            assert_eq!(
                new.by_uuid(Uuid::from_u128(id.0 as u128)),
                old.by_uuid.get(&Uuid::from_u128(id.0 as u128)).copied()
            );
        }
        for cx in -3..6 {
            let chunk = ChunkPos::new(cx, 0);
            assert_eq!(
                new.in_chunk(chunk),
                old.by_chunk.get(&chunk).map_or(&[][..], Vec::as_slice)
            );
        }
    }

    proptest! {
        #[test]
        fn dense_store_matches_the_btreemap_model_after_every_operation(
            ops in proptest::collection::vec(op_strategy(), 0..200)
        ) {
            let mut new = Entities::default();
            let mut old = OldEntities::default();
            for op in ops {
                match op {
                    Op::Insert(id, uuid, x) => {
                        if old.by_id.contains_key(&EntityId(id)) {
                            continue;
                        }
                        let ok = old.insert(marker(id, uuid, x));
                        prop_assert_eq!(new.insert(marker(id, uuid, x)).is_ok(), ok);
                    }
                    Op::Remove(id) => {
                        let a = new.remove(EntityId(id)).map(|e| e.base.id);
                        let b = old.remove(EntityId(id)).map(|e| e.base.id);
                        prop_assert_eq!(a, b);
                    }
                    Op::Move(id, x) => {
                        if let Some(e) = new.get_mut(EntityId(id)) {
                            e.base.position.x = x;
                        }
                        if let Some(e) = old.by_id.get_mut(&EntityId(id)) {
                            e.base.position.x = x;
                        }
                        prop_assert_eq!(new.reindex(EntityId(id)), old.reindex(EntityId(id)));
                    }
                    Op::BorrowRestore(id, x) => {
                        if let Some(mut e) = new.borrow(EntityId(id)) {
                            e.base.position.x = x;
                            new.restore(e);
                        }
                        if let Some(e) = old.by_id.get_mut(&EntityId(id)) {
                            e.base.position.x = x;
                        }
                        prop_assert_eq!(new.reindex(EntityId(id)), old.reindex(EntityId(id)));
                    }
                }
                assert_same(&new, &old);
            }
        }
    }

    fn five_without_two_and_four() -> Entities {
        let mut store = Entities::default();
        for id in 1..=5 {
            store.insert(marker(id, id as u128, 1.0)).ok();
        }
        store.remove(EntityId(2));
        store.remove(EntityId(4));
        store
    }

    #[test]
    fn iteration_is_ordered_by_id_after_a_middle_insert() {
        let mut store = five_without_two_and_four();
        store.remove(EntityId(3));
        store.insert(marker(3, 33, 100.0)).ok();
        store.insert(marker(4, 44, 2.0)).ok();
        let ids: Vec<EntityId> = store.iter().map(|e| e.base.id).collect();
        assert_eq!(
            ids,
            vec![EntityId(1), EntityId(3), EntityId(4), EntityId(5)]
        );
        assert_eq!(store.ids(), ids);
        assert_eq!(store.count_where(|e| e.base.position.x < 50.0), 3);
        assert_eq!(store.count_where(|_| true), 4);
        assert_eq!(store.len(), 4);
        assert_eq!(
            store.get(EntityId(3)).map(|e| e.base.position.x),
            Some(100.0)
        );
    }

    #[test]
    fn insert_below_the_last_id_lands_at_its_sorted_rank() {
        let mut store = Entities::default();
        for id in [10, 20, 30] {
            store.insert(marker(id, id as u128, 1.0)).ok();
        }
        store.insert(marker(15, 15, 1.0)).ok();
        store.insert(marker(5, 5, 1.0)).ok();
        assert_eq!(store.ids(), [5, 10, 15, 20, 30].map(EntityId).to_vec());
        for id in [5, 10, 15, 20, 30] {
            assert_eq!(
                store.get(EntityId(id)).map(|e| e.base.id),
                Some(EntityId(id))
            );
        }
    }

    #[test]
    fn ids_into_reuses_the_buffer_and_lists_live_ids_sorted() {
        let store = five_without_two_and_four();
        let mut buf: Vec<EntityId> = Vec::with_capacity(16);
        buf.extend([EntityId(99), EntityId(98)]);
        let (ptr, cap) = (buf.as_ptr(), buf.capacity());
        store.ids_into(&mut buf);
        assert_eq!(buf, vec![EntityId(1), EntityId(3), EntityId(5)]);
        assert_eq!(buf.as_ptr(), ptr);
        assert_eq!(buf.capacity(), cap);
    }

    fn borrowed_store() -> (Entities, Entity) {
        let mut store = Entities::default();
        for id in 1..=3 {
            store.insert(marker(id, id as u128, 1.0)).ok();
        }
        let entity = store.borrow(EntityId(2)).unwrap();
        (store, entity)
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic]
    fn get_of_a_borrowed_entity_panics_in_debug() {
        let (store, _entity) = borrowed_store();
        store.get(EntityId(2));
    }

    #[test]
    #[cfg(not(debug_assertions))]
    fn get_of_a_borrowed_entity_is_none_in_release() {
        let (mut store, _entity) = borrowed_store();
        assert!(store.get(EntityId(2)).is_none());
        assert!(store.get_mut(EntityId(2)).is_none());
    }

    #[test]
    fn borrowed_entity_is_skipped_by_scans_but_counted_by_len() {
        let (mut store, _entity) = borrowed_store();
        let seen: Vec<EntityId> = store.iter().map(|e| e.base.id).collect();
        assert_eq!(seen, vec![EntityId(1), EntityId(3)]);
        assert_eq!(store.count_where(|_| true), 2);
        assert_eq!(store.len(), 3);
        assert_eq!(store.ids(), [1, 2, 3].map(EntityId).to_vec());
        let area = Aabb::new(-5.0, -5.0, -5.0, 5.0, 5.0, 5.0);
        assert_eq!(store.touching(area).count(), 2);
        assert!(store.borrow(EntityId(2)).is_none());
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic]
    fn remove_of_a_borrowed_entity_panics_in_debug() {
        let (mut store, _entity) = borrowed_store();
        store.remove(EntityId(2));
    }

    #[test]
    #[cfg(debug_assertions)]
    #[should_panic]
    fn reindex_of_a_borrowed_entity_panics_in_debug() {
        let (mut store, _entity) = borrowed_store();
        store.reindex(EntityId(2));
    }

    #[test]
    #[cfg(not(debug_assertions))]
    fn remove_and_reindex_of_a_borrowed_entity_are_none_in_release() {
        let (mut store, _entity) = borrowed_store();
        assert!(store.remove(EntityId(2)).is_none());
        assert!(store.reindex(EntityId(2)).is_none());
        assert_eq!(store.len(), 3);
    }

    #[test]
    fn restore_puts_the_modified_entity_back_at_the_same_rank_and_reindex_follows() {
        let (mut store, mut entity) = borrowed_store();
        entity.base.position.x = 33.0;
        entity.base.tick_count = 7;
        store.restore(entity);
        let seen: Vec<(EntityId, i32)> = store
            .iter()
            .map(|e| (e.base.id, e.base.tick_count))
            .collect();
        assert_eq!(
            seen,
            vec![(EntityId(1), 0), (EntityId(2), 7), (EntityId(3), 0)]
        );
        assert_eq!(
            store.get(EntityId(2)).map(|e| e.base.position.x),
            Some(33.0)
        );
        assert_eq!(
            store.reindex(EntityId(2)),
            Some((ChunkPos::new(0, 0), ChunkPos::new(2, 0)))
        );
        assert_eq!(store.in_chunk(ChunkPos::new(2, 0)), &[EntityId(2)]);
        assert_eq!(
            store.in_chunk(ChunkPos::new(0, 0)),
            &[EntityId(1), EntityId(3)]
        );
    }

    #[test]
    fn compaction_bounds_the_slot_count_and_keeps_lookups_correct() {
        let mut store = Entities::default();
        for id in 0..1000 {
            store.insert(marker(id, id as u128, 1.0)).ok();
        }
        for id in 0..990 {
            store.remove(EntityId(id));
        }
        assert_eq!(store.len(), 10);
        assert!(store.slot_count() <= 2 * store.len() + 64);
        for id in 0..1000 {
            let alive = id >= 990;
            assert_eq!(store.get(EntityId(id)).is_some(), alive);
            assert_eq!(store.by_uuid(Uuid::from_u128(id as u128)).is_some(), alive);
        }
        assert_eq!(store.ids(), (990..1000).map(EntityId).collect::<Vec<_>>());
        store.insert(marker(1000, 1000, 1.0)).ok();
        store.insert(marker(995, 5000, 1.0)).err();
        assert_eq!(store.len(), 11);
    }
}
