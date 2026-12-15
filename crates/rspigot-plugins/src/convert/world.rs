use rspigot_core::commands::Weather;
use rspigot_core::config::RuleValue;
use rspigot_core::plugins::{BlockPlacement, GameRule, Order, WorldAction, WorldOrder, WorldState};
use rspigot_domain::ChunkPos;
use rspigot_domain::world::Difficulty;
use rspigot_plugin_protocol::v1::{self, world_order::Order as Wire};

use super::Malformed;
use super::shared::{self, required};

pub(super) fn order(order: v1::WorldOrder) -> Result<Order, Malformed> {
    let order = match required(order.order)? {
        Wire::SetTime(time) => WorldOrder::SetTime(time),
        Wire::SetWeather(value) => WorldOrder::SetWeather(weather(value)?),
        Wire::SetDifficulty(value) => WorldOrder::SetDifficulty(difficulty(value)?),
        Wire::SetSpawn(pos) => WorldOrder::SetSpawn(shared::block_pos(pos)),
        Wire::SetPvp(pvp) => WorldOrder::SetPvp(pvp),
        Wire::SetGameRule(v1::SetGameRule {
            rule,
            value,
            number,
        }) => WorldOrder::SetGameRule(
            game_rule(rule)?,
            number.map_or(RuleValue::Flag(value), RuleValue::Number),
        ),
        Wire::Save(_) => WorldOrder::Save,
        Wire::PlaySound(sound) => WorldOrder::PlaySound {
            position: shared::vec3(required(sound.position)?),
            sound: shared::sound(sound),
        },
        Wire::SpawnParticle(particle) => WorldOrder::SpawnParticle(shared::particle(particle)?),
        Wire::Explode(v1::Explode {
            position,
            power,
            breaks_blocks,
        }) => WorldOrder::Explode {
            position: shared::vec3(required(position)?),
            power,
            breaks_blocks,
        },
        Wire::DeleteWorld(v1::DeleteWorld { files }) => WorldOrder::Delete { files },
        Wire::Border(border) => WorldOrder::Action(super::extras::border(border)?),
        Wire::StrikeLightning(strike) => WorldOrder::Action(super::extras::lightning(strike)?),
        Wire::Chunk(chunk) => WorldOrder::Action(super::extras::chunk(chunk)?),
        Wire::Object(object) => WorldOrder::Object(super::objects::world_order(object)?),
        Wire::SetBlocks(batch) => WorldOrder::SetBlocks(placements(batch)?),
        Wire::SetWeatherDuration(ticks) => {
            WorldOrder::Action(WorldAction::SetWeatherDuration(ticks))
        }
        Wire::SetThunderDuration(ticks) => {
            WorldOrder::Action(WorldAction::SetThunderDuration(ticks))
        }
        Wire::SetClearWeatherDuration(ticks) => {
            WorldOrder::Action(WorldAction::SetClearWeatherDuration(ticks))
        }
        Wire::SetRaidOmenLevel(order) => WorldOrder::Action(WorldAction::SetRaidOmenLevel {
            raid: order.raid,
            level: order.level,
        }),
        Wire::EditTrialSpawner(edit) => WorldOrder::Action(WorldAction::EditTrialSpawner {
            pos: shared::block_pos(required(edit.pos)?),
            cooldown_length: edit.cooldown_length,
            required_player_range: edit.required_player_range,
        }),
        Wire::AddChunkTicket(at) => {
            WorldOrder::Action(WorldAction::AddChunkTicket(ChunkPos::new(at.x, at.z)))
        }
        Wire::RemoveChunkTicket(at) => {
            WorldOrder::Action(WorldAction::RemoveChunkTicket(ChunkPos::new(at.x, at.z)))
        }
        Wire::RemoveChunkTickets(_) => WorldOrder::Action(WorldAction::RemoveChunkTickets),
    };
    Ok(Order::World(order))
}

fn placements(batch: v1::SetBlocks) -> Result<Vec<BlockPlacement>, Malformed> {
    batch
        .placements
        .into_iter()
        .map(|placement| {
            let block = required(placement.block)?;
            Ok(BlockPlacement {
                pos: shared::block_pos(required(placement.pos)?),
                kind: block.block,
                properties: block
                    .properties
                    .into_iter()
                    .map(|property| (property.name, property.value))
                    .collect(),
            })
        })
        .collect()
}

