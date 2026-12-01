use std::num::NonZeroU8;

use rspigot_domain::brewing::DatapackMix;
use rspigot_domain::crafting::DatapackCraft;
use rspigot_domain::item::ItemStack;
use rspigot_domain::plugin_recipes::{self, Body, Category, PluginRecipe};
use rspigot_items::{CookingKind, Craft, FireworkShapes, ItemId, ItemKind, ItemSet};
use rspigot_nbt::Compound;
use serde_json::{Map, Value};

use super::DataError;
use super::registry_overlay::json_to_nbt;
use crate::ports::PackFile;

pub const OWNER: &str = "datapack";

#[derive(Debug)]
pub enum Compiled {
    Recipe(PluginRecipe),
    Craft(DatapackCraft),
    Brewing(DatapackMix),
}

const GRID: usize = 3;
const ITEM_REGISTRY: &str = "minecraft:item";

fn invalid<T>(reason: impl Into<String>) -> Result<T, DataError> {
    Err(DataError::Invalid(reason.into()))
}

fn item_ids(entry: &str) -> Result<Vec<ItemId>, DataError> {
    if let Some(tag) = entry.strip_prefix('#') {
        let key = if tag.contains(':') {
            tag.to_owned()
        } else {
            format!("minecraft:{tag}")
        };
        let Some(ids) = rspigot_data::tags::tag(ITEM_REGISTRY, &key) else {
            return invalid(format!("unknown item tag {key}"));
        };
        return Ok(ids
            .iter()
            .filter_map(|id| u16::try_from(*id).ok().map(ItemId))
            .collect());
    }
    match ItemKind::from_name(entry) {
        Some(kind) if kind != ItemKind::Air => Ok(vec![kind.id()]),
        _ => invalid(format!("unknown item {entry}")),
    }
}

fn ingredient(value: &Value) -> Result<ItemSet, DataError> {
    let ids = match value {
        Value::String(entry) => item_ids(entry)?,
        Value::Array(entries) => {
            let mut ids = Vec::new();
            for entry in entries {
                match entry.as_str() {
                    Some(entry) => ids.extend(item_ids(entry)?),
                    None => return invalid("an ingredient entry is not a string"),
                }
            }
            ids
        }
        _ => return invalid("an ingredient is not a string or a list"),
    };
    if ids.is_empty() {
        return invalid("an ingredient matches no item");
    }
    Ok(plugin_recipes::intern_items(&ids))
}

fn field<'a>(map: &'a Map<String, Value>, key: &str) -> Result<&'a Value, DataError> {
    match map.get(key) {
        Some(value) => Ok(value),
        None => invalid(format!("missing \"{key}\"")),
    }
}

fn components_of(stack: &Map<String, Value>) -> Result<Compound, DataError> {
    let mut components = Compound::new();
    let Some(value) = stack.get("components") else {
        return Ok(components);
    };
    let Some(entries) = value.as_object() else {
        return invalid("the result components are not an object");
    };
    for (key, value) in entries {
        let (removed, name) = match key.strip_prefix('!') {
            Some(name) => (true, name),
            None => (false, key.as_str()),
        };
        let name = if name.contains(':') {
            name.to_owned()
        } else {
            format!("minecraft:{name}")
        };
        if removed {
            components.insert(format!("!{name}"), Compound::new());
        } else {
            components.insert(name, json_to_nbt(value));
        }
    }
    Ok(components)
}

fn kind_of(name: &str) -> Result<ItemKind, DataError> {
    match ItemKind::from_name(name) {
        Some(kind) if kind != ItemKind::Air => Ok(kind),
        _ => invalid(format!("unknown item {name}")),
    }
}

