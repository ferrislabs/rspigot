use rspigot_domain::particle::{ParticleData, VibrationTarget};
use rspigot_domain::{BlockPos, EntityId, Vec3};
use rspigot_nbt::{Compound, Tag};
use uuid::Uuid;

pub(super) fn snbt_options(
    kind: &str,
    options: &Compound,
    resolve_entity: impl Fn(Uuid) -> Option<EntityId>,
) -> Result<ParticleData, String> {
    match kind {
        "minecraft:dust_color_transition" => dust_transition(options),
        "minecraft:entity_effect" | "minecraft:tinted_leaves" | "minecraft:flash" => color(options),
        "minecraft:effect" | "minecraft:instant_effect" => spell(options),
        "minecraft:dragon_breath" => power(options),
        "minecraft:sculk_charge" => sculk_charge(options),
        "minecraft:shriek" => shriek(options),
        "minecraft:vibration" => vibration(options, resolve_entity),
        "minecraft:trail" => trail(options),
        "minecraft:geyser" | "minecraft:geyser_plume" => geyser(options),
        "minecraft:geyser_base" | "minecraft:geyser_poof" => geyser_base(options),
        _ => Err(format!("{kind} takes no options")),
    }
}

pub(super) fn takes_options(kind: &str) -> bool {
    matches!(
        kind,
        "minecraft:dust_color_transition"
            | "minecraft:entity_effect"
            | "minecraft:tinted_leaves"
            | "minecraft:flash"
            | "minecraft:effect"
            | "minecraft:instant_effect"
            | "minecraft:dragon_breath"
            | "minecraft:sculk_charge"
            | "minecraft:shriek"
            | "minecraft:vibration"
            | "minecraft:trail"
            | "minecraft:geyser"
            | "minecraft:geyser_plume"
            | "minecraft:geyser_base"
            | "minecraft:geyser_poof"
    )
}

fn required<'a>(options: &'a Compound, key: &str) -> Result<&'a Tag, String> {
    options
        .get(key)
        .ok_or_else(|| format!("Missing field {key}"))
}

fn channel(value: f64) -> u32 {
    (value.clamp(0.0, 1.0) * 255.0).round() as u32
}

fn floats(tag: &Tag, key: &str, count: usize) -> Result<Vec<f64>, String> {
    let invalid = || format!("Field {key} must be a list of {count} numbers");
    let list = tag.as_list().ok_or_else(invalid)?;
    if list.len() != count {
        return Err(invalid());
    }
    list.iter()
        .map(|entry| entry.as_f64().ok_or_else(invalid))
        .collect()
}

fn rgb(tag: &Tag, key: &str) -> Result<u32, String> {
    if let Some(value) = tag.as_i64() {
        return Ok(value as i32 as u32);
    }
    let values = floats(tag, key, 3)?;
    Ok((channel(values[0]) << 16) | (channel(values[1]) << 8) | channel(values[2]))
}

fn argb(tag: &Tag, key: &str) -> Result<u32, String> {
    if let Some(value) = tag.as_i64() {
        return Ok(value as i32 as u32);
    }
    let values = floats(tag, key, 4)?;
    Ok((channel(values[3]) << 24)
        | (channel(values[0]) << 16)
        | (channel(values[1]) << 8)
        | channel(values[2]))
}

fn float(tag: &Tag, key: &str) -> Result<f32, String> {
    tag.as_f64()
        .map(|value| value as f32)
        .ok_or_else(|| format!("Field {key} must be a number"))
}

fn int(tag: &Tag, key: &str) -> Result<i32, String> {
    tag.as_i64()
        .and_then(|value| i32::try_from(value).ok())
        .ok_or_else(|| format!("Field {key} must be an integer"))
}

fn positive(tag: &Tag, key: &str) -> Result<i32, String> {
    let value = int(tag, key)?;
    if value < 1 {
        return Err(format!("Field {key} must be positive"));
    }
    Ok(value)
}

fn dust_transition(options: &Compound) -> Result<ParticleData, String> {
    let from = rgb(required(options, "from_color")?, "from_color")?;
    let to = rgb(required(options, "to_color")?, "to_color")?;
    let scale = float(required(options, "scale")?, "scale")?;
    if !(0.01..=4.0).contains(&scale) {
        return Err("Field scale must be between 0.01 and 4.0".to_owned());
    }
    Ok(ParticleData::DustTransition { from, to, scale })
}

