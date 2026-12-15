use rspigot_blocks::{BlockKind, Face};
use rspigot_domain::chunk::BlockEntity;
use rspigot_domain::game_event::GameEvent;
use rspigot_domain::item::{HOTBAR_START, ItemStack};
use rspigot_domain::player::{GameMode, PlayerId};
use rspigot_domain::shelf::{SLOTS, hit_slot};
use rspigot_domain::{BlockPos, BlockStateId, Identifier};
use rspigot_entities::SoundSource;
use rspigot_nbt::{Compound, Tag};

use crate::containers::write_items;
use crate::events::{ClientEvent, Direction};
use crate::game_events::GameEventContext;
use crate::plugins::steps::UseOnStep;
use crate::ports::ClientLink;
use crate::server::{Audience, Server};

const ENTITY: &str = "shelf";
const PLACE_SOUND: &str = "minecraft:block.shelf.place_item";
const ITEMS: &str = "Items";
const ALIGN_ITEMS_TO_BOTTOM: &str = "align_items_to_bottom";
const SWAP_SOUND: &str = "minecraft:block.shelf.single_swap";
const TAKE_SOUND: &str = "minecraft:block.shelf.take_item";
const MULTI_SWAP_SOUND: &str = "minecraft:block.shelf.multi_swap";
const ACTIVATE_SOUND: &str = "minecraft:block.shelf.activate";
const DEACTIVATE_SOUND: &str = "minecraft:block.shelf.deactivate";
const POWERED: &str = "powered";
const SIDE_CHAIN: &str = "side_chain";
const FACING: &str = "facing";
const MAX_CHAIN_LENGTH: usize = 3;
const HOTBAR_SLOTS: isize = 9;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ChainPart {
    Unconnected,
    Right,
    Center,
    Left,
}

impl ChainPart {
    pub(crate) fn parse(name: &str) -> Option<Self> {
        match name {
            "unconnected" => Some(Self::Unconnected),
            "right" => Some(Self::Right),
            "center" => Some(Self::Center),
            "left" => Some(Self::Left),
            _ => None,
        }
    }

    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::Unconnected => "unconnected",
            Self::Right => "right",
            Self::Center => "center",
            Self::Left => "left",
        }
    }

    pub(crate) const fn is_connected(self) -> bool {
        !matches!(self, Self::Unconnected)
    }

    pub(crate) const fn is_chain_end(self) -> bool {
        !matches!(self, Self::Center)
    }

    pub(crate) fn is_connection_towards(self, other: Self) -> bool {
        self == Self::Center || self == other
    }

    pub(crate) const fn when_connected_to_the_right(self) -> Self {
        match self {
            Self::Unconnected | Self::Left => Self::Left,
            Self::Right | Self::Center => Self::Center,
        }
    }

    pub(crate) const fn when_connected_to_the_left(self) -> Self {
        match self {
            Self::Unconnected | Self::Right => Self::Right,
            Self::Center | Self::Left => Self::Center,
        }
    }

    pub(crate) const fn when_disconnected_from_the_right(self) -> Self {
        match self {
            Self::Unconnected | Self::Left => Self::Unconnected,
            Self::Right | Self::Center => Self::Right,
        }
    }

    pub(crate) const fn when_disconnected_from_the_left(self) -> Self {
        match self {
            Self::Unconnected | Self::Right => Self::Unconnected,
            Self::Center | Self::Left => Self::Left,
        }
    }
}

pub(crate) const fn can_connect(count: usize, total: usize) -> bool {
    count > 0 && total + count <= MAX_CHAIN_LENGTH
}

const fn clockwise(face: Face) -> Face {
    match face {
        Face::North => Face::East,
        Face::East => Face::South,
        Face::South => Face::West,
        Face::West => Face::North,
        other => other,
    }
}

const fn counter_clockwise(face: Face) -> Face {
    match face {
        Face::North => Face::West,
        Face::West => Face::South,
        Face::South => Face::East,
        Face::East => Face::North,
        other => other,
    }
}