fn result_of(map: &Map<String, Value>) -> Result<ItemStack, DataError> {
    let result = field(map, "result")?;
    let (name, count, components) = match result {
        Value::String(name) => (name.as_str(), 1, Compound::new()),
        Value::Object(stack) => (
            field(stack, "id")?.as_str().unwrap_or_default(),
            stack.get("count").and_then(Value::as_i64).unwrap_or(1),
            components_of(stack)?,
        ),
        _ => return invalid("the result is not an item"),
    };
    let kind = match ItemKind::from_name(name) {
        Some(kind) if kind != ItemKind::Air => kind,
        _ => return invalid(format!("unknown result item {name}")),
    };
    let count = u8::try_from(count)
        .ok()
        .and_then(NonZeroU8::new)
        .ok_or_else(|| DataError::Invalid(format!("bad result count {count}")))?;
    let mut stack = ItemStack::new(kind.id(), count);
    stack.components = components;
    Ok(stack)
}

fn shaped(map: &Map<String, Value>) -> Result<Body, DataError> {
    let rows: Vec<Vec<char>> = field(map, "pattern")?
        .as_array()
        .ok_or_else(|| DataError::Invalid("the pattern is not a list".to_owned()))?
        .iter()
        .map(|row| row.as_str().unwrap_or_default().chars().collect())
        .collect();
    let width = rows.first().map_or(0, Vec::len);
    if rows.is_empty() || rows.len() > GRID || width == 0 || width > GRID {
        return invalid("the pattern is not 1 to 3 rows of 1 to 3 cells");
    }
    if rows.iter().any(|row| row.len() != width) {
        return invalid("the pattern rows differ in width");
    }
    let keys = field(map, "key")?
        .as_object()
        .ok_or_else(|| DataError::Invalid("the key is not an object".to_owned()))?;
    let mut cells: Vec<Vec<Option<ItemSet>>> = Vec::new();
    for row in &rows {
        let mut cell_row = Vec::new();
        for symbol in row {
            if *symbol == ' ' {
                cell_row.push(None);
                continue;
            }
            let Some(entry) = keys.get(&symbol.to_string()) else {
                return invalid(format!("the pattern uses '{symbol}' with no key"));
            };
            cell_row.push(Some(ingredient(entry)?));
        }
        cells.push(cell_row);
    }
    let filled = |row: &Vec<Option<ItemSet>>| row.iter().any(Option::is_some);
    let (Some(top), Some(bottom)) = (
        cells.iter().position(filled),
        cells.iter().rposition(filled),
    ) else {
        return invalid("the pattern has no ingredient");
    };
    let column = |x: usize| cells.iter().any(|row| row[x].is_some());
    let (Some(left), Some(right)) = (
        (0..width).find(|x| column(*x)),
        (0..width).rfind(|x| column(*x)),
    ) else {
        return invalid("the pattern has no ingredient");
    };
    let trimmed = cells[top..=bottom]
        .iter()
        .flat_map(|row| row[left..=right].iter().copied())
        .collect();
    Ok(Body::Shaped {
        width: right - left + 1,
        height: bottom - top + 1,
        mirror: true,
        cells: trimmed,
    })
}

fn cooking(map: &Map<String, Value>, kind: CookingKind) -> Result<Body, DataError> {
    let default_time = match kind {
        CookingKind::Smelting => 200,
        CookingKind::Blasting | CookingKind::Smoking => 100,
        CookingKind::Campfire => 600,
    };
    let time = map
        .get("cookingtime")
        .and_then(Value::as_i64)
        .unwrap_or(default_time);
    Ok(Body::Cooking {
        kind,
        ingredient: ingredient(field(map, "ingredient")?)?,
        experience: map.get("experience").and_then(Value::as_f64).unwrap_or(0.0) as f32,
        time: u16::try_from(time)
            .ok()
            .filter(|time| *time > 0)
            .ok_or_else(|| DataError::Invalid("the cooking time is not 1 to 65535".to_owned()))?,
    })
}

fn category_of(map: &Map<String, Value>, body: &Body) -> Category {
    match map.get("category").and_then(Value::as_str) {
        Some("building") => Category::Building,
        Some("redstone") => Category::Redstone,
        Some("equipment") => Category::Equipment,
        Some("food") => Category::Food,
        Some(_) => Category::Misc,
        None if matches!(body, Body::Cooking { .. }) => Category::Food,
        None => Category::Misc,
    }
}

