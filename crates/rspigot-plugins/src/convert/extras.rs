use rspigot_core::commands::Weather;
use rspigot_core::plugins::{
    BedSpawn, BorderOrder, ChunkOrder, ClientChange, ExtraAnswer, ExtraQuestion, PlayerAction,
    StatisticMode, WorldAction,
};
use rspigot_domain::chunk::HeightmapKind;
use rspigot_domain::{ChunkPos, EntityId};
use rspigot_plugin_protocol::v1::{
    self, chunk_order, extra_answer, extra_question, player_extra, world_border_order,
};

use super::Malformed;
use super::player;
use super::shared::{self, required};

fn weather(value: i32) -> Result<Weather, Malformed> {
    match v1::Weather::try_from(value) {
        Ok(v1::Weather::Clear) => Ok(Weather::Clear),
        Ok(v1::Weather::Rain) => Ok(Weather::Rain),
        Ok(v1::Weather::Thunder) => Ok(Weather::Thunder),
        Ok(v1::Weather::Unspecified) | Err(_) => Err(Malformed::Enum {
            field: "weather",
            value,
        }),
    }
}

const fn wire_weather(weather: Weather) -> v1::Weather {
    match weather {
        Weather::Clear => v1::Weather::Clear,
        Weather::Rain => v1::Weather::Rain,
        Weather::Thunder => v1::Weather::Thunder,
    }
}

fn mode(value: i32) -> Result<StatisticMode, Malformed> {
    match v1::StatisticMode::try_from(value) {
        Ok(v1::StatisticMode::Increment) => Ok(StatisticMode::Increment),
        Ok(v1::StatisticMode::Decrement) => Ok(StatisticMode::Decrement),
        Ok(v1::StatisticMode::Set) => Ok(StatisticMode::Set),
        Ok(v1::StatisticMode::Unspecified) | Err(_) => Err(Malformed::Enum {
            field: "statistic mode",
            value,
        }),
    }
}

