use rspigot_core::events::{BookDisplay, BookEntry, BookSlot, BookStack, CriterionProgress};
use rspigot_core::recipe_book::{BookKind, RecipeBookSettings};
use rspigot_data::advancements::Advancement;
use rspigot_domain::text::Component;
use rspigot_items::ItemSet;
use rspigot_protocol::play::clientbound as cb;
use rspigot_protocol::play::inventory::{RecipeBookTypeSettings, SlotDisplay, recipe_book_flags};
use rspigot_protocol::play::slot::{DataComponentPatch, ItemStackTemplate};
use rspigot_protocol::play::types::HolderSet;
use rspigot_versions::{Ids, StaticRegistry};

use crate::registry::{client_id, client_index};

fn ingredient(ids: Ids, set: ItemSet) -> SlotDisplay {
    if let Some(tag) = set.tag() {
        return SlotDisplay::Tag(HolderSet::Tag(tag.to_owned()));
    }
    match set.items() {
        [only] => SlotDisplay::Item(client_id(ids, StaticRegistry::Item, i32::from(only.0))),
        many => SlotDisplay::Composite(
            many.iter()
                .map(|item| {
                    SlotDisplay::Item(client_id(ids, StaticRegistry::Item, i32::from(item.0)))
                })
                .collect(),
        ),
    }
}

fn stack(ids: Ids, result: BookStack) -> SlotDisplay {
    SlotDisplay::ItemStack(ItemStackTemplate {
        item: client_id(ids, StaticRegistry::Item, i32::from(result.item.0)),
        count: i32::from(result.count),
        components: DataComponentPatch::EMPTY,
    })
}

const TRIM_PATTERN_REGISTRY: &str = "minecraft:trim_pattern";

pub(crate) fn slot(ids: Ids, display: &BookSlot) -> SlotDisplay {
    match display {
        BookSlot::Empty => SlotDisplay::Empty,
        BookSlot::AnyFuel => SlotDisplay::AnyFuel,
        BookSlot::WithAnyPotion(inner) => SlotDisplay::WithAnyPotion(Box::new(slot(ids, inner))),
        BookSlot::OnlyWithComponent { source, component } => {
            let source = slot(ids, source);
            match client_index(ids, StaticRegistry::DataComponentType, component) {
                Some(id) => SlotDisplay::OnlyWithComponent {
                    source: Box::new(source),
                    component: id,
                },
                None => source,
            }
        }
        BookSlot::Item(item) => {
            SlotDisplay::Item(client_id(ids, StaticRegistry::Item, i32::from(item.0)))
        }
        BookSlot::Stack(result) => stack(ids, *result),
        BookSlot::Set(set) => ingredient(ids, *set),
        BookSlot::Dyed { dye, target } => SlotDisplay::Dyed {
            dye: Box::new(slot(ids, dye)),
            target: Box::new(slot(ids, target)),
        },
        BookSlot::SmithingTrim {
            base,
            material,
            pattern,
        } => {
            let base = slot(ids, base);
            match rspigot_data::registries::synced_index(TRIM_PATTERN_REGISTRY, pattern) {
                Some(id) => SlotDisplay::SmithingTrim {
                    base: Box::new(base),
                    material: Box::new(slot(ids, material)),
                    pattern: id as i32,
                },
                None => base,
            }
        }
        BookSlot::WithRemainder { input, remainder } => SlotDisplay::WithRemainder {
            input: Box::new(slot(ids, input)),
            remainder: Box::new(slot(ids, remainder)),
        },
        BookSlot::Composite(parts) => {
            SlotDisplay::Composite(parts.iter().map(|part| slot(ids, part)).collect())
        }
    }
}