fn result_object(map: &Map<String, Value>) -> Option<&Map<String, Value>> {
    map.get("result").and_then(Value::as_object)
}

fn result_kind(map: &Map<String, Value>) -> Result<ItemKind, DataError> {
    let name = result_object(map)
        .and_then(|result| result.get("id"))
        .and_then(Value::as_str);
    match name {
        Some(name) => kind_of(name),
        None => invalid("the result has no item"),
    }
}

fn result_count(map: &Map<String, Value>) -> Result<u8, DataError> {
    let count = result_object(map)
        .and_then(|result| result.get("count"))
        .and_then(Value::as_i64)
        .unwrap_or(1);
    u8::try_from(count)
        .ok()
        .filter(|count| (1..=99).contains(count))
        .ok_or_else(|| DataError::Invalid(format!("bad result count {count}")))
}

fn material_bounds(map: &Map<String, Value>) -> Result<(u8, u8), DataError> {
    let (low, high) = match map.get("material_count") {
        None => (1, 1),
        Some(Value::Number(number)) => {
            let value = number.as_i64().unwrap_or_default();
            (value, value)
        }
        Some(Value::Object(bounds)) => (
            bounds.get("min").and_then(Value::as_i64).unwrap_or(1),
            bounds.get("max").and_then(Value::as_i64).unwrap_or(8),
        ),
        Some(_) => return invalid("material_count is not a number or an object"),
    };
    if !(1..=8).contains(&low) || !(low..=8).contains(&high) {
        return invalid("material_count is not within 1 to 8");
    }
    Ok((low as u8, high as u8))
}

fn leak(craft: Craft) -> &'static Craft {
    Box::leak(Box::new(craft))
}

fn single(owner: ItemKind, craft: Craft, components: Compound) -> DatapackCraft {
    DatapackCraft {
        entries: vec![(owner, leak(craft))],
        components,
    }
}

