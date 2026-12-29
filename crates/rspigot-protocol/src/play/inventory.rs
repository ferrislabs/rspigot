use crate::Protocol;
use crate::codec::{Decode, DecodeError, Encode, MAX_LIST_LEN, decode_len, encode_len};
use crate::ids::play::clientbound as id;
use crate::play::slot::{ComponentValue, ItemStack, ItemStackTemplate};
use crate::play::types::HolderSet;
use crate::play::wire::{List, Opt, Plain, UNBOUNDED, Var, read_var, wire_struct, write_var};
use crate::types::Text;

wire_struct! {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ContainerSetContent = id::CONTAINER_SET_CONTENT {
        pub container_id: i32 as Var,
        pub state_id: i32 as Var,
        pub items: Vec<ItemStack> as List<Plain, UNBOUNDED>,
        pub carried: ItemStack,
    }
}

wire_struct! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ContainerSetData = id::CONTAINER_SET_DATA {
        pub container_id: i32 as Var,
        pub id: i16,
        pub value: i16,
    }
}

wire_struct! {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct ContainerSetSlot = id::CONTAINER_SET_SLOT {
        pub container_id: i32 as Var,
        pub state_id: i32 as Var,
        pub slot: i16,
        pub item: ItemStack,
    }
}

wire_struct! {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct SetCursorItem = id::SET_CURSOR_ITEM {
        pub item: ItemStack,
    }
}

wire_struct! {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct SetPlayerInventory = id::SET_PLAYER_INVENTORY {
        pub slot: i32 as Var,
        pub item: ItemStack,
    }
}

wire_struct! {
    #[derive(Debug, Clone, PartialEq)]
    pub struct OpenScreen = id::OPEN_SCREEN {
        pub container_id: i32 as Var,
        pub menu: i32 as Var,
        pub title: Text,
    }
}

wire_struct! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct MountScreenOpen = id::MOUNT_SCREEN_OPEN {
        pub container_id: i32 as Var,
        pub inventory_columns: i32 as Var,
        pub entity_id: i32,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TradeCost {
    pub item: i32,
    pub count: i32,
    pub components: Vec<ComponentValue>,
}

impl Encode for TradeCost {
    fn encode(&self, _protocol: Protocol, out: &mut Vec<u8>) {
        write_var(self.item, out);
        write_var(self.count, out);
        encode_len(self.components.len(), out);
        for component in &self.components {
            write_var(component.type_id, out);
            out.extend_from_slice(&component.data);
        }
    }
}

impl Decode for TradeCost {
    fn decode(_protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        let item = read_var(input)?;
        let count = read_var(input)?;
        let components = decode_len(input, MAX_LIST_LEN)?;
        if components > 0 {
            return Err(DecodeError::InvalidValue {
                field: "trade cost component without length prefix",
                value: components as i64,
            });
        }
        Ok(Self {
            item,
            count,
            components: Vec::new(),
        })
    }
}

wire_struct! {
    #[derive(Debug, Clone, PartialEq)]
    pub struct TradeOffer {
        pub cost_a: TradeCost,
        pub result: ItemStack,
        pub cost_b: Option<TradeCost> as Opt<Plain>,
        pub out_of_stock: bool,
        pub uses: i32,
        pub max_uses: i32,
        pub xp: i32,
        pub special_price: i32,
        pub price_multiplier: f32,
        pub demand: i32,
    }
}

wire_struct! {
    #[derive(Debug, Clone, PartialEq)]
    pub struct MerchantOffers = id::MERCHANT_OFFERS {
        pub container_id: i32 as Var,
        pub offers: Vec<TradeOffer> as List<Plain, UNBOUNDED>,
        pub level: i32 as Var,
        pub xp: i32 as Var,
        pub show_progress: bool,
        pub can_restock: bool,
    }
}

wire_struct! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    pub struct ContainerClose = id::CONTAINER_CLOSE {
        pub container_id: i32 as Var,
    }
}

