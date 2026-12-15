use rspigot_entities::EntityKind;
use rspigot_nbt::{Compound, Tag};

use super::aabb::Aabb;
use super::base::EntityBase;
use super::decor::DecorState;
use super::physics::has_tag;
use crate::{BlockPos, BlockStateId, Vec3};

pub const FENCES_TAG: &str = "minecraft:fences";
pub const OFFSET_Y: f64 = 0.375;
pub const CENTER_OFFSET: f64 = 0.5;
pub const ROPE_HOLD_Y: f64 = 0.2;
pub const LEASHABLE_AREA: f64 = 32.0;
pub const LEAD_TIED_SOUND: &str = "minecraft:item.lead.tied";
pub const LEAD_UNTIED_SOUND: &str = "minecraft:item.lead.untied";
pub const PENDING: &str = "rspigot_pending";
pub const TIED_AT: &str = "rspigot_tied_at";
const HOLDER_PARTS: usize = 3;

pub fn is_knot(kind: EntityKind) -> bool {
    kind == EntityKind::LeashKnot
}

pub fn is_fence(state: BlockStateId) -> bool {
    has_tag(state, FENCES_TAG)
}

pub fn position_of(pos: BlockPos) -> Vec3 {
    Vec3::new(
        f64::from(pos.x) + CENTER_OFFSET,
        f64::from(pos.y) + OFFSET_Y,
        f64::from(pos.z) + CENTER_OFFSET,
    )
}

pub fn block_of(base: &EntityBase) -> BlockPos {
    base.position.block()
}

pub fn define(base: &mut EntityBase, pos: BlockPos) -> DecorState {
    let at = position_of(pos);
    base.position = at;
    base.old_position = at;
    DecorState::default()
}

pub fn rope_hold_position(base: &EntityBase) -> Vec3 {
    Vec3::new(
        base.position.x,
        base.position.y + ROPE_HOLD_Y,
        base.position.z,
    )
}

pub fn area_around(center: Vec3) -> Aabb {
    let half = LEASHABLE_AREA / 2.0;
    Aabb::new(
        center.x - half,
        center.y - half,
        center.z - half,
        center.x + half,
        center.y + half,
        center.z + half,
    )
}

pub fn holder_tag(pos: BlockPos) -> Tag {
    Tag::IntArray(vec![pos.x, pos.y, pos.z])
}

pub fn holder_pos(tag: &Tag) -> Option<BlockPos> {
    match tag {
        Tag::IntArray(parts) if parts.len() == HOLDER_PARTS => {
            Some(BlockPos::new(parts[0], parts[1], parts[2]))
        }
        _ => None,
    }
}

pub fn check_due(tick_count: i32, interval: i32) -> bool {
    tick_count > 0 && tick_count % (interval + 1) == 0
}

pub fn pending(extra: &Compound) -> &[i32] {
    extra.get_int_array(PENDING).unwrap_or(&[])
}

pub fn add_pending(extra: &mut Compound, id: i32) {
    let mut ids = pending(extra).to_vec();
    if !ids.contains(&id) {
        ids.push(id);
    }
    extra.insert(PENDING, Tag::IntArray(ids));
}

pub fn take_pending(extra: &mut Compound, id: i32) -> bool {
    let mut ids = pending(extra).to_vec();
    let Some(at) = ids.iter().position(|pending| *pending == id) else {
        return false;
    };
    ids.remove(at);
    if ids.is_empty() {
        extra.remove(PENDING);
    } else {
        extra.insert(PENDING, Tag::IntArray(ids));
    }
    true
}

#[cfg(test)]
mod tests {
    use rspigot_blocks::BlockKind;
    use uuid::Uuid;

    use super::*;
    use crate::EntityId;

    fn knot_base() -> EntityBase {
        EntityBase::new(EntityId(1), Uuid::from_u128(1), EntityKind::LeashKnot)
    }

    #[test]
    fn the_knot_sits_three_eighths_up_the_fence_centre() {
        let mut base = knot_base();
        define(&mut base, BlockPos::new(4, 64, -3));
        assert_eq!(base.position, Vec3::new(4.5, 64.375, -2.5));
        assert_eq!(block_of(&base), BlockPos::new(4, 64, -3));
    }

    #[test]
    fn the_knot_is_three_eighths_wide_and_half_a_block_tall() {
        let mut base = knot_base();
        define(&mut base, BlockPos::new(0, 10, 0));
        let bounds = base.bounding_box();
        assert!((bounds.max_x - bounds.min_x - 0.375).abs() < 1.0e-6);
        assert!((bounds.max_y - bounds.min_y - 0.5).abs() < 1.0e-6);
        assert!((bounds.min_y - 10.375).abs() < 1.0e-9);
    }

    #[test]
    fn the_rope_is_held_two_tenths_above_the_knot() {
        let mut base = knot_base();
        define(&mut base, BlockPos::new(0, 10, 0));
        assert!((rope_hold_position(&base).y - 10.575).abs() < 1.0e-9);
    }

    #[test]
    fn the_holder_tag_is_the_vanilla_block_position_array() {
        let pos = BlockPos::new(-7, 70, 12);
        let tag = holder_tag(pos);
        assert_eq!(tag, Tag::IntArray(vec![-7, 70, 12]));
        assert_eq!(holder_pos(&tag), Some(pos));
        assert_eq!(holder_pos(&Tag::IntArray(vec![1, 2])), None);
    }

    #[test]
    fn only_fences_hold_a_knot() {
        assert!(is_fence(BlockKind::OakFence.default_state()));
        assert!(is_fence(BlockKind::NetherBrickFence.default_state()));
        assert!(!is_fence(BlockKind::OakFenceGate.default_state()));
        assert!(!is_fence(BlockKind::Stone.default_state()));
    }

    #[test]
    fn the_survival_check_runs_every_interval_plus_one_ticks() {
        assert!(!check_due(0, 100));
        assert!(!check_due(100, 100));
        assert!(check_due(101, 100));
        assert!(check_due(202, 100));
    }

    #[test]
    fn the_leashable_area_is_thirty_two_blocks_wide() {
        let area = area_around(Vec3::new(0.5, 64.5, 0.5));
        assert_eq!(area.min_x, -15.5);
        assert_eq!(area.max_x, 16.5);
        assert_eq!(area.max_y - area.min_y, 32.0);
    }

    #[test]
    fn pending_ties_are_listed_once_and_taken_one_by_one() {
        let mut extra = Compound::new();
        add_pending(&mut extra, 5);
        add_pending(&mut extra, 5);
        add_pending(&mut extra, 9);
        assert_eq!(pending(&extra), &[5, 9]);
        assert!(take_pending(&mut extra, 5));
        assert!(!take_pending(&mut extra, 5));
        assert!(take_pending(&mut extra, 9));
        assert!(pending(&extra).is_empty());
        assert!(!extra.contains_key(PENDING));
    }
}