pub(super) fn wire_state(state: WorldState) -> v1::WorldState {
    v1::WorldState {
        name: state.name,
        uuid: state.uuid.map(|uuid| uuid.hyphenated().to_string()),
        seed: state.seed,
        day_time: state.day_time,
        game_time: state.game_time,
        raining: state.raining,
        thundering: state.thundering,
        difficulty: wire_difficulty(state.difficulty) as i32,
        spawn: Some(shared::wire_block_pos(state.spawn)),
        pvp: state.pvp,
        rules: state
            .rules
            .into_iter()
            .map(|(rule, value)| match value {
                RuleValue::Flag(value) => v1::GameRuleValue {
                    rule: wire_game_rule(rule) as i32,
                    value,
                    number: None,
                },
                RuleValue::Number(number) => v1::GameRuleValue {
                    rule: wire_game_rule(rule) as i32,
                    value: false,
                    number: Some(number),
                },
            })
            .collect(),
        key: state.key.to_string(),
        persist: Some(state.persist),
    }
}

pub(super) fn wire_list(states: Vec<WorldState>) -> v1::WorldList {
    v1::WorldList {
        worlds: states.into_iter().map(wire_state).collect(),
    }
}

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

fn difficulty(value: i32) -> Result<Difficulty, Malformed> {
    match v1::Difficulty::try_from(value) {
        Ok(v1::Difficulty::Peaceful) => Ok(Difficulty::Peaceful),
        Ok(v1::Difficulty::Easy) => Ok(Difficulty::Easy),
        Ok(v1::Difficulty::Normal) => Ok(Difficulty::Normal),
        Ok(v1::Difficulty::Hard) => Ok(Difficulty::Hard),
        Ok(v1::Difficulty::Unspecified) | Err(_) => Err(Malformed::Enum {
            field: "difficulty",
            value,
        }),
    }
}

const fn wire_difficulty(difficulty: Difficulty) -> v1::Difficulty {
    match difficulty {
        Difficulty::Peaceful => v1::Difficulty::Peaceful,
        Difficulty::Easy => v1::Difficulty::Easy,
        Difficulty::Normal => v1::Difficulty::Normal,
        Difficulty::Hard => v1::Difficulty::Hard,
    }
}

macro_rules! game_rule_conversions {
    ($($name:ident),+ $(,)?) => {
        fn game_rule(value: i32) -> Result<GameRule, Malformed> {
            match v1::GameRule::try_from(value) {
                $(Ok(v1::GameRule::$name) => Ok(GameRule::$name),)+
                Ok(v1::GameRule::Unspecified) | Err(_) => Err(Malformed::Enum {
                    field: "game_rule",
                    value,
                }),
            }
        }

        const fn wire_game_rule(rule: GameRule) -> v1::GameRule {
            match rule {
                $(GameRule::$name => v1::GameRule::$name,)+
            }
        }
    };
}

game_rule_conversions!(
    DaylightCycle,
    NaturalRegeneration,
    KeepInventory,
    ShowDeathMessages,
    ImmediateRespawn,
    FallDamage,
    MobDrops,
    MobGriefing,
    MobExplosionDropDecay,
    BlockDrops,
    UniversalAnger,
    AdvanceWeather,
    AllowEnteringNetherUsingPortals,
    BlockExplosionDropDecay,
    CommandBlockOutput,
    CommandBlocksWork,
    DrowningDamage,
    ElytraMovementCheck,
    EnderPearlsVanishOnDeath,
    EntityDrops,
    FireDamage,
    FireSpreadRadiusAroundPlayer,
    ForgiveDeadPlayers,
    FreezeDamage,
    GlobalSoundEvents,
    LavaSourceConversion,
    LimitedCrafting,
    LocatorBar,
    LogAdminCommands,
    MaxBlockModifications,
    MaxCommandForks,
    MaxCommandSequenceLength,
    MaxEntityCramming,
    MaxMinecartSpeed,
    MaxSnowAccumulationHeight,
    PlayerMovementCheck,
    PlayersNetherPortalCreativeDelay,
    PlayersNetherPortalDefaultDelay,
    PlayersSleepingPercentage,
    ProjectilesCanBreakBlocks,
    Pvp,
    Raids,
    RandomTickSpeed,
    ReducedDebugInfo,
    RespawnRadius,
    SendCommandFeedback,
    ShowAdvancementMessages,
    SpawnMobs,
    SpawnMonsters,
    SpawnPatrols,
    SpawnPhantoms,
    SpawnWanderingTraders,
    SpawnWardens,
    SpawnerBlocksWork,
    SpectatorsGenerateChunks,
    SpreadVines,
    TntExplodes,
    TntExplosionDropDecay,
    WaterSourceConversion,
);

#[cfg(test)]
mod tests {
    use rspigot_core::commands::Weather;
    use rspigot_core::plugins::{
        Answer, FromPlugin, GameRule, Order, Question, SoundSpec, ToPlugin, WorldOrder, WorldState,
    };
    use rspigot_domain::world::Difficulty;
    use rspigot_domain::{BlockPos, Identifier, Vec3};
    use rspigot_plugin_protocol::v1::{self, answer, world_order};
    use uuid::Uuid;

    use super::*;
    use crate::convert::{Malformed, from_plugin, question, to_plugin};