fn facing_of(state: BlockStateId) -> Option<Face> {
    match state.property(FACING)? {
        "north" => Some(Face::North),
        "south" => Some(Face::South),
        "west" => Some(Face::West),
        "east" => Some(Face::East),
        _ => None,
    }
}

fn is_powered(state: BlockStateId) -> bool {
    state.property(POWERED) == Some("true")
}

fn is_connectable(state: BlockStateId) -> bool {
    is_shelf(state) && is_powered(state)
}

fn part_of(state: BlockStateId) -> ChainPart {
    state
        .property(SIDE_CHAIN)
        .and_then(ChainPart::parse)
        .unwrap_or(ChainPart::Unconnected)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Neighbor {
    pos: BlockPos,
    part: Option<ChainPart>,
}

impl Neighbor {
    const fn is_connectable(self) -> bool {
        self.part.is_some()
    }

    fn is_unconnectable_or_chain_end(self) -> bool {
        self.part.is_none_or(ChainPart::is_chain_end)
    }

    fn connects_towards(self, towards: ChainPart) -> bool {
        self.part
            .is_some_and(|part| part.is_connection_towards(towards))
    }
}

fn is_being_updated_by_neighbor(state: BlockStateId, old: BlockStateId) -> bool {
    part_of(state).is_connected() || (is_connectable(old) && part_of(old).is_connected())
}

fn hotbar_slot(connected: usize, index: usize, slot: usize) -> Option<usize> {
    let wanted = HOTBAR_SLOTS - ((connected - index) * SLOTS) as isize + slot as isize;
    usize::try_from(wanted)
        .ok()
        .filter(|hotbar| (*hotbar as isize) < HOTBAR_SLOTS)
}

pub(crate) const fn is_shelf_kind(kind: BlockKind) -> bool {
    matches!(
        kind,
        BlockKind::AcaciaShelf
            | BlockKind::BambooShelf
            | BlockKind::BirchShelf
            | BlockKind::CherryShelf
            | BlockKind::CrimsonShelf
            | BlockKind::DarkOakShelf
            | BlockKind::JungleShelf
            | BlockKind::MangroveShelf
            | BlockKind::OakShelf
            | BlockKind::PaleOakShelf
            | BlockKind::PoplarShelf
            | BlockKind::SpruceShelf
            | BlockKind::WarpedShelf
    )
}

pub(crate) fn is_shelf(state: BlockStateId) -> bool {
    state.kind().is_some_and(is_shelf_kind)
}

const fn face_name(face: Direction) -> &'static str {
    match face {
        Direction::Down => "down",
        Direction::Up => "up",
        Direction::North => "north",
        Direction::South => "south",
        Direction::West => "west",
        Direction::East => "east",
    }
}