pub(super) fn player_action(extra: v1::PlayerExtra) -> Result<PlayerAction, Malformed> {
    use player_extra::Order;
    Ok(match required(extra.order)? {
        Order::SetPlayerTime(time) => PlayerAction::SetTime {
            time: time.time,
            relative: time.relative,
        },
        Order::ResetPlayerTime(_) => PlayerAction::ResetTime,
        Order::SetPlayerWeather(value) => PlayerAction::SetWeather(weather(value)?),
        Order::ResetPlayerWeather(_) => PlayerAction::ResetWeather,
        Order::StopSound(stop) => PlayerAction::StopSound {
            sound: stop.sound,
            source: stop.category,
        },
        Order::SetCooldown(cooldown) => PlayerAction::SetCooldown {
            item: cooldown.item,
            ticks: cooldown.ticks,
        },
        Order::Statistic(change) => PlayerAction::Statistic {
            kind: change.kind,
            key: change.key,
            amount: change.amount,
            mode: mode(change.mode)?,
        },
        Order::SetCompassTarget(target) => PlayerAction::SetCompassTarget(shared::vec3(target)),
        Order::SetBedSpawn(spawn) => PlayerAction::SetBedSpawn(bed_spawn(spawn)?),
        Order::ClearBedSpawn(_) => PlayerAction::ClearBedSpawn,
        Order::OpenBook(item) => PlayerAction::OpenBook(shared::item(item)),
        Order::SendBlockChanges(blocks) => PlayerAction::Client(ClientChange::Blocks(
            blocks
                .changes
                .into_iter()
                .map(|change| {
                    Ok((
                        shared::block_pos(required(change.pos)?),
                        super::block::state(required(change.state)?),
                    ))
                })
                .collect::<Result<_, Malformed>>()?,
        )),
        Order::SendSignChange(sign) => PlayerAction::Client(ClientChange::Sign {
            pos: shared::block_pos(required(sign.pos)?),
            lines: sign.lines,
            color: sign.color,
            glowing: sign.glowing,
        }),
        Order::SendEquipmentChange(change) => PlayerAction::Client(ClientChange::Equipment {
            entity: EntityId(change.entity),
            slots: change
                .slots
                .into_iter()
                .map(|edit| (edit.slot, edit.item.map(shared::item)))
                .collect(),
        }),
        Order::SendHurtAnimation(hurt) => PlayerAction::Client(ClientChange::Hurt {
            entity: EntityId(hurt.entity),
            yaw: hurt.yaw,
        }),
        Order::SendResourcePack(offer) => PlayerAction::Client(ClientChange::ResourcePack {
            id: pack_id(&offer.id)?,
            url: offer.url,
            hash: offer.hash,
            required: offer.required,
            prompt: offer.prompt,
        }),
        Order::AwardCriterion(order) => PlayerAction::AwardCriterion {
            advancement: order.advancement,
            criterion: order.criterion,
        },
        Order::RevokeCriterion(order) => PlayerAction::RevokeCriterion {
            advancement: order.advancement,
            criterion: order.criterion,
        },
        Order::HideEntity(entity) => PlayerAction::HideEntity(EntityId(entity)),
        Order::ShowEntity(entity) => PlayerAction::ShowEntity(EntityId(entity)),
        Order::SetPlayerBorder(order) => match border(order)? {
            WorldAction::Border(order) => PlayerAction::SetBorder(order),
            _ => return Err(Malformed::Empty),
        },
        Order::ResetPlayerBorder(_) => PlayerAction::ResetBorder,
        Order::StoreCookie(cookie) => PlayerAction::StoreCookie {
            key: cookie.key,
            payload: cookie.payload,
        },
        Order::SendLinks(links) => PlayerAction::SendLinks(
            links
                .links
                .into_iter()
                .map(|link| (link.label, link.url))
                .collect(),
        ),
        Order::SetSpectatorTarget(target) => {
            PlayerAction::SetSpectatorTarget(target.entity.map(EntityId))
        }
        Order::OpenSign(sign) => PlayerAction::OpenSign {
            pos: shared::block_pos(required(sign.pos)?),
            front: sign.front,
        },
        Order::Sleep(sleep) => PlayerAction::Sleep {
            bed: shared::block_pos(required(sleep.bed)?),
            force: sleep.force,
        },
        Order::WakeUp(set_spawn) => PlayerAction::WakeUp { set_spawn },
        Order::SetDisplayName(name) => PlayerAction::SetDisplayName(name.text),
        Order::SetTabListName(name) => PlayerAction::SetTabListName(name.text),
        Order::RemoveResourcePack(removal) => PlayerAction::Client(
            ClientChange::RemoveResourcePack(removal.id.as_deref().map(pack_id).transpose()?),
        ),
    })
}

fn pack_id(text: &str) -> Result<uuid::Uuid, Malformed> {
    uuid::Uuid::parse_str(text).map_err(|_| Malformed::Uuid(text.to_owned()))
}

fn bed_spawn(spawn: v1::BedSpawnSet) -> Result<BedSpawn, Malformed> {
    Ok(BedSpawn {
        pos: shared::block_pos(required(spawn.pos)?),
        world: spawn.world,
        yaw: spawn.yaw,
        force: spawn.force,
    })
}

fn wire_bed_spawn(spawn: BedSpawn) -> v1::BedSpawnSet {
    v1::BedSpawnSet {
        pos: Some(shared::wire_block_pos(spawn.pos)),
        world: spawn.world,
        yaw: spawn.yaw,
        force: spawn.force,
    }
}

pub(super) fn border(order: v1::WorldBorderOrder) -> Result<WorldAction, Malformed> {
    use world_border_order::Change;
    Ok(WorldAction::Border(match required(order.change)? {
        Change::Resize(resize) => BorderOrder::Resize {
            size: resize.size,
            ticks: resize.ticks,
        },
        Change::SetCenter(center) => BorderOrder::SetCenter {
            x: center.x,
            z: center.z,
        },
        Change::SetDamageAmount(amount) => BorderOrder::SetDamageAmount(amount),
        Change::SetDamageBuffer(distance) => BorderOrder::SetDamageBuffer(distance),
        Change::SetWarningDistance(blocks) => BorderOrder::SetWarningDistance(blocks),
        Change::SetWarningTimeTicks(ticks) => BorderOrder::SetWarningTime(ticks),
    }))
}

pub(super) fn lightning(strike: v1::StrikeLightning) -> Result<WorldAction, Malformed> {
    Ok(WorldAction::StrikeLightning {
        position: shared::vec3(required(strike.position)?),
        effect_only: strike.effect_only,
    })
}

