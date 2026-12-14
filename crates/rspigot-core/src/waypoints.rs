use std::sync::OnceLock;

use rspigot_domain::attribute::{self, ATTRIBUTE_MODIFIERS, equipment_modifiers};
use rspigot_domain::effect::player_base;
use rspigot_domain::entity::Entity;
use rspigot_domain::item::{HOTBAR_START, Inventory};
use rspigot_domain::player::{GameMode, PlayerId};
use rspigot_domain::{BlockPos, ChunkPos, EntityId, Identifier, Vec3};
use rspigot_items::EquipmentSlot;
use rustc_hash::{FxHashMap, FxHashSet};
use uuid::Uuid;

use crate::events::ClientEvent;
use crate::health::{CHEST_SLOT, FEET_SLOT, HEAD_SLOT, LEGS_SLOT, OFFHAND_SLOT};
use crate::player::Player;
use crate::ports::ClientLink;
use crate::server::{Audience, Server};
use crate::streaming::is_within_view;

pub const DEFAULT_STYLE: &str = "minecraft:default";
pub const REALLY_FAR_DISTANCE: f32 = 332.0;
const AZIMUTH_EPSILON: f32 = 0.008_726_646;
const TRANSMIT_RANGE: &str = "minecraft:waypoint_transmit_range";
const RECEIVE_RANGE: &str = "minecraft:waypoint_receive_range";
const WAYPOINT_ATTRIBUTE_PREFIX: &str = "minecraft:waypoint_";
const MAX_MOUNT_DEPTH: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WaypointIcon {
    pub style: Identifier,
    pub color: Option<u32>,
}