pub mod slot_display {
    pub const EMPTY: i32 = 0;
    pub const ANY_FUEL: i32 = 1;
    pub const WITH_ANY_POTION: i32 = 2;
    pub const ONLY_WITH_COMPONENT: i32 = 3;
    pub const ITEM: i32 = 4;
    pub const ITEM_STACK: i32 = 5;
    pub const TAG: i32 = 6;
    pub const DYED: i32 = 7;
    pub const SMITHING_TRIM: i32 = 8;
    pub const WITH_REMAINDER: i32 = 9;
    pub const COMPOSITE: i32 = 10;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SlotDisplay {
    Empty,
    AnyFuel,
    WithAnyPotion(Box<SlotDisplay>),
    OnlyWithComponent {
        source: Box<SlotDisplay>,
        component: i32,
    },
    Item(i32),
    ItemStack(ItemStackTemplate),
    Tag(HolderSet),
    Dyed {
        dye: Box<SlotDisplay>,
        target: Box<SlotDisplay>,
    },
    SmithingTrim {
        base: Box<SlotDisplay>,
        material: Box<SlotDisplay>,
        pattern: i32,
    },
    WithRemainder {
        input: Box<SlotDisplay>,
        remainder: Box<SlotDisplay>,
    },
    Composite(Vec<SlotDisplay>),
}

impl Encode for SlotDisplay {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        match self {
            Self::Empty => write_var(slot_display::EMPTY, out),
            Self::AnyFuel => write_var(slot_display::ANY_FUEL, out),
            Self::WithAnyPotion(display) => {
                write_var(slot_display::WITH_ANY_POTION, out);
                display.encode(protocol, out);
            }
            Self::OnlyWithComponent { source, component } => {
                write_var(slot_display::ONLY_WITH_COMPONENT, out);
                source.encode(protocol, out);
                write_var(*component, out);
            }
            Self::Item(item) => {
                write_var(slot_display::ITEM, out);
                write_var(*item, out);
            }
            Self::ItemStack(template) => {
                write_var(slot_display::ITEM_STACK, out);
                template.encode(protocol, out);
            }
            Self::Tag(HolderSet::Tag(name)) if protocol < Protocol::V26_3 => {
                write_var(slot_display::TAG, out);
                name.encode(protocol, out);
            }
            Self::Tag(HolderSet::Ids(ids)) if protocol < Protocol::V26_3 => {
                write_var(slot_display::COMPOSITE, out);
                encode_len(ids.len(), out);
                for id in ids {
                    write_var(slot_display::ITEM, out);
                    write_var(*id, out);
                }
            }
            Self::Tag(tag) => {
                write_var(slot_display::TAG, out);
                tag.encode(protocol, out);
            }
            Self::Dyed { dye, target } => {
                write_var(slot_display::DYED, out);
                dye.encode(protocol, out);
                target.encode(protocol, out);
            }
            Self::SmithingTrim {
                base,
                material,
                pattern,
            } => {
                write_var(slot_display::SMITHING_TRIM, out);
                base.encode(protocol, out);
                material.encode(protocol, out);
                write_var(*pattern + 1, out);
            }
            Self::WithRemainder { input, remainder } => {
                write_var(slot_display::WITH_REMAINDER, out);
                input.encode(protocol, out);
                remainder.encode(protocol, out);
            }
            Self::Composite(parts) => {
                write_var(slot_display::COMPOSITE, out);
                encode_len(parts.len(), out);
                for part in parts {
                    part.encode(protocol, out);
                }
            }
        }
    }
}