fn shelf_update_tag(data: &Compound) -> Compound {
    let items = data
        .get(ITEMS)
        .cloned()
        .unwrap_or_else(|| Tag::List(Vec::new()));
    let align = data
        .get(ALIGN_ITEMS_TO_BOTTOM)
        .cloned()
        .unwrap_or(Tag::Byte(0));
    Compound::new()
        .with(ITEMS, items)
        .with(ALIGN_ITEMS_TO_BOTTOM, align)
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn ensure_shelf_entity(&mut self, pos: BlockPos, state: BlockStateId) {
        if !is_shelf(state) {
            return;
        }
        let Some(chunk) = self.world.chunks.chunk_mut(pos.chunk()) else {
            return;
        };
        if chunk.block_entity(pos).is_none() {
            let mut data = Compound::new();
            write_items(&mut data, &[]);
            chunk.set_block_entity(BlockEntity {
                pos,
                kind: Identifier::minecraft(ENTITY),
                data,
            });
        }
    }

    fn shelf_items(&self, pos: BlockPos) -> Vec<Option<ItemStack>> {
        self.half_items(pos, SLOTS)
    }

    fn store_shelf(&mut self, pos: BlockPos, items: &[Option<ItemStack>]) {
        let Some(chunk) = self.world.chunks.chunk_mut(pos.chunk()) else {
            return;
        };
        let mut data = chunk
            .block_entity(pos)
            .map_or_else(Compound::new, |entity| entity.data.clone());
        write_items(&mut data, items);
        let tag = shelf_update_tag(&data);
        chunk.set_block_entity(BlockEntity {
            pos,
            kind: Identifier::minecraft(ENTITY),
            data,
        });
        self.push(
            Audience::ChunkViewers(pos.chunk()),
            ClientEvent::BlockEntityUpdate {
                pos,
                kind: ENTITY,
                data: tag,
            },
        );
        self.update_neighbour_for_output_signal(pos);
    }

    pub(crate) fn shelf_items_lost_by(
        &self,
        pos: BlockPos,
        old: BlockStateId,
        new: BlockStateId,
    ) -> Vec<ItemStack> {
        if !is_shelf(old) || old.kind() == new.kind() {
            return Vec::new();
        }
        self.shelf_items(pos).into_iter().flatten().collect()
    }

    pub(crate) fn use_shelf(&mut self, step: &UseOnStep) -> bool {
        let (id, hand, pos, clicked) = (step.player, step.hand, step.pos, step.clicked);
        let (face, cursor, sequence) = (step.face, step.cursor, step.sequence);
        if !is_shelf(clicked) {
            return false;
        }
        let Some(facing) = clicked.property(FACING) else {
            return false;
        };
        let Some(slot) = hit_slot(facing, face_name(face), cursor.x, cursor.z) else {
            return false;
        };
        let allowed = self.players.get(&id).is_some_and(|player| {
            matches!(player.game_mode, GameMode::Survival | GameMode::Creative)
        });
        if !allowed {
            return false;
        }
        if is_powered(clicked) {
            return self.use_powered_shelf(id, hand, pos, sequence);
        }
        let mut items = self.shelf_items(pos);
        let held = self.held(id, hand);
        if held.is_none() && items[slot].is_none() {
            return false;
        }
        let swapped = items[slot].is_some();
        let taken = std::mem::replace(&mut items[slot], held.clone());
        let kept = if !swapped && self.infinite_materials(id) {
            held.clone()
        } else {
            taken
        };
        self.set_held(id, hand, kept);
        self.store_shelf(pos, &items);
        let sound = match (swapped, held.is_none()) {
            (false, _) => PLACE_SOUND,
            (true, true) => TAKE_SOUND,
            (true, false) => SWAP_SOUND,
        };
        self.play_sound(None, pos.center(), sound, SoundSource::Blocks, 1.0, 1.0);
        self.block_game_event(
            GameEvent::ItemInteractFinish,
            pos,
            GameEventContext::block(clicked),
        );
        self.player_swing(id, hand, false);
        self.refresh_hands(id);
        self.ack_block(id, sequence);
        true
    }

    fn use_powered_shelf(
        &mut self,
        id: PlayerId,
        hand: crate::events::Hand,
        pos: BlockPos,
        sequence: i32,
    ) -> bool {
        let connected = self.shelves_connected_to(pos);
        let mut swapped = false;
        let count = connected.len();
        for (index, at) in connected.iter().enumerate() {
            let has_entity = self
                .world
                .chunks
                .get(at.chunk())
                .is_some_and(|chunk| chunk.block_entity(*at).is_some());
            if !has_entity {
                continue;
            }
            let mut items = self.shelf_items(*at);
            if let Some(player) = self.players.get_mut(&id) {
                for (slot, shelf_slot) in items.iter_mut().enumerate() {
                    let Some(hotbar) = hotbar_slot(count, index, slot) else {
                        continue;
                    };
                    let from_hotbar = player.inventory.get(HOTBAR_START + hotbar).cloned();
                    player.inventory.set(HOTBAR_START + hotbar, None);
                    let from_shelf = std::mem::replace(shelf_slot, from_hotbar.clone());
                    if from_hotbar.is_some() || from_shelf.is_some() {
                        player.inventory.set(HOTBAR_START + hotbar, from_shelf);
                        swapped = true;
                    }
                }
            }
            self.store_shelf(*at, &items);
            let state = self.block_or_air(*at);
            self.block_game_event(
                GameEvent::EntityInteract,
                *at,
                GameEventContext::block(state),
            );
        }
        if swapped {
            self.play_sound(
                None,
                pos.center(),
                MULTI_SWAP_SOUND,
                SoundSource::Blocks,
                1.0,
                1.0,
            );
            self.player_swing(id, hand, false);
            self.refresh_hands(id);
        }
        self.ack_block(id, sequence);
        true
    }

    fn chain_neighbor(
        &self,
        center: BlockPos,
        facing: Face,
        left: bool,
        distance: i32,
    ) -> Neighbor {
        let toward = if left {
            clockwise(facing)
        } else {
            counter_clockwise(facing)
        };
        let (dx, dy, dz) = toward.offset();
        let pos = center.offset(dx * distance, dy * distance, dz * distance);
        let state = self.block_or_air(pos);
        let part =
            (is_connectable(state) && facing_of(state) == Some(facing)).then(|| part_of(state));
        Neighbor { pos, part }
    }

    pub(crate) fn shelves_connected_to(&self, pos: BlockPos) -> Vec<BlockPos> {
        let state = self.block_or_air(pos);
        let Some(facing) = facing_of(state).filter(|_| is_connectable(state)) else {
            return Vec::new();
        };
        let mut connected = vec![pos];
        for (left, towards) in [(true, ChainPart::Left), (false, ChainPart::Right)] {
            for distance in 1..MAX_CHAIN_LENGTH as i32 {
                let neighbor = self.chain_neighbor(pos, facing, left, distance);
                if neighbor.connects_towards(towards) {
                    connected.push(neighbor.pos);
                }
                if neighbor.is_unconnectable_or_chain_end() {
                    break;
                }
            }
        }
        connected
    }

    fn set_chain_part(&mut self, pos: BlockPos, part: ChainPart) {
        let state = self.block_or_air(pos);
        if part_of(state) != part
            && let Some(changed) = state.with_property(SIDE_CHAIN, part.name())
        {
            self.set_block(pos, changed);
        }
    }

    pub(crate) fn shelf_neighbor_changed(&mut self, pos: BlockPos, state: BlockStateId) {
        let powered = self.has_neighbor_signal(pos);
        if is_powered(state) == powered {
            return;
        }
        let Some(mut changed) =
            state.with_property(POWERED, if powered { "true" } else { "false" })
        else {
            return;
        };
        if !powered {
            changed = changed
                .with_property(SIDE_CHAIN, ChainPart::Unconnected.name())
                .unwrap_or(changed);
        }
        self.set_block(pos, changed);
        let (sound, event) = if powered {
            (ACTIVATE_SOUND, GameEvent::BlockActivate)
        } else {
            (DEACTIVATE_SOUND, GameEvent::BlockDeactivate)
        };
        self.play_sound(None, pos.center(), sound, SoundSource::Blocks, 1.0, 1.0);
        self.block_game_event(event, pos, GameEventContext::block(changed));
    }

    pub(crate) fn shelf_placed(&mut self, pos: BlockPos, old: BlockStateId, new: BlockStateId) {
        if is_powered(new) {
            self.shelf_powered_up(pos, new, old);
        } else {
            self.shelf_powered_down(pos, new);
        }
    }

    pub(crate) fn shelf_removed(&mut self, pos: BlockPos, old: BlockStateId) {
        self.shelf_powered_down(pos, old);
    }

    fn shelf_powered_up(&mut self, pos: BlockPos, state: BlockStateId, old: BlockStateId) {
        if !is_connectable(state) || is_being_updated_by_neighbor(state, old) {
            return;
        }
        let Some(facing) = facing_of(state) else {
            return;
        };
        let left = self.chain_neighbor(pos, facing, true, 1);
        let right = self.chain_neighbor(pos, facing, false, 1);
        let left_count = if left.is_connectable() {
            self.shelves_connected_to(left.pos).len()
        } else {
            0
        };
        let right_count = if right.is_connectable() {
            self.shelves_connected_to(right.pos).len()
        } else {
            0
        };
        let mut part = ChainPart::Unconnected;
        let mut total = 1;
        if can_connect(left_count, total) {
            part = part.when_connected_to_the_left();
            if let Some(neighbor_part) = left.part {
                self.set_chain_part(left.pos, neighbor_part.when_connected_to_the_right());
            }
            total += left_count;
        }
        if can_connect(right_count, total) {
            part = part.when_connected_to_the_right();
            if let Some(neighbor_part) = right.part {
                self.set_chain_part(right.pos, neighbor_part.when_connected_to_the_left());
            }
        }
        self.set_chain_part(pos, part);
    }

    fn shelf_powered_down(&mut self, pos: BlockPos, state: BlockStateId) {
        let Some(facing) = facing_of(state) else {
            return;
        };
        let left = self.chain_neighbor(pos, facing, true, 1);
        let right = self.chain_neighbor(pos, facing, false, 1);
        if let Some(part) = left.part {
            self.set_chain_part(left.pos, part.when_disconnected_from_the_right());
        }
        if let Some(part) = right.part {
            self.set_chain_part(right.pos, part.when_disconnected_from_the_left());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rspigot_nbt::Tag;

    #[test]
    fn the_shelf_update_tag_keeps_only_items_and_alignment() {
        let data = Compound::new()
            .with("Items", Tag::List(Vec::new()))
            .with("id", "minecraft:shelf")
            .with("align_items_to_bottom", Tag::Byte(1));
        let tag = shelf_update_tag(&data);
        assert_eq!(tag.len(), 2);
        assert_eq!(tag.get("align_items_to_bottom"), Some(&Tag::Byte(1)));
        assert_eq!(tag.get_list("Items"), Some(&[][..]));
    }

    #[test]
    fn the_shelf_update_tag_defaults_to_empty_items_and_zero_alignment() {
        let tag = shelf_update_tag(&Compound::new());
        assert_eq!(tag.get("align_items_to_bottom"), Some(&Tag::Byte(0)));
        assert_eq!(tag.get_list("Items"), Some(&[][..]));
    }

    #[test]
    fn the_parts_follow_the_vanilla_transitions() {
        use ChainPart::{Center, Left, Right, Unconnected};
        assert_eq!(Unconnected.when_connected_to_the_left(), Right);
        assert_eq!(Unconnected.when_connected_to_the_right(), Left);
        assert_eq!(Right.when_connected_to_the_right(), Center);
        assert_eq!(Left.when_connected_to_the_left(), Center);
        assert_eq!(Center.when_disconnected_from_the_right(), Right);
        assert_eq!(Center.when_disconnected_from_the_left(), Left);
        assert_eq!(Left.when_disconnected_from_the_right(), Unconnected);
        assert_eq!(Right.when_disconnected_from_the_left(), Unconnected);
        assert!(Center.is_connection_towards(Left) && Center.is_connection_towards(Right));
        assert!(Left.is_connection_towards(Left) && !Left.is_connection_towards(Right));
        assert!(!Center.is_chain_end() && Left.is_chain_end() && !Unconnected.is_connected());
    }

    #[test]
    fn a_chain_holds_at_most_three_shelves() {
        assert!(can_connect(1, 1) && can_connect(2, 1) && can_connect(1, 2));
        assert!(!can_connect(0, 1) && !can_connect(3, 1) && !can_connect(2, 2));
    }

    #[test]
    fn the_hotbar_slots_of_a_chain_end_on_the_last_slot() {
        assert_eq!(hotbar_slot(1, 0, 0), Some(6));
        assert_eq!(hotbar_slot(2, 0, 0), Some(3));
        assert_eq!(hotbar_slot(2, 1, 2), Some(8));
        assert_eq!(hotbar_slot(3, 0, 0), Some(0));
        assert_eq!(hotbar_slot(3, 2, 2), Some(8));
        assert_eq!(hotbar_slot(4, 0, 0), None);
    }

    #[test]
    fn left_is_clockwise_of_the_facing_and_right_the_opposite() {
        assert_eq!(clockwise(Face::North), Face::East);
        assert_eq!(counter_clockwise(Face::North), Face::West);
        for face in Face::HORIZONTAL {
            assert_eq!(counter_clockwise(clockwise(face)), face);
        }
    }
}
