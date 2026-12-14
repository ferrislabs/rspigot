use rspigot_data::entities;
use rspigot_data::spawns::{BiomeSpawns, SpawnCost, SpawnCount, Spawner};
use serde_json::Value;

pub(crate) const NATURAL_MOB_SPAWNS: &str = "minecraft:gameplay/natural_mob_spawns";
pub(crate) const CREATURE_SPAWN_PROBABILITY: &str =
    "minecraft:gameplay/creature_world_gen_spawn_probability";
const OVERLAY: &str = "overlay";
const DEFAULT_CREATURE_PROBABILITY: f32 = 0.1;

#[derive(Debug, Clone)]
pub(crate) struct BiomeData {
    pub(crate) spawns: &'static BiomeSpawns,
    pub(crate) effects: Value,
    pub(crate) attributes: Value,
}

#[derive(Debug, Default)]
pub(crate) struct Spawns {
    probability: f32,
    monster: Vec<Spawner>,
    creature: Vec<Spawner>,
    ambient: Vec<Spawner>,
    axolotls: Vec<Spawner>,
    underground_water_creature: Vec<Spawner>,
    water_creature: Vec<Spawner>,
    water_ambient: Vec<Spawner>,
    misc: Vec<Spawner>,
    costs: Vec<SpawnCost>,
}

fn leak<T>(items: Vec<T>) -> &'static [T] {
    Box::leak(items.into_boxed_slice())
}

impl Spawns {
    fn leak(self) -> &'static BiomeSpawns {
        Box::leak(Box::new(BiomeSpawns {
            creature_probability: self.probability,
            monster: leak(self.monster),
            creature: leak(self.creature),
            ambient: leak(self.ambient),
            axolotls: leak(self.axolotls),
            underground_water_creature: leak(self.underground_water_creature),
            water_creature: leak(self.water_creature),
            water_ambient: leak(self.water_ambient),
            misc: leak(self.misc),
            costs: leak(self.costs),
        }))
    }
}

fn entity_of(name: &str) -> Result<u16, String> {
    entities::id(name).ok_or_else(|| format!("unknown entity type {name}"))
}

fn count_of(value: &Value) -> Result<SpawnCount, String> {
    match value {
        Value::Number(number) => number
            .as_i64()
            .and_then(|n| i32::try_from(n).ok())
            .map(SpawnCount::Constant)
            .ok_or_else(|| "spawn count is not an integer".to_owned()),
        Value::Object(map) => {
            let int = |key: &str| {
                map.get(key)
                    .and_then(Value::as_i64)
                    .and_then(|n| i32::try_from(n).ok())
            };
            match (int("min_inclusive"), int("max_inclusive"), int("value")) {
                (Some(min), Some(max), _) => Ok(SpawnCount::Uniform { min, max }),
                (_, _, Some(value)) => Ok(SpawnCount::Constant(value)),
                _ => Err("spawn count needs min_inclusive and max_inclusive".to_owned()),
            }
        }
        _ => Err("spawn count is not a number or an object".to_owned()),
    }
}

fn spawners_of(list: Option<&Value>) -> Result<Vec<Spawner>, String> {
    let Some(list) = list else {
        return Ok(Vec::new());
    };
    let items = list.as_array().ok_or("spawners are not a list")?;
    let mut spawners = Vec::with_capacity(items.len());
    for item in items {
        let name = item
            .get("type")
            .and_then(Value::as_str)
            .ok_or("a spawner is missing its type")?;
        let weight = item
            .get("weight")
            .and_then(Value::as_i64)
            .and_then(|n| i32::try_from(n).ok())
            .ok_or("a spawner is missing its weight")?;
        let count = count_of(item.get("count").ok_or("a spawner is missing its count")?)?;
        spawners.push(Spawner {
            entity: entity_of(name)?,
            weight,
            count,
        });
    }
    Ok(spawners)
}

fn costs_of(value: Option<&Value>) -> Result<Vec<SpawnCost>, String> {
    let Some(map) = value.and_then(Value::as_object) else {
        return Ok(Vec::new());
    };
    let mut costs = Vec::with_capacity(map.len());
    for (name, cost) in map {
        let number = |key: &str| {
            cost.get(key)
                .and_then(Value::as_f64)
                .ok_or_else(|| format!("spawn cost of {name} is missing {key}"))
        };
        costs.push(SpawnCost {
            entity: entity_of(name)?,
            energy_budget: number("energy_budget")?,
            charge: number("charge")?,
        });
    }
    Ok(costs)
}

fn probability_of(attributes: Option<&Value>) -> Result<f32, String> {
    match attributes.and_then(|map| map.get(CREATURE_SPAWN_PROBABILITY)) {
        None => Ok(DEFAULT_CREATURE_PROBABILITY),
        Some(value) => value
            .as_f64()
            .map(|n| n as f32)
            .ok_or_else(|| format!("{CREATURE_SPAWN_PROBABILITY} is not a number")),
    }
}

pub(crate) fn spawns_of(attributes: Option<&Value>) -> Result<Spawns, String> {
    let probability = probability_of(attributes)?;
    let modifier = attributes
        .and_then(|map| map.get(NATURAL_MOB_SPAWNS))
        .and_then(|spawns| spawns.get("modifier"));
    if modifier.is_some_and(|modifier| modifier != OVERLAY) {
        return Err(format!(
            "{NATURAL_MOB_SPAWNS} supports the overlay modifier only"
        ));
    }
    let argument = attributes
        .and_then(|map| map.get(NATURAL_MOB_SPAWNS))
        .and_then(|spawns| spawns.get("argument"));
    let category =
        |name: &str| spawners_of(argument.and_then(|a| a.get("spawns_by_category")?.get(name)));
    Ok(Spawns {
        probability,
        monster: category("monster")?,
        creature: category("creature")?,
        ambient: category("ambient")?,
        axolotls: category("axolotls")?,
        underground_water_creature: category("underground_water_creature")?,
        water_creature: category("water_creature")?,
        water_ambient: category("water_ambient")?,
        misc: category("misc")?,
        costs: costs_of(argument.and_then(|a| a.get("spawn_costs")))?,
    })
}

pub(crate) fn read(value: &Value) -> Result<BiomeData, String> {
    let spawns = spawns_of(value.get("attributes"))?.leak();
    Ok(BiomeData {
        spawns,
        effects: value.get("effects").cloned().unwrap_or(Value::Null),
        attributes: value.get("attributes").cloned().unwrap_or(Value::Null),
    })
}