impl Decode for SlotDisplay {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(match read_var(input)? {
            slot_display::EMPTY => Self::Empty,
            slot_display::ANY_FUEL => Self::AnyFuel,
            slot_display::WITH_ANY_POTION => {
                Self::WithAnyPotion(Box::new(Self::decode(protocol, input)?))
            }
            slot_display::ONLY_WITH_COMPONENT => Self::OnlyWithComponent {
                source: Box::new(Self::decode(protocol, input)?),
                component: read_var(input)?,
            },
            slot_display::ITEM => Self::Item(read_var(input)?),
            slot_display::ITEM_STACK => {
                Self::ItemStack(ItemStackTemplate::decode(protocol, input)?)
            }
            slot_display::TAG if protocol < Protocol::V26_3 => {
                Self::Tag(HolderSet::Tag(String::decode(protocol, input)?))
            }
            slot_display::TAG => Self::Tag(HolderSet::decode(protocol, input)?),
            slot_display::DYED => Self::Dyed {
                dye: Box::new(Self::decode(protocol, input)?),
                target: Box::new(Self::decode(protocol, input)?),
            },
            slot_display::SMITHING_TRIM => Self::SmithingTrim {
                base: Box::new(Self::decode(protocol, input)?),
                material: Box::new(Self::decode(protocol, input)?),
                pattern: read_var(input)?.wrapping_sub(1),
            },
            slot_display::WITH_REMAINDER => Self::WithRemainder {
                input: Box::new(Self::decode(protocol, input)?),
                remainder: Box::new(Self::decode(protocol, input)?),
            },
            slot_display::COMPOSITE => {
                let len = decode_len(input, MAX_LIST_LEN)?;
                let mut parts = Vec::with_capacity(len.min(input.len()));
                for _ in 0..len {
                    parts.push(Self::decode(protocol, input)?);
                }
                Self::Composite(parts)
            }
            other => {
                return Err(DecodeError::InvalidValue {
                    field: "slot display type",
                    value: i64::from(other),
                });
            }
        })
    }
}

wire_struct! {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct RecipePropertySet {
        pub key: String,
        pub items: Vec<i32> as List<Var, UNBOUNDED>,
    }
}

wire_struct! {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct StonecutterEntry {
        pub input: HolderSet,
        pub display: SlotDisplay,
    }
}