pub(crate) fn recipe_display(ids: Ids, display: &BookDisplay) -> cb::RecipeDisplay {
    match display {
        BookDisplay::ShapelessSlots {
            ingredients,
            result,
            station,
        } => cb::RecipeDisplay::Shapeless {
            ingredients: ingredients.iter().map(|part| slot(ids, part)).collect(),
            result: slot(ids, result),
            station: SlotDisplay::Item(client_id(ids, StaticRegistry::Item, i32::from(station.0))),
        },
        BookDisplay::ShapedSlots {
            width,
            height,
            ingredients,
            result,
            station,
        } => cb::RecipeDisplay::Shaped {
            width: i32::from(*width),
            height: i32::from(*height),
            ingredients: ingredients.iter().map(|part| slot(ids, part)).collect(),
            result: slot(ids, result),
            station: SlotDisplay::Item(client_id(ids, StaticRegistry::Item, i32::from(station.0))),
        },
        BookDisplay::Stonecutter {
            input,
            result,
            station,
        } => cb::RecipeDisplay::Stonecutter {
            input: slot(ids, input),
            result: slot(ids, result),
            station: SlotDisplay::Item(client_id(ids, StaticRegistry::Item, i32::from(station.0))),
        },
        BookDisplay::Smithing {
            template,
            base,
            addition,
            result,
            station,
        } => cb::RecipeDisplay::Smithing {
            template: slot(ids, template),
            base: slot(ids, base),
            addition: slot(ids, addition),
            result: slot(ids, result),
            station: SlotDisplay::Item(client_id(ids, StaticRegistry::Item, i32::from(station.0))),
        },
        BookDisplay::Shapeless {
            ingredients,
            result,
            station,
        } => cb::RecipeDisplay::Shapeless {
            ingredients: ingredients
                .iter()
                .copied()
                .map(|set| ingredient(ids, set))
                .collect(),
            result: stack(ids, *result),
            station: SlotDisplay::Item(client_id(ids, StaticRegistry::Item, i32::from(station.0))),
        },
        BookDisplay::Shaped {
            width,
            height,
            cells,
            result,
            station,
        } => cb::RecipeDisplay::Shaped {
            width: i32::from(*width),
            height: i32::from(*height),
            ingredients: cells
                .iter()
                .map(|cell| cell.map_or(SlotDisplay::Empty, |set| ingredient(ids, set)))
                .collect(),
            result: stack(ids, *result),
            station: SlotDisplay::Item(client_id(ids, StaticRegistry::Item, i32::from(station.0))),
        },
        BookDisplay::Furnace {
            ingredient: input,
            result,
            station,
            duration,
            experience,
        } => cb::RecipeDisplay::Furnace {
            ingredient: ingredient(ids, *input),
            fuel: SlotDisplay::AnyFuel,
            result: stack(ids, *result),
            station: SlotDisplay::Item(client_id(ids, StaticRegistry::Item, i32::from(station.0))),
            duration: i32::from(*duration),
            experience: *experience,
        },
    }
}

fn entry(ids: Ids, entry: &BookEntry) -> cb::RecipeBookEntry {
    let mut flags = 0;
    if entry.notify {
        flags |= recipe_book_flags::NOTIFICATION;
    }
    if entry.highlight {
        flags |= recipe_book_flags::HIGHLIGHT;
    }
    cb::RecipeBookEntry {
        entry: cb::RecipeDisplayEntry {
            display_id: entry.display_id,
            display: recipe_display(ids, &entry.display),
            group: entry.group,
            category: client_id(ids, StaticRegistry::RecipeBookCategory, entry.category),
            requirements: (!entry.requirements.is_empty()).then(|| {
                entry
                    .requirements
                    .iter()
                    .map(|set| {
                        HolderSet::Ids(
                            set.items()
                                .iter()
                                .map(|item| client_id(ids, StaticRegistry::Item, i32::from(item.0)))
                                .collect(),
                        )
                    })
                    .collect()
            }),
        },
        flags,
    }
}

pub(crate) fn book_add(ids: Ids, entries: &[BookEntry], replace: bool) -> cb::RecipeBookAdd {
    cb::RecipeBookAdd {
        entries: entries.iter().map(|found| entry(ids, found)).collect(),
        replace,
    }
}

