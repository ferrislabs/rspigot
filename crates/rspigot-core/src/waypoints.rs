use std::sync::OnceLock;

use rspigot_domain::player::{GameMode, PlayerId};
use rspigot_domain::{BlockPos, Identifier, Vec3};
use rustc_hash::{FxHashMap, FxHashSet};
use uuid::Uuid;

use crate::events::ClientEvent;
use crate::ports::ClientLink;
use crate::server::{Audience, Server};

pub const DEFAULT_STYLE: &str = "minecraft:default";
const NEAR_BLOCKS: f64 = 128.0;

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

#[derive(Debug, Clone, PartialEq)]
struct Observed {
    dim: Identifier,
    position: Vec3,
    transmits: bool,
}

#[derive(Debug, Default)]
pub struct Waypoints {
    icons: FxHashMap<PlayerId, WaypointIcon>,
    sent: FxHashMap<(PlayerId, PlayerId), (WaypointIcon, WaypointData)>,
    observed: FxHashMap<PlayerId, Observed>,
    restyled: FxHashSet<PlayerId>,
    enabled: bool,
}

fn default_icon() -> &'static WaypointIcon {
    static DEFAULT: OnceLock<WaypointIcon> = OnceLock::new();
    DEFAULT.get_or_init(WaypointIcon::default)
}

impl Waypoints {
    pub fn icon(&self, player: PlayerId) -> WaypointIcon {
        self.icon_of(player).clone()
    }

    fn icon_of(&self, player: PlayerId) -> &WaypointIcon {
        self.icons.get(&player).unwrap_or_else(|| default_icon())
    }

    pub fn set_icon(&mut self, player: PlayerId, icon: WaypointIcon) {
        if *self.icon_of(player) == icon {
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

    fn update_pair(
        &mut self,
        receiver: PlayerId,
        source: PlayerId,
        packets: &mut Vec<(PlayerId, WaypointPacket)>,
    ) {
        if receiver == source {
            return;
        }
        let (Some(from), Some(to)) = (self.observed.get(&receiver), self.observed.get(&source))
        else {
            return;
        };
        let key = (receiver, source);
        if !to.transmits || from.dim != to.dim {
            if self.sent.remove(&key).is_some() {
                packets.push((
                    receiver,
                    WaypointPacket {
                        operation: WaypointOperation::Untrack,
                        id: source.0,
                        icon: self.icon(source),
                        data: None,
                    },
                ));
            }
            return;
        }
        let data = data_for(from.position, to.position);
        let icon = self.icons.get(&source).unwrap_or_else(|| default_icon());
        let operation = match self.sent.get_mut(&key) {
            None => {
                self.sent.insert(key, (icon.clone(), data));
                WaypointOperation::Track
            }
            Some((known, shown)) if *known != *icon || *shown != data => {
                known.clone_from(icon);
                *shown = data;
                WaypointOperation::Update
            }
            Some(_) => return,
        };
        packets.push((
            receiver,
            WaypointPacket {
                operation,
                id: source.0,
                icon: icon.clone(),
                data: Some(data),
            },
        ));
    }

    fn forget_players(&mut self, gone: &[PlayerId], packets: &mut Vec<(PlayerId, WaypointPacket)>) {
        for id in gone {
            self.observed.remove(id);
        }
        let observed = &self.observed;
        let icons = &self.icons;
        self.sent.retain(|(receiver, source), _| {
            if gone.contains(receiver) {
                return false;
            }
            if !gone.contains(source) {
                return true;
            }
            if observed.contains_key(receiver) {
                packets.push((
                    *receiver,
                    WaypointPacket {
                        operation: WaypointOperation::Untrack,
                        id: source.0,
                        icon: icons.get(source).unwrap_or_else(|| default_icon()).clone(),
                        data: None,
                    },
                ));
            }
            false
        });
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

fn data_for(from: Vec3, to: Vec3) -> WaypointData {
    let dx = to.x - from.x;
    let dz = to.z - from.z;
    if dx.hypot(dz) < NEAR_BLOCKS {
        WaypointData::Vec3i(
            to.x.floor() as i32,
            to.y.floor() as i32,
            to.z.floor() as i32,
        )
    } else {
        WaypointData::Azimuth(dz.atan2(dx) as f32)
    }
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

    pub(crate) fn sync_waypoints(&mut self) {
        let enabled = self.config.rules.locator_bar;
        let state = &mut self.surface.waypoints;
        let everyone = state.enabled != enabled;
        state.enabled = enabled;
        let mut moved: Vec<PlayerId> = Vec::new();
        for player in self.players.values() {
            let transmits = enabled && player.game_mode != GameMode::Spectator;
            match state.observed.get_mut(&player.id) {
                Some(seen) => {
                    let relocated = seen.dim != player.dim || seen.position != player.position;
                    if relocated || seen.transmits != transmits || everyone {
                        if seen.dim != player.dim {
                            seen.dim.clone_from(&player.dim);
                        }
                        seen.position = player.position;
                        seen.transmits = transmits;
                        moved.push(player.id);
                    }
                }
                None => {
                    state.observed.insert(
                        player.id,
                        Observed {
                            dim: player.dim.clone(),
                            position: player.position,
                            transmits,
                        },
                    );
                    moved.push(player.id);
                }
            }
        }
        let mut packets: Vec<(PlayerId, WaypointPacket)> = Vec::new();
        if state.observed.len() != self.players.len() {
            let gone: Vec<PlayerId> = state
                .observed
                .keys()
                .filter(|id| !self.players.contains_key(*id))
                .copied()
                .collect();
            state.forget_players(&gone, &mut packets);
        }
        let mut sources: FxHashSet<PlayerId> = moved.iter().copied().collect();
        for restyled in std::mem::take(&mut state.restyled) {
            if state.observed.contains_key(&restyled) {
                sources.insert(restyled);
            }
        }
        if !sources.is_empty() {
            let everybody: Vec<PlayerId> = state.observed.keys().copied().collect();
            for source in &sources {
                for receiver in &everybody {
                    state.update_pair(*receiver, *source, &mut packets);
                }
            }
            for receiver in &moved {
                for source in everybody.iter().filter(|source| !sources.contains(*source)) {
                    state.update_pair(*receiver, *source, &mut packets);
                }
            }
        }
        for (receiver, packet) in packets {
            self.push(
                Audience::One(receiver),
                ClientEvent::TrackedWaypoint(Box::new(packet)),
            );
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