    fn convert(order: Option<world_order::Order>) -> Result<WorldOrder, Malformed> {
        let converted = from_plugin(
            v1::FromPlugin {
                body: Some(from_plugin::Body::World(v1::WorldOrder { order })),
                origin: None,
                request: None,
                in_world: None,
            },
            &mut Vec::new(),
        )?;
        let FromPlugin::Order(Order::World(order)) = converted else {
            panic!("expected a world order");
        };
        Ok(order)
    }

    fn wire_vec3(x: f64, y: f64, z: f64) -> v1::Vec3 {
        v1::Vec3 { x, y, z }
    }

    fn state() -> WorldState {
        WorldState {
            name: "world".into(),
            uuid: None,
            seed: 42,
            day_time: 6000,
            game_time: 12000,
            raining: true,
            thundering: false,
            difficulty: Difficulty::Hard,
            spawn: BlockPos::new(5, 64, -5),
            pvp: false,
            rules: vec![
                (GameRule::DaylightCycle, RuleValue::Flag(false)),
                (GameRule::KeepInventory, RuleValue::Flag(true)),
                (GameRule::RandomTickSpeed, RuleValue::Number(3)),
            ],
            key: Identifier::minecraft("overworld"),
            persist: true,
        }
    }

    #[test]
    fn a_batch_of_placements_converts_in_order() {
        let wire = |x: i32, block: &str| v1::BlockPlacement {
            pos: Some(v1::BlockPos { x, y: 70, z: 2 }),
            block: Some(v1::SetBlockWith {
                block: block.to_owned(),
                properties: vec![v1::Property {
                    name: "waterlogged".to_owned(),
                    value: "true".to_owned(),
                }],
            }),
        };
        assert_eq!(
            convert(Some(world_order::Order::SetBlocks(v1::SetBlocks {
                placements: vec![wire(1, "minecraft:stone"), wire(2, "minecraft:dirt")],
            })))
            .unwrap(),
            WorldOrder::SetBlocks(vec![
                BlockPlacement {
                    pos: BlockPos::new(1, 70, 2),
                    kind: "minecraft:stone".to_owned(),
                    properties: vec![("waterlogged".to_owned(), "true".to_owned())],
                },
                BlockPlacement {
                    pos: BlockPos::new(2, 70, 2),
                    kind: "minecraft:dirt".to_owned(),
                    properties: vec![("waterlogged".to_owned(), "true".to_owned())],
                },
            ])
        );
        assert!(
            convert(Some(world_order::Order::SetBlocks(v1::SetBlocks {
                placements: vec![v1::BlockPlacement {
                    pos: None,
                    block: None
                }],
            })))
            .is_err()
        );
    }

