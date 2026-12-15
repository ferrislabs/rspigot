use std::collections::{BTreeSet, HashMap};
use std::sync::OnceLock;

use rspigot_data::recipe_book;
use rspigot_items::{CookingKind, Craft, ItemKind, ItemSet};

use rspigot_domain::plugin_recipes::{self, Body, Category, PluginRecipe};

use crate::events::{BookDisplay, BookSlot, BookStack};
use crate::plugins::RecipeKind;

#[derive(Debug, Clone)]
pub(crate) enum Shape {
    Shaped {
        width: u8,
        height: u8,
        cells: Vec<Option<ItemSet>>,
    },
    Shapeless(Vec<ItemSet>),
    Cooking {
        kind: CookingKind,
        ingredient: ItemSet,
        duration: u16,
        experience: f32,
    },
    Other,
}

#[derive(Debug, Clone)]
pub(crate) enum Special {
    None,
    Stonecutting {
        ingredient: ItemSet,
    },
    Smithing {
        template: ItemSet,
        base: ItemSet,
        addition: ItemSet,
        trim: Option<&'static str>,
    },
    Transmute {
        input: ItemSet,
        material: ItemSet,
        materials: u8,
        add_material_count: bool,
        open_result: bool,
    },
    Dye {
        dye: ItemSet,
    },
    Imbue {
        source: ItemSet,
        material: ItemSet,
    },
}

const IMBUE_GRID: u8 = 3;
const IMBUE_CENTER: usize = 4;
const DYE_COMPONENT: &str = "minecraft:dye";

#[derive(Debug, Clone)]
pub(crate) struct CatalogRecipe {
    pub(crate) id: &'static str,
    pub(crate) display_id: i32,
    pub(crate) result: BookStack,
    pub(crate) category: i32,
    pub(crate) group: i32,
    pub(crate) shape: Shape,
    pub(crate) special: Special,
}

#[derive(Debug, Clone, Copy)]
struct VanillaRecipe {
    id: &'static str,
    display_id: i32,
    owner: ItemKind,
    craft: &'static Craft,
    category: i32,
    group: i32,
    open_result: bool,
}

impl VanillaRecipe {
    fn recipe(&self) -> CatalogRecipe {
        let mut special = Special::None;
        let (shape, count) = match *self.craft {
            Craft::Shaped {
                width,
                height,
                cells,
                product,
                ..
            } => (
                Shape::Shaped {
                    width,
                    height,
                    cells: cells.to_vec(),
                },
                product.count,
            ),
            Craft::Shapeless {
                ingredients,
                product,
                ..
            } => (Shape::Shapeless(ingredients.to_vec()), product.count),
            Craft::Cooking {
                kind,
                ingredient,
                experience,
                cooking_time,
                ..
            } => (
                Shape::Cooking {
                    kind,
                    ingredient,
                    duration: cooking_time,
                    experience,
                },
                1,
            ),
            Craft::Stonecutting {
                ingredient, count, ..
            } => {
                special = Special::Stonecutting { ingredient };
                (Shape::Other, count)
            }
            Craft::SmithingTransform {
                template,
                base,
                addition,
                ..
            } => {
                special = Special::Smithing {
                    template,
                    base,
                    addition,
                    trim: None,
                };
                (Shape::Other, 1)
            }
            Craft::SmithingTrim {
                template,
                base,
                addition,
                pattern,
                ..
            } => {
                special = Special::Smithing {
                    template,
                    base,
                    addition,
                    trim: Some(pattern),
                };
                (Shape::Other, 1)
            }
            Craft::Transmute {
                input,
                material,
                min_material,
                add_material_count,
                count,
                ..
            } => {
                special = Special::Transmute {
                    input,
                    material,
                    materials: min_material,
                    add_material_count,
                    open_result: self.open_result,
                };
                (Shape::Shapeless(vec![input, material]), count)
            }
            Craft::Dye { dye, .. } => {
                special = Special::Dye { dye };
                (Shape::Other, 1)
            }
            Craft::Imbue {
                source,
                material,
                count,
                ..
            } => {
                special = Special::Imbue { source, material };
                (Shape::Other, count)
            }
            _ => (Shape::Other, 1),
        };
        CatalogRecipe {
            id: self.id,
            display_id: self.display_id,
            result: BookStack {
                item: self.owner.id(),
                count,
            },
            category: self.category,
            group: self.group,
            shape,
            special,
        }
    }
}

const PLUGIN_GROUP_BASE: i32 = 100_000;