pub(super) fn chunk(order: v1::ChunkOrder) -> Result<WorldAction, Malformed> {
    Ok(WorldAction::Chunk(match required(order.order)? {
        chunk_order::Order::Load(at) => ChunkOrder::Load(ChunkPos::new(at.x, at.z)),
        chunk_order::Order::SetForceLoaded(force) => ChunkOrder::SetForceLoaded {
            pos: ChunkPos::new(force.x, force.z),
            forced: force.forced,
        },
        chunk_order::Order::Regenerate(at) => ChunkOrder::Regenerate(ChunkPos::new(at.x, at.z)),
    }))
}

pub(super) fn question(extra: v1::ExtraQuestion) -> Result<ExtraQuestion, Malformed> {
    use extra_question::Query;
    Ok(match required(extra.query)? {
        Query::Cooldown(query) => ExtraQuestion::Cooldown {
            player: player::id(query.player)?,
            item: query.item,
        },
        Query::Statistic(query) => ExtraQuestion::Statistic {
            player: player::id(query.player)?,
            kind: query.kind,
            key: query.key,
        },
        Query::BedSpawn(target) => ExtraQuestion::BedSpawn(player::id(target)?),
        Query::CompassTarget(target) => ExtraQuestion::CompassTarget(player::id(target)?),
        Query::PlayerClock(target) => ExtraQuestion::PlayerClock(player::id(target)?),
        Query::RetrieveCookie(query) => ExtraQuestion::RetrieveCookie {
            player: player::id(query.player)?,
            key: query.key,
        },
        Query::Chunk(query) => ExtraQuestion::Chunk {
            pos: ChunkPos::new(query.x, query.z),
            load: query.load,
        },
        Query::Height(query) => ExtraQuestion::Height {
            x: query.x,
            z: query.z,
            kind: heightmap(query.heightmap)?,
        },
        Query::OfflinePlayer(text) => ExtraQuestion::OfflinePlayer(
            uuid::Uuid::parse_str(&text).map_err(|_| Malformed::Uuid(text))?,
        ),
        Query::OfflinePlayers(_) => ExtraQuestion::OfflinePlayers,
        Query::Raids(_) => ExtraQuestion::Raids,
        Query::TrialSpawner(pos) => ExtraQuestion::TrialSpawner(shared::block_pos(pos)),
        Query::SpectatorTarget(target) => ExtraQuestion::SpectatorTarget(player::id(target)?),
        Query::PlayerNames(target) => ExtraQuestion::PlayerNames(player::id(target)?),
        Query::DamageState(entity) => ExtraQuestion::DamageState(EntityId(entity)),
        Query::LineOfSight(sight) => ExtraQuestion::LineOfSight {
            from: EntityId(sight.from),
            to: EntityId(sight.to),
        },
        Query::WorldInfo(_) => ExtraQuestion::WorldInfo,
        Query::ServerConfig(_) => ExtraQuestion::ServerConfig,
        Query::ChunkTickets(_) => ExtraQuestion::ChunkTickets,
    })
}

fn wire_trial_config(config: rspigot_core::plugins::TrialConfigView) -> v1::TrialConfigInfo {
    v1::TrialConfigInfo {
        spawn_range: config.spawn_range,
        total_mobs: config.total_mobs,
        simultaneous_mobs: config.simultaneous_mobs,
        total_mobs_per_player: config.total_mobs_per_player,
        simultaneous_mobs_per_player: config.simultaneous_mobs_per_player,
        ticks_between_spawn: config.ticks_between_spawn,
    }
}

fn heightmap(value: i32) -> Result<HeightmapKind, Malformed> {
    match v1::Heightmap::try_from(value) {
        Ok(v1::Heightmap::MotionBlocking) => Ok(HeightmapKind::MotionBlocking),
        Ok(v1::Heightmap::MotionBlockingNoLeaves) => Ok(HeightmapKind::MotionBlockingNoLeaves),
        Ok(v1::Heightmap::OceanFloor) => Ok(HeightmapKind::OceanFloor),
        Ok(v1::Heightmap::OceanFloorWg) => Ok(HeightmapKind::OceanFloorWg),
        Ok(v1::Heightmap::WorldSurface) => Ok(HeightmapKind::WorldSurface),
        Ok(v1::Heightmap::WorldSurfaceWg) => Ok(HeightmapKind::WorldSurfaceWg),
        Ok(v1::Heightmap::Unspecified) | Err(_) => Err(Malformed::Enum {
            field: "heightmap",
            value,
        }),
    }
}