wire_struct! {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct UpdateRecipes = id::UPDATE_RECIPES {
        pub property_sets: Vec<RecipePropertySet> as List<Plain, UNBOUNDED>,
        pub stonecutter: Vec<StonecutterEntry> as List<Plain, UNBOUNDED>,
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum RecipeDisplay {
    Shapeless {
        ingredients: Vec<SlotDisplay>,
        result: SlotDisplay,
        station: SlotDisplay,
    },
    Shaped {
        width: i32,
        height: i32,
        ingredients: Vec<SlotDisplay>,
        result: SlotDisplay,
        station: SlotDisplay,
    },
    Furnace {
        ingredient: SlotDisplay,
        fuel: SlotDisplay,
        result: SlotDisplay,
        station: SlotDisplay,
        duration: i32,
        experience: f32,
    },
    Stonecutter {
        input: SlotDisplay,
        result: SlotDisplay,
        station: SlotDisplay,
    },
    Smithing {
        template: SlotDisplay,
        base: SlotDisplay,
        addition: SlotDisplay,
        result: SlotDisplay,
        station: SlotDisplay,
    },
}

fn encode_displays(displays: &[SlotDisplay], protocol: Protocol, out: &mut Vec<u8>) {
    encode_len(displays.len(), out);
    for display in displays {
        display.encode(protocol, out);
    }
}

fn decode_displays(protocol: Protocol, input: &mut &[u8]) -> Result<Vec<SlotDisplay>, DecodeError> {
    let len = decode_len(input, MAX_LIST_LEN)?;
    let mut displays = Vec::with_capacity(len.min(input.len()));
    for _ in 0..len {
        displays.push(SlotDisplay::decode(protocol, input)?);
    }
    Ok(displays)
}

impl Encode for RecipeDisplay {
    fn encode(&self, protocol: Protocol, out: &mut Vec<u8>) {
        match self {
            Self::Shapeless {
                ingredients,
                result,
                station,
            } => {
                write_var(0, out);
                encode_displays(ingredients, protocol, out);
                result.encode(protocol, out);
                station.encode(protocol, out);
            }
            Self::Shaped {
                width,
                height,
                ingredients,
                result,
                station,
            } => {
                write_var(1, out);
                write_var(*width, out);
                write_var(*height, out);
                encode_displays(ingredients, protocol, out);
                result.encode(protocol, out);
                station.encode(protocol, out);
            }
            Self::Furnace {
                ingredient,
                fuel,
                result,
                station,
                duration,
                experience,
            } => {
                write_var(2, out);
                ingredient.encode(protocol, out);
                fuel.encode(protocol, out);
                result.encode(protocol, out);
                station.encode(protocol, out);
                write_var(*duration, out);
                experience.encode(protocol, out);
            }
            Self::Stonecutter {
                input,
                result,
                station,
            } => {
                write_var(3, out);
                input.encode(protocol, out);
                result.encode(protocol, out);
                station.encode(protocol, out);
            }
            Self::Smithing {
                template,
                base,
                addition,
                result,
                station,
            } => {
                write_var(4, out);
                template.encode(protocol, out);
                base.encode(protocol, out);
                addition.encode(protocol, out);
                result.encode(protocol, out);
                station.encode(protocol, out);
            }
        }
    }
}

impl Decode for RecipeDisplay {
    fn decode(protocol: Protocol, input: &mut &[u8]) -> Result<Self, DecodeError> {
        Ok(match read_var(input)? {
            0 => Self::Shapeless {
                ingredients: decode_displays(protocol, input)?,
                result: SlotDisplay::decode(protocol, input)?,
                station: SlotDisplay::decode(protocol, input)?,
            },
            1 => Self::Shaped {
                width: read_var(input)?,
                height: read_var(input)?,
                ingredients: decode_displays(protocol, input)?,
                result: SlotDisplay::decode(protocol, input)?,
                station: SlotDisplay::decode(protocol, input)?,
            },
            2 => Self::Furnace {
                ingredient: SlotDisplay::decode(protocol, input)?,
                fuel: SlotDisplay::decode(protocol, input)?,
                result: SlotDisplay::decode(protocol, input)?,
                station: SlotDisplay::decode(protocol, input)?,
                duration: read_var(input)?,
                experience: f32::decode(protocol, input)?,
            },
            3 => Self::Stonecutter {
                input: SlotDisplay::decode(protocol, input)?,
                result: SlotDisplay::decode(protocol, input)?,
                station: SlotDisplay::decode(protocol, input)?,
            },
            4 => Self::Smithing {
                template: SlotDisplay::decode(protocol, input)?,
                base: SlotDisplay::decode(protocol, input)?,
                addition: SlotDisplay::decode(protocol, input)?,
                result: SlotDisplay::decode(protocol, input)?,
                station: SlotDisplay::decode(protocol, input)?,
            },
            other => {
                return Err(DecodeError::InvalidValue {
                    field: "recipe display type",
                    value: i64::from(other),
                });
            }
        })
    }
}

wire_struct! {
    #[derive(Debug, Clone, PartialEq)]
    pub struct RecipeDisplayEntry {
        pub display_id: i32 as Var,
        pub display: RecipeDisplay,
        pub group: i32 as Var,
        pub category: i32 as Var,
        pub requirements: Option<Vec<HolderSet>> as Opt<List<Plain, UNBOUNDED>>,
    }
}

wire_struct! {
    #[derive(Debug, Clone, PartialEq)]
    pub struct RecipeBookEntry {
        pub entry: RecipeDisplayEntry,
        pub flags: u8,
    }
}

wire_struct! {
    #[derive(Debug, Clone, PartialEq)]
    pub struct RecipeBookAdd = id::RECIPE_BOOK_ADD {
        pub entries: Vec<RecipeBookEntry> as List<Plain, UNBOUNDED>,
        pub replace: bool,
    }
}

wire_struct! {
    #[derive(Debug, Clone, PartialEq, Eq)]
    pub struct RecipeBookRemove = id::RECIPE_BOOK_REMOVE {
        pub recipes: Vec<i32> as List<Var, UNBOUNDED>,
    }
}

wire_struct! {
    #[derive(Debug, Clone, PartialEq)]
    pub struct PlaceGhostRecipe = id::PLACE_GHOST_RECIPE {
        pub container_id: i32 as Var,
        pub display: RecipeDisplay,
    }
}

pub mod recipe_book_flags {
    pub const NOTIFICATION: u8 = 1;
    pub const HIGHLIGHT: u8 = 2;
}

wire_struct! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct RecipeBookTypeSettings {
        pub open: bool,
        pub filtering: bool,
    }
}

wire_struct! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
    pub struct RecipeBookSettings = id::RECIPE_BOOK_SETTINGS {
        pub crafting: RecipeBookTypeSettings,
        pub furnace: RecipeBookTypeSettings,
        pub blast_furnace: RecipeBookTypeSettings,
        pub smoker: RecipeBookTypeSettings,
    }
}

