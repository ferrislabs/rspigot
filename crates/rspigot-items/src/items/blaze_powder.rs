use rspigot_blocks::BlockId;

use crate::{
    AttributeModifier, BrewingFuel, Craft, EquipmentSlot, Food, Item, ItemId, ItemSet, Product,
    Rarity, Tool,
};

pub struct BlazePowder;

impl Item for BlazePowder {
    const NAME: &'static str = "minecraft:blaze_powder";
    const ID: ItemId = ItemId(1274);
    const CLASS: &'static str = "Item";
    const MAX_STACK_SIZE: u8 = 64;
    const MAX_DAMAGE: Option<u32> = None;
    const WEAPON_DAMAGE: Option<u32> = None;
    const RARITY: Rarity = Rarity::Common;
    const BLOCK: Option<BlockId> = None;
    const TOOL: Option<Tool> = None;
    const FOOD: Option<Food> = None;
    const EQUIPPABLE: Option<EquipmentSlot> = None;
    const ENCHANTABLE: Option<u32> = None;
    const REPAIRABLE: Option<ItemSet> = None;
    const DAMAGE_RESISTANT: Option<&'static str> = None;
    const USE_REMAINDER: Option<ItemId> = None;
    const ATTRIBUTE_MODIFIERS: &'static [AttributeModifier] = &[];
    const BREWING_FUEL: Option<BrewingFuel> = Some(BrewingFuel { uses: 20, speed: 1.0 });
    const CRAFTS: &'static [Craft] = &[Craft::Shapeless {
        id: "minecraft:blaze_powder",
        ingredients: &[ItemSet::Direct(&[ItemId(1266)])],
        product: Product::of(2),
    }];
    type Behavior = crate::family::Plain;
}