fn color(options: &Compound) -> Result<ParticleData, String> {
    argb(required(options, "color")?, "color").map(ParticleData::Color)
}

fn spell(options: &Compound) -> Result<ParticleData, String> {
    let color = match options.get("color") {
        Some(tag) => rgb(tag, "color")?,
        None => u32::MAX,
    };
    let power = match options.get("power") {
        Some(tag) => float(tag, "power")?,
        None => 1.0,
    };
    Ok(ParticleData::Spell { color, power })
}

fn power(options: &Compound) -> Result<ParticleData, String> {
    match options.get("power") {
        Some(tag) => float(tag, "power").map(ParticleData::Power),
        None => Ok(ParticleData::Power(1.0)),
    }
}

fn sculk_charge(options: &Compound) -> Result<ParticleData, String> {
    float(required(options, "roll")?, "roll").map(ParticleData::SculkCharge)
}

fn shriek(options: &Compound) -> Result<ParticleData, String> {
    int(required(options, "delay")?, "delay").map(ParticleData::Shriek)
}

fn entity_uuid(tag: &Tag) -> Result<Uuid, String> {
    let invalid = || "Field source_entity must be a UUID".to_owned();
    match tag {
        Tag::IntArray(values) if values.len() == 4 => {
            let bits = values
                .iter()
                .fold(0u128, |acc, part| (acc << 32) | u128::from(*part as u32));
            Ok(Uuid::from_u128(bits))
        }
        Tag::String(text) => Uuid::parse_str(text).map_err(|_| invalid()),
        _ => Err(invalid()),
    }
}

fn destination(
    options: &Compound,
    resolve_entity: impl Fn(Uuid) -> Option<EntityId>,
) -> Result<VibrationTarget, String> {
    let source = required(options, "destination")?
        .as_compound()
        .ok_or_else(|| "Field destination must be a compound".to_owned())?;
    let kind = required(source, "type")?
        .as_str()
        .ok_or_else(|| "Field type must be a string".to_owned())?;
    match kind.strip_prefix("minecraft:").unwrap_or(kind) {
        "block" => {
            let values = match required(source, "pos")? {
                Tag::IntArray(values) if values.len() == 3 => values.clone(),
                Tag::List(list) if list.len() == 3 => list
                    .iter()
                    .map(|entry| int(entry, "pos"))
                    .collect::<Result<Vec<_>, _>>()?,
                _ => return Err("Field pos must be three integers".to_owned()),
            };
            Ok(VibrationTarget::Block(BlockPos::new(
                values[0], values[1], values[2],
            )))
        }
        "entity" => {
            let uuid = entity_uuid(required(source, "source_entity")?)?;
            let y_offset = match source.get("y_offset") {
                Some(tag) => float(tag, "y_offset")?,
                None => 0.0,
            };
            let id = resolve_entity(uuid).ok_or_else(|| format!("Unknown entity {uuid}"))?;
            Ok(VibrationTarget::Entity { id, y_offset })
        }
        other => Err(format!("Unknown position source {other}")),
    }
}

fn vibration(
    options: &Compound,
    resolve_entity: impl Fn(Uuid) -> Option<EntityId>,
) -> Result<ParticleData, String> {
    let destination = destination(options, resolve_entity)?;
    let arrival = int(required(options, "arrival_in_ticks")?, "arrival_in_ticks")?;
    Ok(ParticleData::Vibration {
        destination,
        arrival,
    })
}

fn trail(options: &Compound) -> Result<ParticleData, String> {
    let target = floats(required(options, "target")?, "target", 3)?;
    let color = rgb(required(options, "color")?, "color")?;
    let duration = positive(required(options, "duration")?, "duration")?;
    Ok(ParticleData::Trail {
        target: Vec3::new(target[0], target[1], target[2]),
        color,
        duration,
    })
}

fn geyser(options: &Compound) -> Result<ParticleData, String> {
    positive(required(options, "water_blocks")?, "water_blocks")
        .map(|water_blocks| ParticleData::Geyser { water_blocks })
}