#[cfg(test)]
mod tests {
    use rspigot_nbt::Tag;

    use super::*;
    use crate::codec::decode_exact;
    use crate::play::slot::DataComponentPatch;
    use crate::play::wire::testing::roundtrip;

    #[test]
    fn a_composite_display_lists_its_parts_and_a_tag_is_a_holder_set() {
        let display = SlotDisplay::Composite(vec![SlotDisplay::Item(3), SlotDisplay::Empty]);
        assert_eq!(roundtrip(&display), vec![10, 2, 4, 3, 0]);
        let tag = roundtrip(&SlotDisplay::Tag(HolderSet::Tag("a:b".into())));
        assert_eq!(tag, vec![6, 0, 3, b'a', b':', b'b']);
        let direct = roundtrip(&SlotDisplay::Tag(HolderSet::Ids(vec![1, 2])));
        assert_eq!(direct, vec![6, 3, 1, 2]);
    }

    #[test]
    fn a_shaped_display_carries_its_size_cells_result_and_station() {
        let display = RecipeDisplay::Shaped {
            width: 2,
            height: 1,
            ingredients: vec![SlotDisplay::Item(1), SlotDisplay::Empty],
            result: SlotDisplay::Item(2),
            station: SlotDisplay::Item(3),
        };
        assert_eq!(roundtrip(&display), vec![1, 2, 1, 2, 4, 1, 0, 4, 2, 4, 3]);
    }

    #[test]
    fn every_slot_display_type_round_trips_with_the_jar_field_order() {
        let item = || Box::new(SlotDisplay::Item(7));
        assert_eq!(roundtrip(&SlotDisplay::Empty), vec![0]);
        assert_eq!(roundtrip(&SlotDisplay::AnyFuel), vec![1]);
        assert_eq!(
            roundtrip(&SlotDisplay::WithAnyPotion(item())),
            vec![2, 4, 7]
        );
        assert_eq!(
            roundtrip(&SlotDisplay::OnlyWithComponent {
                source: item(),
                component: 46,
            }),
            vec![3, 4, 7, 46]
        );
        assert_eq!(roundtrip(&SlotDisplay::Item(9)), vec![4, 9]);
        let stack = SlotDisplay::ItemStack(ItemStackTemplate {
            item: 5,
            count: 2,
            components: DataComponentPatch::EMPTY,
        });
        assert_eq!(roundtrip(&stack), vec![5, 5, 2, 0, 0]);
        assert_eq!(
            roundtrip(&SlotDisplay::Tag(HolderSet::Tag("a:b".into()))),
            vec![6, 0, 3, b'a', b':', b'b']
        );
        assert_eq!(
            roundtrip(&SlotDisplay::Dyed {
                dye: item(),
                target: Box::new(SlotDisplay::Item(8)),
            }),
            vec![7, 4, 7, 4, 8]
        );
        assert_eq!(
            roundtrip(&SlotDisplay::SmithingTrim {
                base: item(),
                material: Box::new(SlotDisplay::Item(8)),
                pattern: 3,
            }),
            vec![8, 4, 7, 4, 8, 4]
        );
        assert_eq!(
            roundtrip(&SlotDisplay::WithRemainder {
                input: item(),
                remainder: Box::new(SlotDisplay::Item(8)),
            }),
            vec![9, 4, 7, 4, 8]
        );
        assert_eq!(
            roundtrip(&SlotDisplay::Composite(vec![SlotDisplay::Item(3)])),
            vec![10, 1, 4, 3]
        );
    }