pub(super) fn wire_answer(answer: ExtraAnswer) -> v1::ExtraAnswer {
    use extra_answer::Answer;
    v1::ExtraAnswer {
        answer: Some(match answer {
            ExtraAnswer::Count(count) => Answer::Count(count),
            ExtraAnswer::BedSpawn(spawn) => Answer::BedSpawn(v1::BedSpawnInfo {
                spawn: spawn.map(wire_bed_spawn),
            }),
            ExtraAnswer::CompassTarget(target) => Answer::CompassTarget(shared::wire_vec(target)),
            ExtraAnswer::Clock { time, weather } => Answer::Clock(v1::PlayerClock {
                time: time.map(|(time, relative)| v1::PlayerTime { time, relative }),
                weather: weather.map(|weather| wire_weather(weather) as i32),
            }),
            ExtraAnswer::Cookie(payload) => Answer::Cookie(v1::CookieValue { payload }),
            ExtraAnswer::OfflinePlayer(view) => Answer::OfflinePlayer(v1::OfflineInfo {
                uuid: view.uuid.to_string(),
                name: view.name,
                first_played_ms: view.first_played_ms,
                last_played_ms: view.last_played_ms,
                has_played_before: view.has_played_before,
                online: view.online,
            }),
            ExtraAnswer::OfflinePlayers(listed) => Answer::OfflinePlayers(v1::OfflineList {
                players: listed
                    .into_iter()
                    .map(|(uuid, name, online)| v1::OfflineEntry {
                        uuid: uuid.to_string(),
                        name,
                        online,
                    })
                    .collect(),
            }),
            ExtraAnswer::Raids(raids) => Answer::Raids(v1::RaidList {
                raids: raids
                    .into_iter()
                    .map(|view| v1::RaidInfo {
                        raid: Some(super::contract::wire_raid_ref(view.raid)),
                        heroes: view.heroes.iter().map(ToString::to_string).collect(),
                    })
                    .collect(),
            }),
            ExtraAnswer::TrialSpawner(view) => Answer::TrialSpawner(v1::TrialSpawnerInfo {
                state: view.state.to_owned(),
                ominous: view.ominous,
                cooldown_length: view.cooldown_length,
                required_player_range: view.required_player_range,
                remaining_cooldown: view.remaining_cooldown,
                tracked_players: view
                    .tracked_players
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                tracked_entities: view
                    .tracked_entities
                    .iter()
                    .map(ToString::to_string)
                    .collect(),
                normal: Some(wire_trial_config(view.normal)),
                ominous_config: Some(wire_trial_config(view.ominous_config)),
            }),
            ExtraAnswer::SpectatorTarget(target) => Answer::SpectatorTarget(v1::OptionalEntity {
                entity: target.map(|entity| entity.0),
            }),
            ExtraAnswer::PlayerNames {
                display_name,
                tab_list_name,
            } => Answer::PlayerNames(v1::PlayerNames {
                display_name,
                tab_list_name,
            }),
            ExtraAnswer::DamageState(state) => Answer::DamageState(v1::DamageState {
                no_damage_ticks: state.no_damage_ticks,
                max_no_damage_ticks: state.max_no_damage_ticks,
                last_damage: state.last_damage,
                collidable: state.collidable,
            }),
            ExtraAnswer::Flag(flag) => Answer::Flag(flag),
            ExtraAnswer::WorldInfo(info) => Answer::WorldInfo(v1::WorldInfo {
                min_height: info.min_height,
                max_height: info.max_height,
                sea_level: info.sea_level,
                weather_duration: info.weather_duration,
                thunder_duration: info.thunder_duration,
                clear_weather_duration: info.clear_weather_duration,
                border: Some(v1::BorderInfo {
                    center_x: info.border.center.0,
                    center_z: info.border.center.1,
                    size: info.border.size,
                    damage_amount: info.border.damage_amount,
                    damage_buffer: info.border.damage_buffer,
                    warning_distance: info.border.warning_distance,
                    warning_time_ticks: info.border.warning_time,
                }),
            }),
            ExtraAnswer::ServerConfig(config) => Answer::ServerConfig(v1::ServerConfig {
                view_distance: config.view_distance,
                simulation_distance: config.simulation_distance,
                motd: config.motd,
                allow_flight: config.allow_flight,
                allow_nether: config.allow_nether,
                allow_end: config.allow_end,
                default_game_mode: player::wire_game_mode(config.default_game_mode) as i32,
                spawn_radius: config.spawn_radius,
                hardcore: config.hardcore,
                port: config.port,
            }),
            ExtraAnswer::ChunkTickets(chunks) => Answer::ChunkTickets(v1::TicketList {
                chunks: chunks
                    .into_iter()
                    .map(|pos| v1::ChunkCoords { x: pos.x, z: pos.z })
                    .collect(),
            }),
            ExtraAnswer::Chunk {
                pos,
                loaded,
                force_loaded,
            } => Answer::Chunk(v1::ChunkInfo {
                x: pos.x,
                z: pos.z,
                loaded,
                force_loaded,
            }),
        }),
    }
}