impl Default for WaypointIcon {
    fn default() -> Self {
        Self {
            style: Identifier::parse(DEFAULT_STYLE).unwrap_or_else(|_| unreachable!()),
            color: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum WaypointData {
    Vec3i(i32, i32, i32),
    Chunk(i32, i32),
    Azimuth(f32),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WaypointOperation {
    Track,
    Untrack,
    Update,
}

#[derive(Debug, Clone, PartialEq)]
pub struct WaypointPacket {
    pub operation: WaypointOperation,
    pub id: Uuid,
    pub icon: WaypointIcon,
    pub data: Option<WaypointData>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Source {
    Player(PlayerId),
    Mob(EntityId),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Link {
    Block(i32, i32, i32),
    Chunk(ChunkPos),
    Azimuth(f32),
}

impl Link {
    fn data(self) -> WaypointData {
        match self {
            Self::Block(x, y, z) => WaypointData::Vec3i(x, y, z),
            Self::Chunk(at) => WaypointData::Chunk(at.x, at.z),
            Self::Azimuth(angle) => WaypointData::Azimuth(angle),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
struct Connection {
    link: Link,
    icon: WaypointIcon,
    id: Uuid,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct View {
    center: ChunkPos,
    distance: i32,
}

const NO_VIEW: View = View {
    center: ChunkPos::new(0, 0),
    distance: 0,
};

#[derive(Debug)]
struct Observed {
    dim: Identifier,
    position: Vec3,
    entity: EntityId,
    id: Uuid,
    transmit: f64,
    receive: f64,
    spectator: bool,
    mounts: Vec<EntityId>,
    view: View,
    stamp: u64,
}

struct Fresh<'a> {
    dim: &'a Identifier,
    position: Vec3,
    entity: EntityId,
    id: Uuid,
    transmit: f64,
    receive: f64,
    spectator: bool,
    mounts: &'a [EntityId],
    view: View,
}

type Outbox = Vec<(PlayerId, WaypointPacket)>;

#[derive(Debug, Default)]
pub struct Waypoints {
    icons: FxHashMap<PlayerId, WaypointIcon>,
    sent: FxHashMap<(PlayerId, Source), Connection>,
    observed: FxHashMap<Source, Observed>,
    restyled: FxHashSet<PlayerId>,
    enabled: bool,
    stamp: u64,
}

fn default_icon() -> &'static WaypointIcon {
    static DEFAULT: OnceLock<WaypointIcon> = OnceLock::new();
    DEFAULT.get_or_init(WaypointIcon::default)
}

fn icon_in(icons: &FxHashMap<PlayerId, WaypointIcon>, source: Source) -> &WaypointIcon {
    match source {
        Source::Player(player) => icons.get(&player).unwrap_or_else(|| default_icon()),
        Source::Mob(_) => default_icon(),
    }
}

fn distance(from: Vec3, to: Vec3) -> f32 {
    let dx = (from.x - to.x) as f32;
    let dy = (from.y - to.y) as f32;
    let dz = (from.z - to.z) as f32;
    f64::from(dx * dx + dy * dy + dz * dz).sqrt() as f32
}

fn block_of(at: Vec3) -> (i32, i32, i32) {
    (
        at.x.floor() as i32,
        at.y.floor() as i32,
        at.z.floor() as i32,
    )
}

fn chunk_of(at: Vec3) -> ChunkPos {
    ChunkPos::from_block(at.x, at.z)
}

fn chessboard(a: ChunkPos, b: ChunkPos) -> u32 {
    a.x.abs_diff(b.x).max(a.z.abs_diff(b.z))
}

fn chunk_visible(at: ChunkPos, receiver: &Observed) -> bool {
    is_within_view(receiver.view.center, receiver.view.distance, at, false)
}

fn manhattan(a: (i32, i32, i32), b: (i32, i32, i32)) -> u32 {
    a.0.abs_diff(b.0) + a.1.abs_diff(b.1) + a.2.abs_diff(b.2)
}

fn azimuth(source: &Observed, receiver: &Observed) -> f32 {
    let dx = receiver.position.x - source.position.x;
    let dz = receiver.position.z - source.position.z;
    dx.atan2(-dz) as f32
}

fn ignores(source: &Observed, receiver: &Observed) -> bool {
    if receiver.spectator {
        return false;
    }
    if source.spectator || receiver.mounts.contains(&source.entity) {
        return true;
    }
    let range = source.transmit.min(receiver.receive);
    f64::from(distance(source.position, receiver.position)) >= range
}

fn really_far(source: &Observed, receiver: &Observed) -> bool {
    distance(source.position, receiver.position) > REALLY_FAR_DISTANCE
}

fn make_link(source: &Observed, receiver: &Observed) -> Option<Link> {
    if ignores(source, receiver) {
        None
    } else if really_far(source, receiver) {
        Some(Link::Azimuth(azimuth(source, receiver)))
    } else if !chunk_visible(chunk_of(source.position), receiver) {
        Some(Link::Chunk(chunk_of(source.position)))
    } else {
        let (x, y, z) = block_of(source.position);
        Some(Link::Block(x, y, z))
    }
}

fn is_broken(link: Link, source: &Observed, receiver: &Observed) -> bool {
    match link {
        Link::Block(x, y, z) => {
            manhattan((x, y, z), block_of(source.position)) > 1 || ignores(source, receiver)
        }
        Link::Chunk(last) => {
            chessboard(last, chunk_of(source.position)) > 1
                || ignores(source, receiver)
                || chunk_visible(last, receiver)
        }
        Link::Azimuth(_) => ignores(source, receiver) || !really_far(source, receiver),
    }
}

fn advance(link: &mut Link, source: &Observed, receiver: &Observed) -> bool {
    match link {
        Link::Block(x, y, z) => {
            let now = block_of(source.position);
            if manhattan((*x, *y, *z), now) == 0 {
                return false;
            }
            (*x, *y, *z) = now;
            true
        }
        Link::Chunk(last) => {
            let now = chunk_of(source.position);
            if chessboard(*last, now) == 0 {
                return false;
            }
            *last = now;
            true
        }
        Link::Azimuth(last) => {
            let now = azimuth(source, receiver);
            if (now - *last).abs() <= AZIMUTH_EPSILON {
                return false;
            }
            *last = now;
            true
        }
    }
}

fn packet(
    operation: WaypointOperation,
    connection: &Connection,
    data: Option<WaypointData>,
) -> WaypointPacket {
    WaypointPacket {
        operation,
        id: connection.id,
        icon: connection.icon.clone(),
        data,
    }
}

impl Waypoints {
    pub fn icon(&self, player: PlayerId) -> WaypointIcon {
        icon_in(&self.icons, Source::Player(player)).clone()
    }

    pub fn set_icon(&mut self, player: PlayerId, icon: WaypointIcon) {
        if *icon_in(&self.icons, Source::Player(player)) == icon {
            return;
        }
        self.restyled.insert(player);
        if icon == *default_icon() {
            self.icons.remove(&player);
        } else {
            self.icons.insert(player, icon);
        }
    }

    pub fn retain_players(&mut self, keep: impl Fn(&PlayerId) -> bool) {
        self.icons.retain(|id, _| keep(id));
    }

    fn observe(&mut self, key: Source, fresh: &Fresh<'_>, moved: &mut Vec<Source>) {
        let stamp = self.stamp;
        match self.observed.get_mut(&key) {
            Some(seen) => {
                seen.stamp = stamp;
                if seen.position == fresh.position
                    && seen.dim == *fresh.dim
                    && seen.entity == fresh.entity
                    && seen.transmit == fresh.transmit
                    && seen.receive == fresh.receive
                    && seen.spectator == fresh.spectator
                    && seen.mounts[..] == *fresh.mounts
                    && seen.view == fresh.view
                {
                    return;
                }
                if seen.dim != *fresh.dim {
                    seen.dim.clone_from(fresh.dim);
                }
                seen.position = fresh.position;
                seen.entity = fresh.entity;
                seen.transmit = fresh.transmit;
                seen.receive = fresh.receive;
                seen.spectator = fresh.spectator;
                seen.view = fresh.view;
                seen.mounts.clear();
                seen.mounts.extend_from_slice(fresh.mounts);
            }
            None => {
                self.observed.insert(
                    key,
                    Observed {
                        dim: fresh.dim.clone(),
                        position: fresh.position,
                        entity: fresh.entity,
                        id: fresh.id,
                        transmit: fresh.transmit,
                        receive: fresh.receive,
                        spectator: fresh.spectator,
                        mounts: fresh.mounts.to_vec(),
                        view: fresh.view,
                        stamp,
                    },
                );
            }
        }
        moved.push(key);
    }

    fn refresh(&mut self, receiver: PlayerId, source: Source, packets: &mut Outbox) {
        if source == Source::Player(receiver) {
            return;
        }
        let (Some(to), Some(from)) = (
            self.observed.get(&source),
            self.observed.get(&Source::Player(receiver)),
        ) else {
            return;
        };
        let key = (receiver, source);
        if to.transmit <= 0.0 || to.dim != from.dim {
            if let Some(gone) = self.sent.remove(&key) {
                packets.push((receiver, packet(WaypointOperation::Untrack, &gone, None)));
            }
            return;
        }
        let icon = icon_in(&self.icons, source);
        match self.sent.get_mut(&key) {
            Some(connection) if !is_broken(connection.link, to, from) => {
                let moved = advance(&mut connection.link, to, from);
                let restyled = connection.icon != *icon;
                if restyled {
                    connection.icon.clone_from(icon);
                }
                if moved || restyled {
                    packets.push((
                        receiver,
                        packet(
                            WaypointOperation::Update,
                            connection,
                            Some(connection.link.data()),
                        ),
                    ));
                }
            }
            Some(connection) => match make_link(to, from) {
                Some(link) => {
                    connection.link = link;
                    connection.icon.clone_from(icon);
                    packets.push((
                        receiver,
                        packet(WaypointOperation::Track, connection, Some(link.data())),
                    ));
                }
                None => {
                    packets.push((
                        receiver,
                        packet(WaypointOperation::Untrack, connection, None),
                    ));
                    self.sent.remove(&key);
                }
            },
            None => {
                if let Some(link) = make_link(to, from) {
                    let connection = Connection {
                        link,
                        icon: icon.clone(),
                        id: to.id,
                    };
                    packets.push((
                        receiver,
                        packet(WaypointOperation::Track, &connection, Some(link.data())),
                    ));
                    self.sent.insert(key, connection);
                }
            }
        }
    }

    fn forget(&mut self, gone: &[Source], packets: &mut Outbox) {
        for source in gone {
            self.observed.remove(source);
        }
        let observed = &self.observed;
        self.sent.retain(|(receiver, source), connection| {
            if gone.contains(&Source::Player(*receiver)) {
                return false;
            }
            if !gone.contains(source) {
                return true;
            }
            if observed.contains_key(&Source::Player(*receiver)) {
                packets.push((
                    *receiver,
                    packet(WaypointOperation::Untrack, connection, None),
                ));
            }
            false
        });
    }

    fn release_all(&mut self, packets: &mut Outbox) {
        for ((receiver, _), connection) in self.sent.drain() {
            if self.observed.contains_key(&Source::Player(receiver)) {
                packets.push((
                    receiver,
                    packet(WaypointOperation::Untrack, &connection, None),
                ));
            }
        }
        self.observed.clear();
        self.restyled.clear();
    }
}

pub fn team_color_rgb(name: &str) -> Option<u32> {
    Some(match name {
        "black" => 0x000000,
        "dark_blue" => 0x0000AA,
        "dark_green" => 0x00AA00,
        "dark_aqua" => 0x00AAAA,
        "dark_red" => 0xAA0000,
        "dark_purple" => 0xAA00AA,
        "gold" => 0xFFAA00,
        "gray" => 0xAAAAAA,
        "dark_gray" => 0x555555,
        "blue" => 0x5555FF,
        "green" => 0x55FF55,
        "aqua" => 0x55FFFF,
        "red" => 0xFF5555,
        "light_purple" => 0xFF55FF,
        "yellow" => 0xFFFF55,
        "white" => 0xFFFFFF,
        _ => return None,
    })
}

fn carries_waypoint_modifiers(inventory: &Inventory) -> bool {
    let held = HOTBAR_START + usize::from(inventory.selected_hotbar);
    [
        (EquipmentSlot::Mainhand, held),
        (EquipmentSlot::Offhand, OFFHAND_SLOT),
        (EquipmentSlot::Head, HEAD_SLOT),
        (EquipmentSlot::Chest, CHEST_SLOT),
        (EquipmentSlot::Legs, LEGS_SLOT),
        (EquipmentSlot::Feet, FEET_SLOT),
    ]
    .into_iter()
    .any(|(slot, index)| {
        inventory.get(index).is_some_and(|stack| {
            stack.components.get(ATTRIBUTE_MODIFIERS).is_some()
                || equipment_modifiers(slot, stack.item)
                    .any(|(name, _)| name.starts_with(WAYPOINT_ATTRIBUTE_PREFIX))
        })
    })
}

fn player_ranges<L>(player: &Player<L>, defaults: (f64, f64)) -> (f64, f64) {
    if player.attribute_edits.is_empty() && !carries_waypoint_modifiers(&player.inventory) {
        return defaults;
    }
    let attributes = crate::health::attributes(player);
    (
        attributes.get(TRANSMIT_RANGE),
        attributes.get(RECEIVE_RANGE),
    )
}

fn mob_transmit_range(entity: &Entity) -> Option<f64> {
    let living = entity.living()?;
    living
        .attributes
        .instances()
        .iter()
        .any(|instance| instance.attribute == TRANSMIT_RANGE)
        .then_some(())?;
    living
        .attributes
        .state(TRANSMIT_RANGE, &living.effects)
        .map(|state| attribute::value(&state))
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn waypoint_transmitters(
        &self,
        dimension: &Identifier,
    ) -> Vec<(PlayerId, BlockPos)> {
        let mut found: Vec<(PlayerId, BlockPos)> = self
            .players
            .values()
            .filter(|p| p.game_mode != GameMode::Spectator && p.dim == *dimension)
            .map(|p| {
                (
                    p.id,
                    BlockPos::new(
                        p.position.x.floor() as i32,
                        p.position.y.floor() as i32,
                        p.position.z.floor() as i32,
                    ),
                )
            })
            .collect();
        found.sort_by_key(|(id, _)| {
            self.players
                .get(id)
                .map(|p| p.profile.name.to_ascii_lowercase())
        });
        found
    }

    fn scan_waypoint_world(&mut self, defaults: (f64, f64), moved: &mut Vec<Source>) {
        let state = &mut self.surface.waypoints;
        let home = &self.world.dimension.key;
        let rides = &self.entities.rides;
        let mut mounts: Vec<EntityId> = Vec::new();
        for player in self.players.values().filter(|p| p.dim == *home) {
            mounts.clear();
            let mut cursor = rides.vehicle_of(player.entity_id);
            while let Some(vehicle) = cursor {
                if mounts.len() >= MAX_MOUNT_DEPTH {
                    break;
                }
                mounts.push(vehicle);
                cursor = rides.vehicle_of(vehicle);
            }
            let (transmit, receive) = player_ranges(player, defaults);
            let fresh = Fresh {
                dim: &player.dim,
                position: player.position,
                entity: player.entity_id,
                id: player.id.0,
                transmit,
                receive,
                spectator: player.game_mode == GameMode::Spectator,
                mounts: &mounts,
                view: View {
                    center: player.streamer.center(),
                    distance: player.streamer.view_distance(),
                },
            };
            state.observe(Source::Player(player.id), &fresh, moved);
        }
        for entity in self.entities.store.iter() {
            let Some(transmit) = mob_transmit_range(entity) else {
                continue;
            };
            let fresh = Fresh {
                dim: home,
                position: entity.base.position,
                entity: entity.base.id,
                id: entity.base.uuid,
                transmit,
                receive: 0.0,
                spectator: false,
                mounts: &[],
                view: NO_VIEW,
            };
            state.observe(Source::Mob(entity.base.id), &fresh, moved);
        }
    }

    pub(crate) fn sync_waypoints(&mut self) {
        let mut packets: Outbox = Vec::new();
        if self.config.rules.locator_bar {
            self.track_waypoints(&mut packets);
        } else if self.surface.waypoints.enabled || !self.surface.waypoints.sent.is_empty() {
            self.surface.waypoints.enabled = false;
            self.surface.waypoints.release_all(&mut packets);
        }
        for (receiver, packet) in packets {
            self.push(
                Audience::One(receiver),
                ClientEvent::TrackedWaypoint(Box::new(packet)),
            );
        }
    }

    fn track_waypoints(&mut self, packets: &mut Outbox) {
        let defaults = (player_base(TRANSMIT_RANGE), player_base(RECEIVE_RANGE));
        self.surface.waypoints.enabled = true;
        self.surface.waypoints.stamp += 1;
        let mut moved: Vec<Source> = Vec::new();
        self.scan_waypoint_world(defaults, &mut moved);
        if !self.dormant.is_empty() {
            let inhabited: Vec<Identifier> = self
                .dormant
                .keys()
                .filter(|key| self.players.values().any(|p| p.dim == **key))
                .cloned()
                .collect();
            for key in inhabited {
                let found = self.in_dimension(&key, |server| {
                    let mut found = Vec::new();
                    server.scan_waypoint_world(defaults, &mut found);
                    found
                });
                moved.extend(found);
            }
        }
        let state = &mut self.surface.waypoints;
        let stamp = state.stamp;
        let gone: Vec<Source> = state
            .observed
            .iter()
            .filter(|(_, seen)| seen.stamp != stamp)
            .map(|(key, _)| *key)
            .collect();
        if !gone.is_empty() {
            state.forget(&gone, packets);
        }
        let mut sources: FxHashSet<Source> = moved.iter().copied().collect();
        for player in std::mem::take(&mut state.restyled) {
            if state.observed.contains_key(&Source::Player(player)) {
                sources.insert(Source::Player(player));
            }
        }
        if sources.is_empty() {
            return;
        }
        let receivers: Vec<PlayerId> = state
            .observed
            .keys()
            .filter_map(|key| match key {
                Source::Player(player) => Some(*player),
                Source::Mob(_) => None,
            })
            .collect();
        for source in &sources {
            for receiver in &receivers {
                state.refresh(*receiver, *source, packets);
            }
        }
        let everything: Vec<Source> = state.observed.keys().copied().collect();
        for key in &moved {
            let Source::Player(receiver) = key else {
                continue;
            };
            for source in everything
                .iter()
                .filter(|source| !sources.contains(*source))
            {
                state.refresh(*receiver, *source, packets);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_default_icon_is_not_stored() {
        let mut waypoints = Waypoints::default();
        let player = PlayerId::offline("Alice");
        waypoints.set_icon(
            player,
            WaypointIcon {
                style: Identifier::parse("minecraft:bowtie").unwrap(),
                color: Some(1),
            },
        );
        assert_eq!(waypoints.icon(player).color, Some(1));
        waypoints.set_icon(player, WaypointIcon::default());
        assert_eq!(waypoints.icon(player), WaypointIcon::default());
    }

    #[test]
    fn team_colors_map_to_their_rgb() {
        assert_eq!(team_color_rgb("red"), Some(0xFF5555));
        assert_eq!(team_color_rgb("reset"), None);
    }
}