    #[test]
    fn every_recipe_display_type_round_trips_with_the_jar_field_order() {
        let item = |id| SlotDisplay::Item(id);
        assert_eq!(
            roundtrip(&RecipeDisplay::Shapeless {
                ingredients: vec![item(1)],
                result: item(2),
                station: item(3),
            }),
            vec![0, 1, 4, 1, 4, 2, 4, 3]
        );
        assert_eq!(
            roundtrip(&RecipeDisplay::Shaped {
                width: 1,
                height: 1,
                ingredients: vec![item(1)],
                result: item(2),
                station: item(3),
            }),
            vec![1, 1, 1, 1, 4, 1, 4, 2, 4, 3]
        );
        let furnace = RecipeDisplay::Furnace {
            ingredient: item(1),
            fuel: SlotDisplay::AnyFuel,
            result: item(2),
            station: item(3),
            duration: 200,
            experience: 0.5,
        };
        let bytes = roundtrip(&furnace);
        assert_eq!(&bytes[..9], &[2, 4, 1, 1, 4, 2, 4, 3, 0xC8]);
        assert_eq!(
            roundtrip(&RecipeDisplay::Stonecutter {
                input: item(1),
                result: item(2),
                station: item(3),
            }),
            vec![3, 4, 1, 4, 2, 4, 3]
        );
        assert_eq!(
            roundtrip(&RecipeDisplay::Smithing {
                template: item(1),
                base: item(2),
                addition: item(3),
                result: item(4),
                station: item(5),
            }),
            vec![4, 4, 1, 4, 2, 4, 3, 4, 4, 4, 5]
        );
    }

    #[test]
    fn a_book_entry_without_requirements_ends_on_a_false_flag_and_the_notification_byte() {
        let packet = RecipeBookAdd {
            entries: vec![RecipeBookEntry {
                entry: RecipeDisplayEntry {
                    display_id: 5,
                    display: RecipeDisplay::Shapeless {
                        ingredients: vec![SlotDisplay::Item(1)],
                        result: SlotDisplay::Item(2),
                        station: SlotDisplay::Item(3),
                    },
                    group: 0,
                    category: 3,
                    requirements: None,
                },
                flags: recipe_book_flags::NOTIFICATION | recipe_book_flags::HIGHLIGHT,
            }],
            replace: false,
        };
        assert_eq!(
            roundtrip(&packet),
            vec![1, 5, 0, 1, 4, 1, 4, 2, 4, 3, 0, 3, 0, 3, 0]
        );
    }

    #[test]
    fn container_content_layout() {
        let packet = ContainerSetContent {
            container_id: 0,
            state_id: 3,
            items: vec![ItemStack::EMPTY, ItemStack::new(1, 64)],
            carried: ItemStack::EMPTY,
        };
        assert_eq!(roundtrip(&packet), vec![0, 3, 2, 0, 64, 1, 0, 0, 0]);
        let slot = ContainerSetSlot {
            container_id: -1,
            state_id: 0,
            slot: 36,
            item: ItemStack::new(1, 1),
        };
        assert_eq!(
            roundtrip(&slot),
            vec![0xFF, 0xFF, 0xFF, 0xFF, 0x0F, 0, 0, 36, 1, 1, 0, 0]
        );
    }

    #[test]
    fn single_item_packets() {
        assert_eq!(
            roundtrip(&SetCursorItem {
                item: ItemStack::EMPTY
            }),
            vec![0]
        );
        assert_eq!(
            roundtrip(&SetPlayerInventory {
                slot: 40,
                item: ItemStack::new(1, 2)
            }),
            vec![40, 2, 1, 0, 0]
        );
        assert_eq!(roundtrip(&ContainerClose { container_id: 1 }), vec![1]);
        assert_eq!(
            roundtrip(&MountScreenOpen {
                container_id: 3,
                inventory_columns: 5,
                entity_id: 258
            }),
            vec![3, 5, 0, 0, 1, 2]
        );
        let screen = OpenScreen {
            container_id: 1,
            menu: 2,
            title: Text(Tag::String("Chest".into())),
        };
        assert_eq!(
            roundtrip(&screen),
            vec![1, 2, 8, 0, 5, b'C', b'h', b'e', b's', b't']
        );
    }