fn craft_of(
    kind: &str,
    id: &'static str,
    map: &Map<String, Value>,
) -> Result<DatapackCraft, DataError> {
    let components = match result_object(map) {
        Some(result) => components_of(result)?,
        None => Compound::new(),
    };
    let set = |key: &str| ingredient(field(map, key)?);
    Ok(match kind {
        "crafting_transmute" => {
            let (min_material, max_material) = material_bounds(map)?;
            let material = set("material")?;
            let add_material_count = map
                .get("add_material_count_to_result")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let count = result_count(map)?;
            let make = |input: ItemSet| Craft::Transmute {
                id,
                input,
                material,
                min_material,
                max_material,
                add_material_count,
                count,
            };
            if result_object(map).is_some_and(|result| result.contains_key("id")) {
                single(result_kind(map)?, make(set("input")?), components)
            } else {
                let input = set("input")?;
                let entries = input
                    .items()
                    .iter()
                    .filter_map(|item| {
                        let owner = item.kind()?;
                        Some((owner, leak(make(plugin_recipes::intern_items(&[*item])))))
                    })
                    .collect();
                DatapackCraft {
                    entries,
                    components,
                }
            }
        }
        "crafting_dye" => single(
            result_kind(map)?,
            Craft::Dye {
                id,
                dye: set("dye")?,
            },
            components,
        ),
        "crafting_imbue" => single(
            result_kind(map)?,
            Craft::Imbue {
                id,
                source: set("source")?,
                material: set("material")?,
                count: result_count(map)?,
            },
            components,
        ),
        "crafting_decorated_pot" => single(
            result_kind(map)?,
            Craft::DecoratedPot {
                id,
                back: set("back")?,
                front: set("front")?,
                left: set("left")?,
                right: set("right")?,
            },
            components,
        ),
        "crafting_special_bannerduplicate" => {
            single(result_kind(map)?, Craft::BannerDuplicate { id }, components)
        }
        "crafting_special_shielddecoration" => single(
            result_kind(map)?,
            Craft::ShieldDecoration {
                id,
                banner: set("banner")?,
            },
            components,
        ),
        "crafting_special_mapextending" => {
            let maps = set("map")?;
            let owner = match (result_kind(map), maps.items()) {
                (Ok(owner), _) => owner,
                (Err(_), [only]) => only
                    .kind()
                    .ok_or_else(|| DataError::Invalid("unknown map item".to_owned()))?,
                _ => return invalid("map extending has no single result item"),
            };
            single(
                owner,
                Craft::MapExtending {
                    id,
                    map: maps,
                    material: set("material")?,
                },
                components,
            )
        }
        "crafting_special_firework_star_fade" => single(
            result_kind(map)?,
            Craft::FireworkStarFade {
                id,
                dye: set("dye")?,
            },
            components,
        ),
        "crafting_special_firework_star" => {
            let shapes = field(map, "shapes")?
                .as_object()
                .ok_or_else(|| DataError::Invalid("shapes is not an object".to_owned()))?;
            let shape = |name: &str| ingredient(field(shapes, name)?);
            single(
                result_kind(map)?,
                Craft::FireworkStar {
                    id,
                    dye: set("dye")?,
                    fuel: set("fuel")?,
                    trail: set("trail")?,
                    twinkle: set("twinkle")?,
                    shapes: FireworkShapes {
                        burst: shape("burst")?,
                        creeper: shape("creeper")?,
                        large_ball: shape("large_ball")?,
                        star: shape("star")?,
                    },
                },
                components,
            )
        }
        "crafting_special_firework_rocket" => single(
            result_kind(map)?,
            Craft::FireworkRocket {
                id,
                shell: set("shell")?,
                star: set("star")?,
                fuel: set("fuel")?,
                count: result_count(map)?,
            },
            components,
        ),
        "crafting_special_bookcloning" => single(
            result_kind(map)?,
            Craft::BookCloning {
                id,
                source: set("source")?,
                material: set("material")?,
            },
            components,
        ),
        "crafting_special_repairitem" => {
            let craft = leak(Craft::RepairItem { id });
            DatapackCraft {
                entries: ItemKind::ALL
                    .into_iter()
                    .filter(|owner| owner.max_damage().is_some())
                    .map(|owner| (owner, craft))
                    .collect(),
                components,
            }
        }
        other => return Err(DataError::Unsupported(format!("recipe type {other}"))),
    })
}

fn potion_names(value: &Value) -> Result<Vec<&'static str>, DataError> {
    let names: Vec<&str> = match value {
        Value::String(name) => vec![name.as_str()],
        Value::Array(list) => list.iter().filter_map(Value::as_str).collect(),
        _ => return invalid("the potions are not a string or a list"),
    };
    if names.is_empty() || names.iter().any(|name| name.starts_with('#')) {
        return Err(DataError::Unsupported("brewing potion tag".to_owned()));
    }
    Ok(names
        .into_iter()
        .map(|name| plugin_recipes::intern_id(name).0)
        .collect())
}

fn brewing(id: &'static str, map: &Map<String, Value>) -> Result<DatapackMix, DataError> {
    let object = |value: &Value| -> Result<Map<String, Value>, DataError> {
        value
            .as_object()
            .cloned()
            .ok_or_else(|| DataError::Unsupported("brewing form".to_owned()))
    };
    let input = object(field(map, "input")?)?;
    let reagent = object(field(map, "reagent")?)?;
    let output = object(field(map, "output")?)?;
    let item = field(&input, "item")?.as_str().unwrap_or_default();
    let potions = potion_names(
        field(&input, "potion_contents")?
            .as_object()
            .ok_or_else(|| DataError::Unsupported("brewing form".to_owned()))
            .and_then(|contents| field(contents, "potions"))?,
    )?;
    let kind = kind_of(field(&output, "id")?.as_str().unwrap_or_default())?;
    let mut stack = ItemStack::new(kind.id(), NonZeroU8::MIN);
    stack.components = components_of(&output)?;
    Ok(DatapackMix {
        id,
        input: kind_of(item)?,
        potions,
        reagent: ingredient(field(&reagent, "item")?)?,
        output: stack,
    })
}

