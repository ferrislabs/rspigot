use rspigot_blocks::BlockKind;
use rspigot_domain::item::ItemStack;
use rspigot_domain::player::PlayerId;
use rspigot_domain::{BlockPos, BlockStateId, Vec3};
use rspigot_entities::SoundSource;
use rspigot_items::ItemKind;
use rspigot_nbt::{Compound, Tag};

use crate::events::Hand;
use crate::ports::ClientLink;
use crate::server::Server;

const LODESTONE_TRACKER: &str = "minecraft:lodestone_tracker";
const LOCK_SOUND: &str = "minecraft:item.lodestone_compass.lock";
const TARGET: &str = "target";
const TRACKED: &str = "tracked";
const DIMENSION: &str = "dimension";
const POS: &str = "pos";

fn locked_tracker(dimension: &str, pos: BlockPos) -> Compound {
    let mut target = Compound::new();
    target.insert(DIMENSION, Tag::String(dimension.to_owned()));
    target.insert(POS, Tag::IntArray(vec![pos.x, pos.y, pos.z]));
    let mut tracker = Compound::new();
    tracker.insert(TARGET, Tag::Compound(target));
    tracker.insert(TRACKED, Tag::Byte(1));
    tracker
}

fn lost_tracker() -> Compound {
    let mut tracker = Compound::new();
    tracker.insert(TRACKED, Tag::Byte(1));
    tracker
}

fn tracked_target(components: &Compound) -> Option<(&str, BlockPos)> {
    let tracker = components.get_compound(LODESTONE_TRACKER)?;
    if !tracker.get_bool(TRACKED).unwrap_or(false) {
        return None;
    }
    let target = tracker.get_compound(TARGET)?;
    let dimension = target.get_str(DIMENSION)?;
    let [x, y, z] = *target.get_int_array(POS)? else {
        return None;
    };
    Some((dimension, BlockPos::new(x, y, z)))
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn use_compass_on_lodestone(
        &mut self,
        id: PlayerId,
        hand: Hand,
        pos: BlockPos,
        clicked: BlockStateId,
    ) -> bool {
        if clicked.kind() != Some(BlockKind::Lodestone) {
            return false;
        }
        let Some(stack) = self.held(id, hand) else {
            return false;
        };
        if stack.item != ItemKind::Compass.id() {
            return false;
        }
        let Some(entity) = self.players.get(&id).map(|player| player.entity_id) else {
            return false;
        };
        self.play_sound(
            None,
            pos.center(),
            LOCK_SOUND,
            SoundSource::Players,
            1.0,
            1.0,
        );
        let tracker = locked_tracker(self.world.dimension.key.as_str(), pos);
        self.count_used(id, &stack);
        if !self.infinite_materials(id) && stack.count.get() == 1 {
            let mut locked = stack;
            locked
                .components
                .insert(LODESTONE_TRACKER, Tag::Compound(tracker));
            self.set_held(id, hand, Some(locked));
        } else {
            let mut copy = ItemStack {
                count: std::num::NonZeroU8::MIN,
                ..stack.clone()
            };
            copy.components
                .insert(LODESTONE_TRACKER, Tag::Compound(tracker));
            self.consume_held(id, hand, 1);
            let mut spare = Some(copy);
            if let Some(player) = self.players.get_mut(&id) {
                player.inventory.add(&mut spare, false);
            }
            if let Some(spare) = spare {
                self.drop_at_location(entity, 1.0, spare, Vec3::ZERO);
            }
        }
        self.player_swing(id, hand, false);
        self.refresh_hands(id);
        true
    }

    pub(crate) fn tick_lodestone_compasses(&mut self, id: PlayerId) {
        let compass = ItemKind::Compass.id();
        let dimension = self.world.dimension.key.as_str();
        let height = self.world.dimension.height;
        let Some(player) = self.players.get(&id) else {
            return;
        };
        let lost: Vec<usize> = player
            .inventory
            .slots()
            .iter()
            .enumerate()
            .filter_map(|(index, slot)| {
                let stack = slot.as_ref().filter(|stack| stack.item == compass)?;
                let (target_dimension, pos) = tracked_target(&stack.components)?;
                if target_dimension != dimension || !self.world.chunks.is_loaded(pos.chunk()) {
                    return None;
                }
                let in_bounds =
                    pos.y >= height.min_y && pos.y < height.min_y + height.height as i32;
                let kept = in_bounds
                    && self
                        .world
                        .chunks
                        .block(pos)
                        .is_some_and(|state| state.kind() == Some(BlockKind::Lodestone));
                (!kept).then_some(index)
            })
            .collect();
        if lost.is_empty() {
            return;
        }
        if let Some(player) = self.players.get_mut(&id) {
            for index in lost {
                if let Some(mut stack) = player.inventory.get(index).cloned() {
                    stack
                        .components
                        .insert(LODESTONE_TRACKER, Tag::Compound(lost_tracker()));
                    player.inventory.set(index, Some(stack));
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn components(tracker: Compound) -> Compound {
        let mut components = Compound::new();
        components.insert(LODESTONE_TRACKER, Tag::Compound(tracker));
        components
    }

    #[test]
    fn the_locked_tracker_reads_back_its_dimension_and_position() {
        let tracker = locked_tracker("minecraft:overworld", BlockPos::new(5, 64, -7));
        let components = components(tracker);
        assert_eq!(
            tracked_target(&components),
            Some(("minecraft:overworld", BlockPos::new(5, 64, -7)))
        );
    }

    #[test]
    fn the_locked_tracker_has_the_vanilla_layout() {
        let tracker = locked_tracker("minecraft:the_nether", BlockPos::new(1, 2, 3));
        assert_eq!(tracker.get_bool(TRACKED), Some(true));
        let target = tracker.get_compound(TARGET).unwrap();
        assert_eq!(target.get_str(DIMENSION), Some("minecraft:the_nether"));
        assert_eq!(target.get_int_array(POS), Some(&[1, 2, 3][..]));
    }

    #[test]
    fn the_lost_tracker_is_tracked_without_a_target() {
        let tracker = lost_tracker();
        assert_eq!(tracker.get_bool(TRACKED), Some(true));
        assert!(tracker.get_compound(TARGET).is_none());
        assert_eq!(tracked_target(&components(tracker)), None);
    }

    #[test]
    fn an_untracked_tracker_has_no_target_to_follow() {
        let mut tracker = locked_tracker("minecraft:overworld", BlockPos::new(0, 0, 0));
        tracker.insert(TRACKED, Tag::Byte(0));
        assert_eq!(tracked_target(&components(tracker)), None);
    }
}