    #[test]
    fn world_orders_and_state_convert() {
        assert_eq!(
            convert(Some(world_order::Order::SetWeather(
                v1::Weather::Thunder as i32
            )))
            .unwrap(),
            WorldOrder::SetWeather(Weather::Thunder)
        );
        assert!(matches!(
            convert(Some(world_order::Order::SetWeather(0))),
            Err(Malformed::Enum {
                field: "weather",
                value: 0
            })
        ));
        assert_eq!(
            convert(Some(world_order::Order::SetDifficulty(
                v1::Difficulty::Peaceful as i32
            )))
            .unwrap(),
            WorldOrder::SetDifficulty(Difficulty::Peaceful)
        );
        assert_eq!(
            convert(Some(world_order::Order::SetGameRule(v1::SetGameRule {
                rule: v1::GameRule::MobGriefing as i32,
                value: false,
                number: None,
            })))
            .unwrap(),
            WorldOrder::SetGameRule(GameRule::MobGriefing, RuleValue::Flag(false))
        );
        assert_eq!(
            convert(Some(world_order::Order::SetGameRule(v1::SetGameRule {
                rule: v1::GameRule::RandomTickSpeed as i32,
                value: false,
                number: Some(10),
            })))
            .unwrap(),
            WorldOrder::SetGameRule(GameRule::RandomTickSpeed, RuleValue::Number(10))
        );
        assert!(matches!(
            convert(Some(world_order::Order::SetGameRule(v1::SetGameRule {
                rule: 99,
                value: true,
                number: None,
            }))),
            Err(Malformed::Enum {
                field: "game_rule",
                value: 99
            })
        ));
        assert_eq!(
            convert(Some(world_order::Order::PlaySound(v1::Sound {
                key: "minecraft:entity.cow.hurt".into(),
                volume: 0.5,
                pitch: 1.5,
                position: Some(wire_vec3(1.0, 64.0, -2.0)),
            })))
            .unwrap(),
            WorldOrder::PlaySound {
                sound: SoundSpec {
                    key: "minecraft:entity.cow.hurt".into(),
                    volume: 0.5,
                    pitch: 1.5,
                },
                position: Vec3::new(1.0, 64.0, -2.0),
            }
        );
        assert!(matches!(
            convert(Some(world_order::Order::PlaySound(v1::Sound {
                key: "minecraft:entity.cow.hurt".into(),
                volume: 1.0,
                pitch: 1.0,
                position: None,
            }))),
            Err(Malformed::Empty)
        ));
        assert_eq!(
            convert(Some(world_order::Order::Explode(v1::Explode {
                position: Some(wire_vec3(3.5, 64.5, 3.5)),
                power: 4.0,
                breaks_blocks: true,
            })))
            .unwrap(),
            WorldOrder::Explode {
                position: Vec3::new(3.5, 64.5, 3.5),
                power: 4.0,
                breaks_blocks: true,
            }
        );
        assert_eq!(
            convert(Some(world_order::Order::SetSpawn(v1::BlockPos {
                x: 5,
                y: 64,
                z: -5
            })))
            .unwrap(),
            WorldOrder::SetSpawn(BlockPos::new(5, 64, -5))
        );
        assert!(matches!(convert(None), Err(Malformed::Empty)));

        let wire = v1::WorldState {
            name: "world".into(),
            uuid: None,
            seed: 42,
            day_time: 6000,
            game_time: 12000,
            raining: true,
            thundering: false,
            difficulty: v1::Difficulty::Hard as i32,
            spawn: Some(v1::BlockPos { x: 5, y: 64, z: -5 }),
            pvp: false,
            rules: vec![
                v1::GameRuleValue {
                    rule: v1::GameRule::DaylightCycle as i32,
                    value: false,
                    number: None,
                },
                v1::GameRuleValue {
                    rule: v1::GameRule::KeepInventory as i32,
                    value: true,
                    number: None,
                },
                v1::GameRuleValue {
                    rule: v1::GameRule::RandomTickSpeed as i32,
                    value: false,
                    number: Some(3),
                },
            ],
            key: "minecraft:overworld".into(),
            persist: Some(true),
        };
        assert_eq!(wire_state(state()), wire);
        assert_eq!(
            wire_state(WorldState {
                persist: false,
                ..state()
            })
            .persist,
            Some(false)
        );
        let named = WorldState {
            uuid: Some(Uuid::from_u128(7)),
            ..state()
        };
        assert_eq!(
            wire_state(named).uuid.as_deref(),
            Some("00000000-0000-0000-0000-000000000007")
        );

        let asked = from_plugin(
            v1::FromPlugin {
                body: Some(from_plugin::Body::Question(v1::Question {
                    request: 4,
                    question: Some(question::Question::World(v1::Empty {})),
                })),
                origin: None,
                request: None,
                in_world: None,
            },
            &mut Vec::new(),
        );
        assert_eq!(
            asked.unwrap(),
            FromPlugin::Question {
                request: 4,
                question: Question::World
            }
        );
        let answered = to_plugin(ToPlugin::Answer {
            request: 4,
            answer: Answer::World(state()),
        });
        assert_eq!(
            answered.body,
            Some(to_plugin::Body::Answer(v1::Answer {
                request: 4,
                body: Some(answer::Body::World(wire)),
            }))
        );
    }

    #[test]
    fn every_game_rule_survives_both_conversions() {
        assert_eq!(GameRule::ALL.len(), 59);
        for rule in GameRule::ALL {
            let wire = wire_game_rule(rule);
            assert_ne!(wire, v1::GameRule::Unspecified);
            assert_eq!(game_rule(wire as i32).unwrap(), rule);
        }
        let mut wires: Vec<_> = GameRule::ALL
            .iter()
            .map(|&rule| wire_game_rule(rule) as i32)
            .collect();
        wires.sort_unstable();
        assert_eq!(wires, (1..=59).collect::<Vec<_>>());
    }

    #[test]
    fn the_world_list_converts_with_keys() {
        let asked = from_plugin(
            v1::FromPlugin {
                body: Some(from_plugin::Body::Question(v1::Question {
                    request: 5,
                    question: Some(question::Question::Worlds(v1::Empty {})),
                })),
                origin: None,
                request: None,
                in_world: None,
            },
            &mut Vec::new(),
        );
        assert_eq!(
            asked.unwrap(),
            FromPlugin::Question {
                request: 5,
                question: Question::Worlds
            }
        );
        let answered = to_plugin(ToPlugin::Answer {
            request: 5,
            answer: Answer::Worlds(vec![state()]),
        });
        let Some(to_plugin::Body::Answer(v1::Answer {
            body: Some(answer::Body::Worlds(list)),
            ..
        })) = answered.body
        else {
            panic!("expected the world list");
        };
        assert_eq!(list.worlds.len(), 1);
        assert_eq!(list.worlds[0].key, "minecraft:overworld");
        assert_eq!(list.worlds[0].name, "world");
    }
}