fn geyser_base(options: &Compound) -> Result<ParticleData, String> {
    let water_blocks = positive(required(options, "water_blocks")?, "water_blocks")?;
    let burst_impulse_base = float(
        required(options, "burst_impulse_base")?,
        "burst_impulse_base",
    )?;
    Ok(ParticleData::GeyserBase {
        water_blocks,
        burst_impulse_base,
    })
}

#[cfg(test)]
mod tests {
    use rspigot_domain::particle::{ParticleData, VibrationTarget};
    use rspigot_domain::{BlockPos, EntityId, Vec3};
    use uuid::Uuid;

    use super::snbt_options;

    const NO_ENTITY: fn(Uuid) -> Option<EntityId> = |_| None;

    fn parse(kind: &str, snbt: &str) -> Result<ParticleData, String> {
        parse_with(kind, snbt, NO_ENTITY)
    }

    fn parse_with(
        kind: &str,
        snbt: &str,
        resolve: impl Fn(Uuid) -> Option<EntityId>,
    ) -> Result<ParticleData, String> {
        let (compound, _) = rspigot_nbt::parse_compound(snbt).expect("snbt");
        snbt_options(kind, &compound, resolve)
    }

    #[test]
    fn dust_color_transition_reads_float_lists_and_scale() {
        assert_eq!(
            parse(
                "minecraft:dust_color_transition",
                "{from_color:[1.0,0.0,0.0],to_color:[0.0,0.0,1.0],scale:2.0}"
            ),
            Ok(ParticleData::DustTransition {
                from: 0xFF0000,
                to: 0x0000FF,
                scale: 2.0,
            })
        );
        assert_eq!(
            parse(
                "minecraft:dust_color_transition",
                "{from_color:16711680,to_color:255,scale:1.5}"
            ),
            Ok(ParticleData::DustTransition {
                from: 0xFF0000,
                to: 0x0000FF,
                scale: 1.5,
            })
        );
    }

    #[test]
    fn dust_color_transition_refuses_missing_fields_and_out_of_range_scale() {
        assert!(parse("minecraft:dust_color_transition", "{}").is_err());
        assert!(
            parse(
                "minecraft:dust_color_transition",
                "{from_color:1,to_color:2}"
            )
            .is_err()
        );
        assert!(
            parse(
                "minecraft:dust_color_transition",
                "{from_color:1,to_color:2,scale:9.0}"
            )
            .is_err()
        );
    }

    #[test]
    fn color_particles_read_an_integer_or_four_floats() {
        for kind in [
            "minecraft:entity_effect",
            "minecraft:tinted_leaves",
            "minecraft:flash",
        ] {
            assert_eq!(
                parse(kind, "{color:-65536}"),
                Ok(ParticleData::Color(0xFFFF_0000)),
                "{kind}"
            );
            assert_eq!(
                parse(kind, "{color:[1.0,0.0,0.0,0.5]}"),
                Ok(ParticleData::Color(0x80FF_0000)),
                "{kind}"
            );
            assert!(parse(kind, "{}").is_err(), "{kind}");
        }
    }

    #[test]
    fn spell_particles_default_to_white_and_full_power() {
        for kind in ["minecraft:effect", "minecraft:instant_effect"] {
            assert_eq!(
                parse(kind, "{}"),
                Ok(ParticleData::Spell {
                    color: u32::MAX,
                    power: 1.0,
                }),
                "{kind}"
            );
            assert_eq!(
                parse(kind, "{color:[0.0,1.0,0.0],power:0.5f}"),
                Ok(ParticleData::Spell {
                    color: 0x00FF00,
                    power: 0.5,
                }),
                "{kind}"
            );
        }
    }

    #[test]
    fn dragon_breath_power_is_optional() {
        assert_eq!(
            parse("minecraft:dragon_breath", "{}"),
            Ok(ParticleData::Power(1.0))
        );
        assert_eq!(
            parse("minecraft:dragon_breath", "{power:2.5f}"),
            Ok(ParticleData::Power(2.5))
        );
    }