#[cfg(test)]
mod tests {
    use rspigot_plugin_protocol::v1::{PlayerExtra, world_order};

    use super::*;

    const PLAYER: &str = "00000000-0000-0000-0000-000000000001";

    fn extra(order: player_extra::Order) -> v1::PlayerExtra {
        PlayerExtra { order: Some(order) }
    }

    #[test]
    fn border_lightning_and_chunk_orders_reach_the_core_types() {
        let resize = v1::WorldBorderOrder {
            change: Some(world_border_order::Change::Resize(v1::BorderResize {
                size: 50.0,
                ticks: 40,
            })),
        };
        assert_eq!(
            border(resize).unwrap(),
            WorldAction::Border(BorderOrder::Resize {
                size: 50.0,
                ticks: 40
            })
        );
        let strike = v1::StrikeLightning {
            position: Some(v1::Vec3 {
                x: 1.0,
                y: 2.0,
                z: 3.0,
            }),
            effect_only: true,
        };
        assert!(matches!(
            lightning(strike).unwrap(),
            WorldAction::StrikeLightning {
                effect_only: true,
                ..
            }
        ));
        let regenerate = v1::ChunkOrder {
            order: Some(chunk_order::Order::Regenerate(v1::ChunkCoords {
                x: -2,
                z: 5,
            })),
        };
        assert_eq!(
            chunk(regenerate).unwrap(),
            WorldAction::Chunk(ChunkOrder::Regenerate(ChunkPos::new(-2, 5)))
        );
    }

    #[test]
    fn client_side_changes_convert_and_a_bad_pack_id_is_malformed() {
        use rspigot_core::plugins::{BlockState, ClientChange, ItemSpec};
        use rspigot_domain::BlockPos;

        let stone = v1::BlockState {
            block: "minecraft:stone".to_owned(),
            properties: Vec::new(),
        };
        assert_eq!(
            player_action(extra(player_extra::Order::SendBlockChanges(
                v1::ClientBlocks {
                    changes: vec![v1::ClientBlock {
                        pos: Some(v1::BlockPos { x: 1, y: 2, z: 3 }),
                        state: Some(stone.clone()),
                    }]
                }
            )))
            .unwrap(),
            PlayerAction::Client(ClientChange::Blocks(vec![(
                BlockPos::new(1, 2, 3),
                BlockState {
                    kind: "minecraft:stone".to_owned(),
                    properties: Vec::new(),
                }
            )]))
        );
        assert!(
            player_action(extra(player_extra::Order::SendBlockChanges(
                v1::ClientBlocks {
                    changes: vec![v1::ClientBlock {
                        pos: None,
                        state: Some(stone),
                    }]
                }
            )))
            .is_err()
        );
        assert_eq!(
            player_action(extra(player_extra::Order::SendEquipmentChange(
                v1::ClientEquipment {
                    entity: 4,
                    slots: vec![v1::EquipmentEdit {
                        slot: "head".to_owned(),
                        item: Some(v1::Item {
                            key: "minecraft:stick".to_owned(),
                            count: 1,
                            ..Default::default()
                        }),
                    }],
                }
            )))
            .unwrap(),
            PlayerAction::Client(ClientChange::Equipment {
                entity: EntityId(4),
                slots: vec![("head".to_owned(), Some(ItemSpec::of("minecraft:stick", 1)))],
            })
        );
        let offer = |id: &str| v1::PackOffer {
            id: id.to_owned(),
            url: "https://x.org/p.zip".to_owned(),
            hash: "h".to_owned(),
            required: true,
            prompt: Some("p".to_owned()),
        };
        assert!(
            player_action(extra(player_extra::Order::SendResourcePack(offer("nope")))).is_err()
        );
        assert!(matches!(
            player_action(extra(player_extra::Order::SendResourcePack(offer(
                "00000000-0000-0000-0000-000000000009"
            ))))
            .unwrap(),
            PlayerAction::Client(ClientChange::ResourcePack { required: true, .. })
        ));
        assert_eq!(
            player_action(extra(player_extra::Order::RemoveResourcePack(
                v1::PackRemoval { id: None }
            )))
            .unwrap(),
            PlayerAction::Client(ClientChange::RemoveResourcePack(None))
        );
        assert!(
            player_action(extra(player_extra::Order::RemoveResourcePack(
                v1::PackRemoval {
                    id: Some("nope".to_owned())
                }
            )))
            .is_err()
        );
    }