pub(crate) fn plugin_group(group: &str) -> i32 {
    if group.is_empty() {
        return 0;
    }
    let hash = group.bytes().fold(0x811c_9dc5_u32, |hash, byte| {
        (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    PLUGIN_GROUP_BASE + i32::try_from(hash % 1_000_000).unwrap_or(0)
}

fn plugin_category(recipe: &PluginRecipe) -> i32 {
    let building = recipe.category == Category::Building;
    match &recipe.body {
        Body::Shaped { .. } | Body::Shapeless { .. } | Body::Transmute { .. } => {
            match recipe.category {
                Category::Building => 0,
                Category::Redstone => 1,
                Category::Equipment => 2,
                Category::Misc | Category::Food => 3,
            }
        }
        Body::Cooking { kind, .. } => match kind {
            CookingKind::Smelting if recipe.category == Category::Food => 4,
            CookingKind::Smelting if building => 5,
            CookingKind::Smelting => 6,
            CookingKind::Blasting if building => 7,
            CookingKind::Blasting => 8,
            CookingKind::Smoking => 9,
            CookingKind::Campfire => 6,
        },
        Body::Stonecutting { .. } | Body::Smithing { .. } | Body::SmithingTrim { .. } => 3,
    }
}

impl CatalogRecipe {
    pub(crate) fn of_plugin(recipe: &PluginRecipe) -> Self {
        let shape = match &recipe.body {
            Body::Shaped {
                width,
                height,
                cells,
                ..
            } => Shape::Shaped {
                width: u8::try_from(*width).unwrap_or(u8::MAX),
                height: u8::try_from(*height).unwrap_or(u8::MAX),
                cells: cells.clone(),
            },
            Body::Shapeless { ingredients } => Shape::Shapeless(ingredients.clone()),
            Body::Cooking {
                kind,
                ingredient,
                experience,
                time,
            } => Shape::Cooking {
                kind: *kind,
                ingredient: *ingredient,
                duration: *time,
                experience: *experience,
            },
            Body::Transmute { input, material } => Shape::Shapeless(vec![*input, *material]),
            Body::Stonecutting { .. } | Body::Smithing { .. } | Body::SmithingTrim { .. } => {
                Shape::Other
            }
        };
        Self {
            id: recipe.id,
            display_id: recipe.display_id,
            result: BookStack {
                item: recipe.result.item,
                count: recipe.result.count.get(),
            },
            category: plugin_category(recipe),
            group: plugin_group(&recipe.group),
            shape,
            special: Special::None,
        }
    }

    pub(crate) fn display(&self) -> Option<BookDisplay> {
        let result = self.result;
        if !matches!(self.special, Special::None) {
            return self.special_display();
        }
        Some(match &self.shape {
            Shape::Shaped {
                width,
                height,
                cells,
            } => BookDisplay::Shaped {
                width: *width,
                height: *height,
                cells: cells.clone(),
                result,
                station: ItemKind::CraftingTable.id(),
            },
            Shape::Shapeless(ingredients) => BookDisplay::Shapeless {
                ingredients: ingredients.clone(),
                result,
                station: ItemKind::CraftingTable.id(),
            },
            Shape::Cooking {
                kind,
                ingredient,
                duration,
                experience,
            } => BookDisplay::Furnace {
                ingredient: *ingredient,
                result,
                station: station_of(*kind).id(),
                duration: *duration,
                experience: *experience,
            },
            Shape::Other => return None,
        })
    }

    fn special_display(&self) -> Option<BookDisplay> {
        let stack = BookSlot::Stack(self.result);
        let table = ItemKind::CraftingTable.id();
        Some(match &self.special {
            Special::None => return None,
            Special::Stonecutting { ingredient } => BookDisplay::Stonecutter {
                input: BookSlot::Set(*ingredient),
                result: stack,
                station: ItemKind::Stonecutter.id(),
            },
            Special::Smithing {
                template,
                base,
                addition,
                trim,
            } => BookDisplay::Smithing {
                template: BookSlot::Set(*template),
                base: BookSlot::Set(*base),
                addition: BookSlot::Set(*addition),
                result: match trim {
                    Some(pattern) => BookSlot::SmithingTrim {
                        base: Box::new(BookSlot::Set(*base)),
                        material: Box::new(BookSlot::Set(*addition)),
                        pattern,
                    },
                    None => stack,
                },
                station: ItemKind::SmithingTable.id(),
            },
            Special::Transmute {
                input,
                material,
                materials,
                add_material_count,
                open_result,
            } => {
                let size = if *add_material_count {
                    self.result.count.saturating_add(*materials)
                } else {
                    self.result.count
                };
                let result = if *open_result {
                    BookSlot::Composite(
                        input
                            .items()
                            .iter()
                            .map(|item| {
                                BookSlot::Stack(BookStack {
                                    item: *item,
                                    count: size,
                                })
                            })
                            .collect(),
                    )
                } else {
                    BookSlot::Stack(BookStack {
                        item: self.result.item,
                        count: size,
                    })
                };
                let mut ingredients = vec![BookSlot::Set(*input)];
                ingredients.extend((0..*materials).map(|_| BookSlot::Set(*material)));
                BookDisplay::ShapelessSlots {
                    ingredients,
                    result,
                    station: table,
                }
            }
            Special::Dye { dye } => {
                let target = BookSlot::Item(self.result.item);
                let dye = BookSlot::OnlyWithComponent {
                    source: Box::new(BookSlot::Set(*dye)),
                    component: DYE_COMPONENT,
                };
                BookDisplay::ShapelessSlots {
                    ingredients: vec![target.clone(), dye.clone()],
                    result: BookSlot::Dyed {
                        dye: Box::new(dye),
                        target: Box::new(target),
                    },
                    station: table,
                }
            }
            Special::Imbue { source, material } => {
                let cells = usize::from(IMBUE_GRID) * usize::from(IMBUE_GRID);
                BookDisplay::ShapedSlots {
                    width: IMBUE_GRID,
                    height: IMBUE_GRID,
                    ingredients: (0..cells)
                        .map(|cell| {
                            if cell == IMBUE_CENTER {
                                BookSlot::WithAnyPotion(Box::new(BookSlot::Set(*source)))
                            } else {
                                BookSlot::Set(*material)
                            }
                        })
                        .collect(),
                    result: BookSlot::WithAnyPotion(Box::new(stack)),
                    station: table,
                }
            }
        })
    }

    pub(crate) fn requirements(&self) -> Vec<ItemSet> {
        match &self.special {
            Special::Stonecutting { ingredient } => return vec![*ingredient],
            Special::Smithing {
                template,
                base,
                addition,
                ..
            } => return vec![*template, *base, *addition],
            Special::Dye { dye } => return vec![*dye],
            Special::Imbue { source, material } => {
                return std::iter::repeat_n(*material, 8)
                    .chain(std::iter::once(*source))
                    .collect();
            }
            Special::Transmute { .. } | Special::None => {}
        }
        match &self.shape {
            Shape::Shaped { cells, .. } => cells.iter().flatten().copied().collect(),
            Shape::Shapeless(ingredients) => ingredients.clone(),
            Shape::Cooking { ingredient, .. } => vec![*ingredient],
            Shape::Other => Vec::new(),
        }
    }
}

fn station_of(kind: CookingKind) -> ItemKind {
    match kind {
        CookingKind::Smelting => ItemKind::Furnace,
        CookingKind::Blasting => ItemKind::BlastFurnace,
        CookingKind::Smoking => ItemKind::Smoker,
        CookingKind::Campfire => ItemKind::Campfire,
    }
}

fn catalog() -> &'static [VanillaRecipe] {
    static CATALOG: OnceLock<Vec<VanillaRecipe>> = OnceLock::new();
    CATALOG.get_or_init(build)
}

fn build() -> Vec<VanillaRecipe> {
    let mut crafts: HashMap<&'static str, (ItemKind, &'static Craft, bool)> = HashMap::new();
    for owner in ItemKind::ALL {
        for craft in owner.crafts() {
            if matches!(
                craft,
                Craft::Shaped { .. }
                    | Craft::Shapeless { .. }
                    | Craft::Cooking { .. }
                    | Craft::Stonecutting { .. }
                    | Craft::SmithingTransform { .. }
                    | Craft::SmithingTrim { .. }
                    | Craft::Transmute { .. }
                    | Craft::Dye { .. }
                    | Craft::Imbue { .. }
            ) {
                crafts
                    .entry(craft.id())
                    .and_modify(|entry| entry.2 = true)
                    .or_insert((owner, craft, false));
            }
        }
    }
    let groups: BTreeSet<&str> = recipe_book::all()
        .iter()
        .map(|recipe| recipe.group)
        .filter(|group| !group.is_empty())
        .collect();
    recipe_book::all()
        .iter()
        .enumerate()
        .filter_map(|(index, recipe)| {
            let (owner, craft, open_result) = *crafts.get(recipe.id)?;
            let group = groups
                .iter()
                .position(|candidate| *candidate == recipe.group)
                .map_or(0, |position| position as i32 + 1);
            Some(VanillaRecipe {
                id: recipe.id,
                display_id: index as i32,
                owner,
                craft,
                category: i32::from(recipe.category),
                group,
                open_result,
            })
        })
        .collect()
}

pub(crate) fn by_id(id: &str) -> Option<CatalogRecipe> {
    let catalog = catalog();
    catalog
        .binary_search_by(|recipe| recipe.id.cmp(id))
        .ok()
        .map(|index| catalog[index].recipe())
        .or_else(|| plugin_recipes::with(|recipes| recipes.get(id).map(CatalogRecipe::of_plugin)))
}

pub(crate) fn by_display(display_id: i32) -> Option<CatalogRecipe> {
    let catalog = catalog();
    catalog
        .binary_search_by(|recipe| recipe.display_id.cmp(&display_id))
        .ok()
        .map(|index| catalog[index].recipe())
        .or_else(|| {
            plugin_recipes::with(|recipes| {
                recipes
                    .iter()
                    .find(|recipe| recipe.display_id == display_id)
                    .map(CatalogRecipe::of_plugin)
            })
        })
}

pub(crate) fn vanilla_kinds() -> &'static [(&'static str, RecipeKind)] {
    static KINDS: OnceLock<Vec<(&'static str, RecipeKind)>> = OnceLock::new();
    KINDS.get_or_init(|| {
        let mut kinds: Vec<(&'static str, RecipeKind)> = ItemKind::ALL
            .into_iter()
            .flat_map(|owner| owner.crafts().iter())
            .map(|craft| {
                let kind = match craft {
                    Craft::Shaped { .. } => RecipeKind::Shaped,
                    Craft::Shapeless { .. } => RecipeKind::Shapeless,
                    Craft::Cooking { kind, .. } => match kind {
                        CookingKind::Smelting => RecipeKind::Furnace,
                        CookingKind::Blasting => RecipeKind::BlastFurnace,
                        CookingKind::Smoking => RecipeKind::Smoker,
                        CookingKind::Campfire => RecipeKind::Campfire,
                    },
                    Craft::Stonecutting { .. } => RecipeKind::Stonecutting,
                    Craft::SmithingTransform { .. } | Craft::SmithingTrim { .. } => {
                        RecipeKind::Smithing
                    }
                    _ => RecipeKind::Special,
                };
                (craft.id(), kind)
            })
            .collect();
        kinds.sort_unstable_by_key(|(id, _)| *id);
        kinds.dedup_by_key(|(id, _)| *id);
        kinds
    })
}

pub(crate) fn is_vanilla(id: &str) -> bool {
    vanilla_kinds()
        .binary_search_by(|(known, _)| (*known).cmp(id))
        .is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recipe_is_found_by_its_id_and_by_its_display_id() {
        let planks = by_id("minecraft:acacia_planks").expect("a recipe");
        assert_eq!(by_display(planks.display_id).map(|r| r.id), Some(planks.id));
        assert_eq!(planks.result.item, ItemKind::AcaciaPlanks.id());
        assert!(planks.group > 0);
    }

    #[test]
    fn crafting_and_cooking_recipes_have_a_display_and_requirements() {
        let furnace = by_id("minecraft:iron_ingot_from_smelting_iron_ore").expect("a recipe");
        assert!(matches!(
            furnace.display(),
            Some(BookDisplay::Furnace { .. })
        ));
        assert_eq!(furnace.requirements().len(), 1);
        let stick = by_id("minecraft:stick").expect("a recipe");
        assert!(matches!(
            stick.display(),
            Some(BookDisplay::Shaped {
                width: 1,
                height: 2,
                ..
            })
        ));
    }

    #[test]
    fn every_recipe_of_the_book_is_in_the_catalog_with_a_display() {
        let missing: Vec<&str> = recipe_book::all()
            .iter()
            .filter(|recipe| by_id(recipe.id).and_then(|found| found.display()).is_none())
            .map(|recipe| recipe.id)
            .collect();
        assert!(missing.is_empty(), "{missing:#?}");
    }

    #[test]
    fn a_campfire_recipe_is_displayed_on_a_campfire() {
        let beef = by_id("minecraft:cooked_beef_from_campfire_cooking").expect("a recipe");
        assert_eq!(beef.category, 12);
        let Some(BookDisplay::Furnace { station, .. }) = beef.display() else {
            panic!("not a furnace display");
        };
        assert_eq!(station, ItemKind::Campfire.id());
    }

    #[test]
    fn a_stonecutting_recipe_is_displayed_on_a_stonecutter() {
        let slab = by_id("minecraft:stone_bricks_from_stone_stonecutting").expect("a recipe");
        assert_eq!(slab.category, 10);
        assert!(matches!(
            slab.display(),
            Some(BookDisplay::Stonecutter { station, .. }) if station == ItemKind::Stonecutter.id()
        ));
        assert_eq!(slab.requirements().len(), 1);
    }

    #[test]
    fn a_smithing_recipe_is_displayed_on_a_smithing_table() {
        let axe = by_id("minecraft:netherite_axe_smithing").expect("a recipe");
        assert_eq!(axe.category, 11);
        assert!(matches!(
            axe.display(),
            Some(BookDisplay::Smithing {
                result: BookSlot::Stack(_),
                ..
            })
        ));
        assert_eq!(axe.requirements().len(), 3);
        let trim =
            by_id("minecraft:bolt_armor_trim_smithing_template_smithing_trim").expect("a recipe");
        assert!(matches!(
            trim.display(),
            Some(BookDisplay::Smithing {
                result: BookSlot::SmithingTrim {
                    pattern: "minecraft:bolt",
                    ..
                },
                ..
            })
        ));
    }

    #[test]
    fn dye_imbue_and_transmute_recipes_use_the_slot_displays_of_the_jar() {
        let boots = by_id("minecraft:leather_boots_dyed").expect("a recipe");
        assert!(matches!(
            boots.display(),
            Some(BookDisplay::ShapelessSlots {
                result: BookSlot::Dyed { .. },
                ..
            })
        ));
        let arrow = by_id("minecraft:tipped_arrow").expect("a recipe");
        assert!(matches!(
            arrow.display(),
            Some(BookDisplay::ShapedSlots {
                width: 3,
                height: 3,
                result: BookSlot::WithAnyPotion(_),
                ..
            })
        ));
        let bundle = by_id("minecraft:black_bundle").expect("a recipe");
        assert!(matches!(
            bundle.display(),
            Some(BookDisplay::ShapelessSlots { ref ingredients, result: BookSlot::Stack(_), .. })
                if ingredients.len() == 2
        ));
        let maps = by_id("minecraft:map_cloning").expect("a recipe");
        assert!(matches!(
            maps.display(),
            Some(BookDisplay::ShapelessSlots {
                result: BookSlot::Composite(_),
                ..
            })
        ));
    }

    #[test]
    fn the_catalog_covers_every_recipe_type_of_the_table() {
        let count = |category: u8| {
            recipe_book::all()
                .iter()
                .filter(|recipe| recipe.category == category)
                .count()
        };
        assert_eq!(count(10), 351);
        assert_eq!(count(11), 30);
        assert_eq!(count(12), 9);
    }

    #[test]
    fn every_catalog_recipe_satisfies_the_wire_invariants() {
        let mut bad = Vec::new();
        for recipe in catalog().iter().map(VanillaRecipe::recipe) {
            for set in recipe.requirements() {
                if set.items().is_empty() {
                    bad.push(format!("{} empty set tag={:?}", recipe.id, set.tag()));
                }
                if let Some(tag) = set.tag()
                    && (tag.starts_with('#') || !tag.contains(':'))
                {
                    bad.push(format!("{} tag {tag}", recipe.id));
                }
            }
            if let Some(BookDisplay::Shaped {
                width,
                height,
                cells,
                ..
            }) = recipe.display()
                && cells.len() != usize::from(width) * usize::from(height)
            {
                bad.push(format!(
                    "{} shaped {width}x{height} with {} cells",
                    recipe.id,
                    cells.len()
                ));
            }
            let owner = i32::from(recipe.result.item.0);
            if owner <= 0 || owner >= 1658 {
                bad.push(format!("{} owner id {owner}", recipe.id));
            }
            for set in recipe.requirements() {
                for item in set.items() {
                    if item.0 == 0 || i32::from(item.0) >= 1658 {
                        bad.push(format!("{} item id {}", recipe.id, item.0));
                    }
                }
            }
            if recipe.result.count == 0 {
                bad.push(format!("{} zero count", recipe.id));
            }
            if recipe.category < 0 || recipe.category > 12 {
                bad.push(format!("{} category {}", recipe.id, recipe.category));
            }
        }
        assert!(bad.is_empty(), "{bad:#?}");
    }
}