    #[test]
    fn sculk_charge_requires_a_roll() {
        assert_eq!(
            parse("minecraft:sculk_charge", "{roll:0.75f}"),
            Ok(ParticleData::SculkCharge(0.75))
        );
        assert!(parse("minecraft:sculk_charge", "{}").is_err());
    }

    #[test]
    fn shriek_requires_an_integer_delay() {
        assert_eq!(
            parse("minecraft:shriek", "{delay:5}"),
            Ok(ParticleData::Shriek(5))
        );
        assert!(parse("minecraft:shriek", "{}").is_err());
        assert!(parse("minecraft:shriek", "{delay:\"x\"}").is_err());
    }

    #[test]
    fn vibration_reads_block_and_entity_destinations() {
        assert_eq!(
            parse(
                "minecraft:vibration",
                "{destination:{type:\"minecraft:block\",pos:[1,2,3]},arrival_in_ticks:20}"
            ),
            Ok(ParticleData::Vibration {
                destination: VibrationTarget::Block(BlockPos::new(1, 2, 3)),
                arrival: 20,
            })
        );
        let wanted = Uuid::from_u128(0x0000_0001_0000_0002_0000_0003_0000_0004);
        let found = parse_with(
            "minecraft:vibration",
            "{destination:{type:\"entity\",source_entity:[I;1,2,3,4],y_offset:1.5f},arrival_in_ticks:7}",
            |uuid| (uuid == wanted).then_some(EntityId(42)),
        );
        assert_eq!(
            found,
            Ok(ParticleData::Vibration {
                destination: VibrationTarget::Entity {
                    id: EntityId(42),
                    y_offset: 1.5,
                },
                arrival: 7,
            })
        );
    }

    #[test]
    fn vibration_refuses_unknown_entities_and_missing_fields() {
        assert!(
            parse(
                "minecraft:vibration",
                "{destination:{type:\"entity\",source_entity:[I;1,2,3,4]},arrival_in_ticks:7}"
            )
            .is_err()
        );
        assert!(parse("minecraft:vibration", "{arrival_in_ticks:7}").is_err());
        assert!(
            parse(
                "minecraft:vibration",
                "{destination:{type:\"minecraft:block\",pos:[1,2,3]}}"
            )
            .is_err()
        );
        assert!(
            parse(
                "minecraft:vibration",
                "{destination:{type:\"minecraft:nothing\"},arrival_in_ticks:1}"
            )
            .is_err()
        );
    }

    #[test]
    fn trail_reads_target_color_and_positive_duration() {
        assert_eq!(
            parse(
                "minecraft:trail",
                "{target:[1.0d,2.0d,3.0d],color:[1.0,0.0,1.0],duration:40}"
            ),
            Ok(ParticleData::Trail {
                target: Vec3::new(1.0, 2.0, 3.0),
                color: 0xFF00FF,
                duration: 40,
            })
        );
        assert!(
            parse(
                "minecraft:trail",
                "{target:[1.0d,2.0d,3.0d],color:1,duration:0}"
            )
            .is_err()
        );
        assert!(parse("minecraft:trail", "{target:[1.0d,2.0d],color:1,duration:5}").is_err());
    }

    #[test]
    fn geyser_particles_read_positive_water_blocks() {
        for kind in ["minecraft:geyser", "minecraft:geyser_plume"] {
            assert_eq!(
                parse(kind, "{water_blocks:3}"),
                Ok(ParticleData::Geyser { water_blocks: 3 }),
                "{kind}"
            );
            assert!(parse(kind, "{water_blocks:0}").is_err(), "{kind}");
            assert!(parse(kind, "{}").is_err(), "{kind}");
        }
    }

    #[test]
    fn geyser_base_particles_read_water_blocks_and_burst_impulse() {
        for kind in ["minecraft:geyser_base", "minecraft:geyser_poof"] {
            assert_eq!(
                parse(kind, "{water_blocks:3,burst_impulse_base:0.5f}"),
                Ok(ParticleData::GeyserBase {
                    water_blocks: 3,
                    burst_impulse_base: 0.5,
                }),
                "{kind}"
            );
            assert!(parse(kind, "{water_blocks:3}").is_err(), "{kind}");
        }
    }

    #[test]
    fn kinds_without_options_are_refused() {
        assert!(parse("minecraft:happy_villager", "{}").is_err());
    }
}