    #[test]
    fn an_empty_extra_order_is_malformed_and_a_missing_position_too() {
        assert!(player_action(PlayerExtra { order: None }).is_err());
        assert!(lightning(v1::StrikeLightning::default()).is_err());
        assert!(
            player_action(extra(player_extra::Order::Statistic(v1::StatisticChange {
                kind: "minecraft:mined".to_owned(),
                key: "minecraft:stone".to_owned(),
                amount: 1,
                mode: 0,
            })))
            .is_err()
        );
    }

    #[test]
    fn player_orders_reach_the_core_types() {
        let action = player_action(extra(player_extra::Order::Statistic(v1::StatisticChange {
            kind: "minecraft:mined".to_owned(),
            key: "minecraft:stone".to_owned(),
            amount: 4,
            mode: v1::StatisticMode::Decrement as i32,
        })))
        .unwrap();
        assert_eq!(
            action,
            PlayerAction::Statistic {
                kind: "minecraft:mined".to_owned(),
                key: "minecraft:stone".to_owned(),
                amount: 4,
                mode: StatisticMode::Decrement,
            }
        );
        let action = player_action(extra(player_extra::Order::SetPlayerWeather(
            v1::Weather::Rain as i32,
        )))
        .unwrap();
        assert_eq!(action, PlayerAction::SetWeather(Weather::Rain));
    }

    #[test]
    fn the_world_and_server_reads_survive_the_conversion() {
        let asked = question(v1::ExtraQuestion {
            query: Some(extra_question::Query::Height(v1::HeightQuery {
                x: 5,
                z: -6,
                heightmap: v1::Heightmap::OceanFloor as i32,
            })),
        })
        .unwrap();
        assert_eq!(
            asked,
            ExtraQuestion::Height {
                x: 5,
                z: -6,
                kind: HeightmapKind::OceanFloor
            }
        );
        assert!(
            question(v1::ExtraQuestion {
                query: Some(extra_question::Query::Height(v1::HeightQuery::default())),
            })
            .is_err()
        );
        for (query, expected) in [
            (
                extra_question::Query::WorldInfo(v1::Empty {}),
                ExtraQuestion::WorldInfo,
            ),
            (
                extra_question::Query::ServerConfig(v1::Empty {}),
                ExtraQuestion::ServerConfig,
            ),
            (
                extra_question::Query::ChunkTickets(v1::Empty {}),
                ExtraQuestion::ChunkTickets,
            ),
        ] {
            assert_eq!(
                question(v1::ExtraQuestion { query: Some(query) }).unwrap(),
                expected
            );
        }
        let tickets = wire_answer(ExtraAnswer::ChunkTickets(vec![ChunkPos::new(2, -3)]));
        assert_eq!(
            tickets.answer,
            Some(extra_answer::Answer::ChunkTickets(v1::TicketList {
                chunks: vec![v1::ChunkCoords { x: 2, z: -3 }]
            }))
        );
        let world_orders = [
            (
                world_order::Order::SetWeatherDuration(100),
                WorldAction::SetWeatherDuration(100),
            ),
            (
                world_order::Order::AddChunkTicket(v1::ChunkCoords { x: 1, z: 2 }),
                WorldAction::AddChunkTicket(ChunkPos::new(1, 2)),
            ),
            (
                world_order::Order::RemoveChunkTickets(v1::Empty {}),
                WorldAction::RemoveChunkTickets,
            ),
        ];
        for (wire, expected) in world_orders {
            let converted =
                super::super::world::order(v1::WorldOrder { order: Some(wire) }).unwrap();
            assert_eq!(
                converted,
                rspigot_core::plugins::Order::World(rspigot_core::plugins::WorldOrder::Action(
                    expected
                ))
            );
        }
    }