pub(crate) fn book_settings(settings: &RecipeBookSettings) -> cb::RecipeBookSettings {
    let of = |kind| {
        let (open, filtering) = settings.get(kind);
        RecipeBookTypeSettings { open, filtering }
    };
    cb::RecipeBookSettings {
        crafting: of(BookKind::Crafting),
        furnace: of(BookKind::Furnace),
        blast_furnace: of(BookKind::BlastFurnace),
        smoker: of(BookKind::Smoker),
    }
}

fn text(key: &str) -> rspigot_protocol::types::Text {
    rspigot_protocol::types::Text(crate::text::to_nbt(&Component::translatable(
        key.to_owned(),
        Vec::new(),
    )))
}

fn positioned(ids: Ids, found: &Advancement) -> cb::PositionedAdvancement {
    cb::PositionedAdvancement {
        id: found.id.to_owned(),
        advancement: cb::AdvancementData {
            parent: found.parent.map(str::to_owned),
            display: found.display.map(|display| cb::AdvancementDisplay {
                title: text(display.title),
                description: text(display.description),
                icon: ItemStackTemplate {
                    item: client_id(ids, StaticRegistry::Item, i32::from(display.icon)),
                    count: 1,
                    components: DataComponentPatch::EMPTY,
                },
                frame: i32::from(display.frame),
                show_toast: display.show_toast,
                hidden: display.hidden,
                background: display.background.map(str::to_owned),
            }),
            requirements: found
                .requirements
                .iter()
                .map(|group| group.iter().map(|name| (*name).to_owned()).collect())
                .collect(),
            telemetry: found.telemetry,
        },
        x: found.display.map_or(0.0, |display| display.x),
        y: found.display.map_or(0.0, |display| display.y),
    }
}

pub(crate) fn advancements_update(
    ids: Ids,
    reset: bool,
    added: &[&'static Advancement],
    removed: &[&'static str],
    progress: &[(&'static str, CriterionProgress)],
    show: bool,
) -> cb::UpdateAdvancements {
    cb::UpdateAdvancements {
        reset,
        added: added.iter().map(|found| positioned(ids, found)).collect(),
        removed: removed.iter().map(|id| (*id).to_owned()).collect(),
        progress: progress
            .iter()
            .map(|(id, criteria)| cb::ProgressEntry {
                id: (*id).to_owned(),
                criteria: criteria
                    .iter()
                    .map(|(name, obtained)| cb::CriterionEntry {
                        name: (*name).to_owned(),
                        obtained: *obtained,
                    })
                    .collect(),
            })
            .collect(),
        show,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rspigot_core::events::BookEntry;
    use rspigot_items::{ItemId, ItemSet, ItemTag};
    use rspigot_protocol::Protocol;
    use rspigot_protocol::codec::{Encode, decode_exact};

    static LOGS: ItemTag = ItemTag {
        name: "minecraft:acacia_logs",
        items: &[ItemId(1), ItemId(2)],
    };

    fn entry_with(ingredients: Vec<ItemSet>) -> BookEntry {
        BookEntry {
            display_id: 7,
            display: BookDisplay::Shapeless {
                ingredients,
                result: BookStack {
                    item: ItemId(4),
                    count: 4,
                },
                station: ItemId(9),
            },
            group: 0,
            category: 0,
            requirements: Vec::new(),
            notify: false,
            highlight: false,
        }
    }

    #[test]
    fn a_tag_ingredient_is_sent_as_a_holder_set_tag_that_the_client_decodes() {
        let ids = rspigot_versions::Ids::of(Protocol::V26_3);
        let mut bytes = Vec::new();
        entry(ids, &entry_with(vec![ItemSet::Tag(&LOGS)])).encode(Protocol::V26_3, &mut bytes);
        let name = LOGS.name.as_bytes();
        let tag = [&[6u8, 0, name.len() as u8][..], name].concat();
        assert!(bytes.windows(tag.len()).any(|window| window == tag));
        let decoded: cb::RecipeBookEntry = decode_exact(Protocol::V26_3, &bytes).expect("decodes");
        assert_eq!(decoded, entry(ids, &entry_with(vec![ItemSet::Tag(&LOGS)])));
    }
}