    #[test]
    fn merchant_offers_layout() {
        let offer = TradeOffer {
            cost_a: TradeCost {
                item: 7,
                count: 3,
                components: Vec::new(),
            },
            result: ItemStack::new(9, 2),
            cost_b: Some(TradeCost {
                item: 8,
                count: 1,
                components: Vec::new(),
            }),
            out_of_stock: true,
            uses: 4,
            max_uses: 12,
            xp: 5,
            special_price: -1,
            price_multiplier: 0.5,
            demand: 2,
        };
        let packet = MerchantOffers {
            container_id: 3,
            offers: vec![offer],
            level: 2,
            xp: 17,
            show_progress: true,
            can_restock: false,
        };
        let bytes = roundtrip(&packet);
        assert_eq!(&bytes[..2], &[3, 1]);
        assert_eq!(&bytes[2..6], &[7, 3, 0, 2]);
        assert_eq!(&bytes[6..9], &[9, 0, 0]);
        assert_eq!(&bytes[9..14], &[1, 8, 1, 0, 1]);
        assert_eq!(&bytes[14..18], &[0, 0, 0, 4]);
        assert_eq!(&bytes[18..22], &[0, 0, 0, 12]);
        assert_eq!(&bytes[22..26], &[0, 0, 0, 5]);
        assert_eq!(&bytes[26..30], &[0xFF, 0xFF, 0xFF, 0xFF]);
        assert_eq!(&bytes[30..34], &0.5f32.to_be_bytes());
        assert_eq!(&bytes[34..38], &[0, 0, 0, 2]);
        assert_eq!(&bytes[38..], &[2, 17, 1, 0]);
    }

    #[test]
    fn a_cost_with_components_writes_them_without_a_length() {
        let cost = TradeCost {
            item: 1,
            count: 1,
            components: vec![ComponentValue {
                type_id: 5,
                data: vec![0xAA, 0xBB],
            }],
        };
        let mut out = Vec::new();
        cost.encode(Protocol::V26_3, &mut out);
        assert_eq!(out, vec![1, 1, 1, 5, 0xAA, 0xBB]);
        assert!(decode_exact::<TradeCost>(Protocol::V26_3, &out).is_err());
    }

    #[test]
    fn recipes_layout() {
        let packet = UpdateRecipes {
            property_sets: vec![RecipePropertySet {
                key: "minecraft:furnace_input".into(),
                items: vec![1, 2],
            }],
            stonecutter: vec![StonecutterEntry {
                input: HolderSet::Ids(vec![1]),
                display: SlotDisplay::ItemStack(ItemStackTemplate {
                    item: 3,
                    count: 2,
                    components: DataComponentPatch::EMPTY,
                }),
            }],
        };
        let bytes = roundtrip(&packet);
        assert_eq!(&bytes[..2], &[1, 23]);
        assert_eq!(&bytes[25..28], &[2, 1, 2]);
        assert_eq!(&bytes[28..], &[1, 2, 1, 5, 3, 2, 0, 0]);
        for display in [
            SlotDisplay::Empty,
            SlotDisplay::AnyFuel,
            SlotDisplay::Item(5),
            SlotDisplay::Tag(HolderSet::Tag("minecraft:planks".into())),
        ] {
            roundtrip(&display);
        }
        assert!(decode_exact::<SlotDisplay>(Protocol::V26_3, &[9, 0]).is_err());
    }

    #[test]
    fn recipe_book_settings_are_eight_booleans() {
        let settings = RecipeBookSettings {
            crafting: RecipeBookTypeSettings {
                open: true,
                filtering: false,
            },
            smoker: RecipeBookTypeSettings {
                open: false,
                filtering: true,
            },
            ..RecipeBookSettings::default()
        };
        assert_eq!(roundtrip(&settings), vec![1, 0, 0, 0, 0, 0, 0, 1]);
    }
}