    #[test]
    fn the_player_and_living_reads_and_orders_survive_the_conversion() {
        assert_eq!(
            player_action(extra(player_extra::Order::SetSpectatorTarget(
                v1::OptionalEntity { entity: Some(9) }
            )))
            .unwrap(),
            PlayerAction::SetSpectatorTarget(Some(EntityId(9)))
        );
        assert_eq!(
            player_action(extra(player_extra::Order::OpenSign(v1::SignOpen {
                pos: Some(v1::BlockPos { x: 1, y: 2, z: 3 }),
                front: true,
            })))
            .unwrap(),
            PlayerAction::OpenSign {
                pos: rspigot_domain::BlockPos::new(1, 2, 3),
                front: true
            }
        );
        assert!(
            player_action(extra(
                player_extra::Order::OpenSign(v1::SignOpen::default())
            ))
            .is_err()
        );
        assert_eq!(
            player_action(extra(player_extra::Order::Sleep(v1::ForcedSleep {
                bed: Some(v1::BlockPos { x: 4, y: 5, z: 6 }),
                force: true,
            })))
            .unwrap(),
            PlayerAction::Sleep {
                bed: rspigot_domain::BlockPos::new(4, 5, 6),
                force: true
            }
        );
        assert_eq!(
            player_action(extra(player_extra::Order::WakeUp(true))).unwrap(),
            PlayerAction::WakeUp { set_spawn: true }
        );
        assert_eq!(
            player_action(extra(player_extra::Order::SetTabListName(
                v1::OptionalText { text: None }
            )))
            .unwrap(),
            PlayerAction::SetTabListName(None)
        );
        assert_eq!(
            player_action(extra(player_extra::Order::SetDisplayName(
                v1::OptionalText {
                    text: Some("Boss".to_owned())
                }
            )))
            .unwrap(),
            PlayerAction::SetDisplayName(Some("Boss".to_owned()))
        );
        assert_eq!(
            question(v1::ExtraQuestion {
                query: Some(extra_question::Query::LineOfSight(v1::EntitySight {
                    from: 1,
                    to: 2
                })),
            })
            .unwrap(),
            ExtraQuestion::LineOfSight {
                from: EntityId(1),
                to: EntityId(2)
            }
        );
        assert_eq!(
            question(v1::ExtraQuestion {
                query: Some(extra_question::Query::DamageState(7)),
            })
            .unwrap(),
            ExtraQuestion::DamageState(EntityId(7))
        );
        assert!(
            question(v1::ExtraQuestion {
                query: Some(extra_question::Query::SpectatorTarget("nobody".to_owned())),
            })
            .is_err()
        );
        let state = wire_answer(ExtraAnswer::DamageState(
            rspigot_core::plugins::DamageStateView {
                no_damage_ticks: 3,
                max_no_damage_ticks: 20,
                last_damage: 2.5,
                collidable: false,
            },
        ));
        assert_eq!(
            state.answer,
            Some(extra_answer::Answer::DamageState(v1::DamageState {
                no_damage_ticks: 3,
                max_no_damage_ticks: 20,
                last_damage: 2.5,
                collidable: false,
            }))
        );
        assert_eq!(
            wire_answer(ExtraAnswer::Flag(true)).answer,
            Some(extra_answer::Answer::Flag(true))
        );
        assert_eq!(
            wire_answer(ExtraAnswer::SpectatorTarget(None)).answer,
            Some(extra_answer::Answer::SpectatorTarget(v1::OptionalEntity {
                entity: None
            }))
        );
    }