pub fn compile(file: &PackFile) -> Result<Compiled, DataError> {
    let root: Value =
        serde_json::from_str(&file.text).map_err(|error| DataError::Invalid(error.to_string()))?;
    let Some(map) = root.as_object() else {
        return invalid("a recipe is not an object");
    };
    let kind = field(map, "type")?.as_str().unwrap_or_default();
    let kind = kind.strip_prefix("minecraft:").unwrap_or(kind);
    let (id, display_id) = plugin_recipes::intern_id(file.id.as_str());
    let body = match kind {
        "crafting_shaped" => shaped(map)?,
        "crafting_shapeless" => {
            let list = field(map, "ingredients")?
                .as_array()
                .ok_or_else(|| DataError::Invalid("ingredients is not a list".to_owned()))?;
            if list.is_empty() || list.len() > GRID * GRID {
                return invalid("a shapeless recipe takes 1 to 9 ingredients");
            }
            Body::Shapeless {
                ingredients: list.iter().map(ingredient).collect::<Result<_, _>>()?,
            }
        }
        "smelting" => cooking(map, CookingKind::Smelting)?,
        "blasting" => cooking(map, CookingKind::Blasting)?,
        "smoking" => cooking(map, CookingKind::Smoking)?,
        "campfire_cooking" => cooking(map, CookingKind::Campfire)?,
        "stonecutting" => Body::Stonecutting {
            ingredient: ingredient(field(map, "ingredient")?)?,
        },
        "smithing_transform" => Body::Smithing {
            template: ingredient(field(map, "template")?)?,
            base: ingredient(field(map, "base")?)?,
            addition: ingredient(field(map, "addition")?)?,
        },
        "smithing_trim" => {
            let pattern = field(map, "pattern")?
                .as_str()
                .ok_or_else(|| DataError::Invalid("the trim pattern is not a string".to_owned()))?;
            Body::SmithingTrim {
                template: ingredient(field(map, "template")?)?,
                base: ingredient(field(map, "base")?)?,
                addition: ingredient(field(map, "addition")?)?,
                pattern: if pattern.contains(':') {
                    pattern.to_owned()
                } else {
                    format!("minecraft:{pattern}")
                },
            }
        }
        "brewing" => return Ok(Compiled::Brewing(brewing(id, map)?)),
        other => return craft_of(other, id, map).map(Compiled::Craft),
    };
    let result = match &body {
        Body::SmithingTrim { template, .. } => {
            let first = template.items().first().ok_or_else(|| {
                DataError::Invalid("the trim template matches no item".to_owned())
            })?;
            ItemStack::new(*first, NonZeroU8::MIN)
        }
        _ => result_of(map)?,
    };
    Ok(Compiled::Recipe(PluginRecipe {
        id,
        display_id,
        owner: OWNER.to_owned(),
        category: category_of(map, &body),
        group: map
            .get("group")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned(),
        result,
        body,
        override_vanilla: true,
        auto_discover: false,
        exact: Vec::new(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(id: &str, text: &str) -> PackFile {
        PackFile {
            id: rspigot_domain::Identifier::parse(id).unwrap(),
            text: text.to_owned(),
        }
    }

    fn recipe_of(compiled: Compiled) -> PluginRecipe {
        match compiled {
            Compiled::Recipe(recipe) => recipe,
            other => panic!("not a plugin recipe: {other:?}"),
        }
    }

    #[test]
    fn a_shaped_recipe_is_trimmed_and_keeps_its_result() {
        let recipe = compile(&file(
            "t:r",
            r##"{"type":"minecraft:crafting_shaped","key":{"#":"minecraft:stick"},"pattern":["   "," # ","   "],"result":{"id":"minecraft:diamond","count":3}}"##,
        ))
        .unwrap();
        let recipe = recipe_of(recipe);
        assert!(matches!(
            recipe.body,
            Body::Shaped {
                width: 1,
                height: 1,
                ..
            }
        ));
        assert_eq!(recipe.result.count.get(), 3);
        assert!(recipe.override_vanilla);
    }

    #[test]
    fn cooking_defaults_and_unsupported_types() {
        let recipe = compile(&file(
            "t:b",
            r#"{"type":"minecraft:blasting","ingredient":"minecraft:stick","result":{"id":"minecraft:diamond"}}"#,
        ))
        .unwrap();
        assert!(matches!(
            recipe_of(recipe).body,
            Body::Cooking { time: 100, .. }
        ));
        assert!(matches!(
            compile(&file(
                "t:x",
                r#"{"type":"minecraft:crafting_special_suspiciousstew"}"#
            )),
            Err(DataError::Unsupported(_))
        ));
        assert!(compile(&file("t:y", "{")).is_err());
    }

    #[test]
    fn a_result_keeps_its_components_and_removal_markers() {
        let recipe = recipe_of(
            compile(&file(
                "t:r",
                r##"{"type":"minecraft:crafting_shapeless","ingredients":["minecraft:stick"],"result":{"id":"minecraft:diamond_sword","components":{"minecraft:custom_name":"Blade","!minecraft:max_damage":{}}}}"##,
            ))
            .unwrap(),
        );
        assert_eq!(
            recipe.result.components.get_str("minecraft:custom_name"),
            Some("Blade")
        );
        assert!(
            recipe
                .result
                .components
                .contains_key("!minecraft:max_damage")
        );
    }

    #[test]
    fn a_trim_recipe_compiles_to_a_trim_body_with_a_namespaced_pattern() {
        let recipe = recipe_of(
            compile(&file(
                "t:trim",
                r#"{"type":"minecraft:smithing_trim","template":"minecraft:stick","base":"minecraft:iron_helmet","addition":"minecraft:copper_ingot","pattern":"sentry"}"#,
            ))
            .unwrap(),
        );
        assert!(
            matches!(recipe.body, Body::SmithingTrim { ref pattern, .. } if pattern == "minecraft:sentry")
        );
    }

    #[test]
    fn a_transmute_without_a_result_item_makes_one_craft_per_input() {
        let Compiled::Craft(craft) = compile(&file(
            "t:maps",
            r#"{"type":"minecraft:crafting_transmute","input":["minecraft:stick","minecraft:bone"],"material":"minecraft:sugar","result":{}}"#,
        ))
        .unwrap() else {
            panic!("not a craft");
        };
        assert_eq!(craft.entries.len(), 2);
    }

    #[test]
    fn a_brewing_recipe_compiles_and_an_unknown_form_is_unsupported() {
        let Compiled::Brewing(mix) = compile(&file(
            "t:swift",
            r#"{"type":"minecraft:brewing","input":{"item":"minecraft:potion","potion_contents":{"potions":"minecraft:awkward"}},"reagent":{"item":"minecraft:sugar"},"output":{"id":"minecraft:potion","components":{"minecraft:potion_contents":{"potion":"minecraft:swiftness"}}}}"#,
        ))
        .unwrap() else {
            panic!("not a mix");
        };
        assert_eq!(mix.potions, vec!["minecraft:awkward"]);
        assert!(matches!(
            compile(&file(
                "t:tag",
                r##"{"type":"minecraft:brewing","input":{"item":"minecraft:potion","potion_contents":{"potions":"#minecraft:x"}},"reagent":{"item":"minecraft:sugar"},"output":{"id":"minecraft:potion"}}"##,
            )),
            Err(DataError::Unsupported(_))
        ));
    }
}
