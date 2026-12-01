use rspigot_blocks::{BlockKind, Face};

use super::connect::{connection_state, stairs_shape};
use super::support::{boolean, in_tag, is_kind, step, with};
use super::survive::{
    can_survive, chorus_connects, growing_plant_conversion, growing_plant_growth, is_chorus_flower,
    is_chorus_plant, is_deferred, is_dirt_path, is_door, is_door_or_plant, is_farmland,
    is_hanging_moss, is_huge_mushroom, is_multiface_state, is_vine, multiface_faces, vine_faces,
    vine_has_faces,
};
use crate::{BlockPos, BlockStateId};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shaped {
    Same,
    Changed(BlockStateId),
    Destroy,
    Recheck,
}

fn changed(state: BlockStateId, next: BlockStateId) -> Shaped {
    if next == state {
        Shaped::Same
    } else {
        Shaped::Changed(next)
    }
}

const COPIED_FROM_OTHER_HALF: [&str; 4] = ["facing", "open", "hinge", "powered"];

fn half_neighbour(
    state: BlockStateId,
    pos: BlockPos,
    direction: Face,
    block: &impl Fn(BlockPos) -> BlockStateId,
) -> Shaped {
    let lower = state.property("half") == Some("lower");
    let toward_other =
        matches!(direction, Face::Up | Face::Down) && lower == (direction == Face::Up);
    if toward_other {
        let neighbour = block(step(pos, direction));
        if is_door(state) {
            return match state.property("half") {
                Some(half) if is_door(neighbour) && neighbour.property("half") != Some(half) => {
                    changed(state, with(neighbour, "half", half))
                }
                _ => Shaped::Destroy,
            };
        }
        if neighbour.kind() != state.kind() || neighbour.property("half") == state.property("half")
        {
            return Shaped::Destroy;
        }
        let mut next = state;
        for property in COPIED_FROM_OTHER_HALF {
            if let Some(value) = neighbour.property(property) {
                next = with(next, property, value);
            }
        }
        return changed(state, next);
    }
    if lower && direction == Face::Down && !can_survive(state, pos, block) {
        Shaped::Destroy
    } else {
        Shaped::Same
    }
}

fn multiface_shape(
    state: BlockStateId,
    pos: BlockPos,
    direction: Face,
    block: &impl Fn(BlockPos) -> BlockStateId,
) -> Shaped {
    let held = multiface_faces(state).contains(&direction);
    if !held || super::support::sturdy(block(step(pos, direction)), direction.opposite()) {
        return Shaped::Same;
    }
    let next = with(state, direction.name(), boolean(false));
    if multiface_faces(next).is_empty() {
        Shaped::Destroy
    } else {
        Shaped::Changed(next)
    }
}

pub fn update_shape(
    state: BlockStateId,
    pos: BlockPos,
    direction: Face,
    block: &impl Fn(BlockPos) -> BlockStateId,
) -> Shaped {
    if is_door_or_plant(state) {
        return half_neighbour(state, pos, direction, block);
    }
    if let Some(growth) = growing_plant_growth(state) {
        if direction == growth.opposite() && !can_survive(state, pos, block) {
            return Shaped::Recheck;
        }
        return growing_plant_conversion(state, pos, direction, block)
            .map_or(Shaped::Same, |next| changed(state, next));
    }
    if is_chorus_flower(state) {
        return if direction != Face::Up && !can_survive(state, pos, block) {
            Shaped::Recheck
        } else {
            Shaped::Same
        };
    }
    if is_chorus_plant(state) {
        if !can_survive(state, pos, block) {
            return Shaped::Recheck;
        }
        let linked = chorus_connects(pos, direction, block);
        return changed(state, with(state, direction.name(), boolean(linked)));
    }
    if is_hanging_moss(state) {
        if !can_survive(state, pos, block) {
            return Shaped::Recheck;
        }
        if direction == Face::Down {
            let tip = !is_kind(block(step(pos, Face::Down)), BlockKind::PaleHangingMoss);
            return changed(state, with(state, "tip", boolean(tip)));
        }
        return Shaped::Same;
    }
    if is_dirt_path(state) {
        return if direction == Face::Up && !can_survive(state, pos, block) {
            Shaped::Recheck
        } else {
            Shaped::Same
        };
    }
    if is_huge_mushroom(state) {
        let joined = block(step(pos, direction)).kind() == state.kind();
        return if joined && state.property(direction.name()).is_some() {
            changed(state, with(state, direction.name(), boolean(false)))
        } else {
            Shaped::Same
        };
    }
    if is_multiface_state(state) {
        return multiface_shape(state, pos, direction, block);
    }
    if is_vine(state) {
        if direction == Face::Down {
            return Shaped::Same;
        }
        let next = vine_faces(pos, state, block);
        return if vine_has_faces(next) {
            changed(state, next)
        } else {
            Shaped::Destroy
        };
    }
    if is_farmland(state) {
        return if direction == Face::Up && !can_survive(state, pos, block) {
            Shaped::Changed(BlockKind::Dirt.default_state())
        } else {
            Shaped::Same
        };
    }
    if let Some(next) = connection_state(state, pos, Some(direction), block) {
        return changed(state, next);
    }
    if in_tag(state, "minecraft:stairs") && direction.is_horizontal() {
        let next = with(state, "shape", stairs_shape(state, pos, block));
        return changed(state, next);
    }
    if can_survive(state, pos, block) {
        Shaped::Same
    } else if is_deferred(state) {
        Shaped::Recheck
    } else {
        Shaped::Destroy
    }
}