    #[test]
    fn the_offline_raid_and_trial_reads_and_orders_survive_the_conversion() {
        let uuid = uuid::Uuid::from_u128(5);
        assert_eq!(
            question(v1::ExtraQuestion {
                query: Some(extra_question::Query::OfflinePlayer(uuid.to_string())),
            })
            .unwrap(),
            ExtraQuestion::OfflinePlayer(uuid)
        );
        assert!(
            question(v1::ExtraQuestion {
                query: Some(extra_question::Query::OfflinePlayer("nope".to_owned())),
            })
            .is_err()
        );
        assert_eq!(
            question(v1::ExtraQuestion {
                query: Some(extra_question::Query::TrialSpawner(v1::BlockPos {
                    x: 1,
                    y: 2,
                    z: 3
                })),
            })
            .unwrap(),
            ExtraQuestion::TrialSpawner(rspigot_domain::BlockPos::new(1, 2, 3))
        );
        let info = wire_answer(ExtraAnswer::OfflinePlayer(
            rspigot_core::plugins::OfflineView {
                uuid,
                name: Some("Alex".to_owned()),
                first_played_ms: 10,
                last_played_ms: 20,
                has_played_before: true,
                online: false,
            },
        ));
        assert_eq!(
            info.answer,
            Some(extra_answer::Answer::OfflinePlayer(v1::OfflineInfo {
                uuid: uuid.to_string(),
                name: Some("Alex".to_owned()),
                first_played_ms: 10,
                last_played_ms: 20,
                has_played_before: true,
                online: false,
            }))
        );
        let converted = |wire: world_order::Order| {
            super::super::world::order(v1::WorldOrder { order: Some(wire) }).unwrap()
        };
        assert_eq!(
            converted(world_order::Order::SetRaidOmenLevel(v1::RaidOmenLevel {
                raid: 2,
                level: 3
            })),
            rspigot_core::plugins::Order::World(rspigot_core::plugins::WorldOrder::Action(
                WorldAction::SetRaidOmenLevel { raid: 2, level: 3 }
            ))
        );
        assert_eq!(
            converted(world_order::Order::EditTrialSpawner(v1::TrialSpawnerEdit {
                pos: Some(v1::BlockPos { x: 1, y: 2, z: 3 }),
                cooldown_length: Some(9),
                required_player_range: None,
            })),
            rspigot_core::plugins::Order::World(rspigot_core::plugins::WorldOrder::Action(
                WorldAction::EditTrialSpawner {
                    pos: rspigot_domain::BlockPos::new(1, 2, 3),
                    cooldown_length: Some(9),
                    required_player_range: None,
                }
            ))
        );
    }

    #[test]
    fn questions_and_answers_survive_the_conversion() {
        let asked = question(v1::ExtraQuestion {
            query: Some(extra_question::Query::Chunk(v1::ChunkQuery {
                x: 1,
                z: 2,
                load: true,
            })),
        })
        .unwrap();
        assert_eq!(
            asked,
            ExtraQuestion::Chunk {
                pos: ChunkPos::new(1, 2),
                load: true
            }
        );
        assert!(
            question(v1::ExtraQuestion {
                query: Some(extra_question::Query::BedSpawn("nobody".to_owned())),
            })
            .is_err()
        );
        assert!(
            question(v1::ExtraQuestion {
                query: Some(extra_question::Query::CompassTarget(PLAYER.to_owned())),
            })
            .is_ok()
        );

        let clock = wire_answer(ExtraAnswer::Clock {
            time: Some((6000, false)),
            weather: Some(Weather::Thunder),
        });
        assert_eq!(
            clock.answer,
            Some(extra_answer::Answer::Clock(v1::PlayerClock {
                time: Some(v1::PlayerTime {
                    time: 6000,
                    relative: false
                }),
                weather: Some(v1::Weather::Thunder as i32),
            }))
        );
        let bed = wire_answer(ExtraAnswer::BedSpawn(Some(BedSpawn {
            pos: rspigot_domain::BlockPos::new(1, 2, 3),
            world: "minecraft:overworld".to_owned(),
            yaw: 45.0,
            force: true,
        })));
        assert!(matches!(
            bed.answer,
            Some(extra_answer::Answer::BedSpawn(v1::BedSpawnInfo { spawn: Some(spawn) }))
                if spawn.force && spawn.yaw == 45.0
        ));
    }
}
