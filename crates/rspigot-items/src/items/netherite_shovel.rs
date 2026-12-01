use rspigot_blocks::BlockId;

use crate::{
    AttributeModifier, BlockSet, Craft, EquipmentSlot, Food, Item, ItemId, ItemSet,
    ModifierOperation, Rarity, SlotGroup, Tool, ToolRule, tags,
};

pub struct NetheriteShovel;

impl Item for NetheriteShovel {
    const NAME: &'static str = "minecraft:netherite_shovel";
    const ID: ItemId = ItemId(1056);
    const CLASS: &'static str = "Item";
    const MAX_STACK_SIZE: u8 = 1;
    const MAX_DAMAGE: Option<u32> = Some(2031);
    const WEAPON_DAMAGE: Option<u32> = Some(2);
    const RARITY: Rarity = Rarity::Common;
    const BLOCK: Option<BlockId> = None;
    const TOOL: Option<Tool> = Some(Tool {
        rules: &[
            ToolRule {
                blocks: BlockSet::Tag(&tags::BLOCK_INCORRECT_FOR_NETHERITE_TOOL),
                speed: None,
                correct_for_drops: Some(false),
            },
            ToolRule {
                blocks: BlockSet::Tag(&tags::BLOCK_MINEABLE_SHOVEL),
                speed: Some(9.0),
                correct_for_drops: Some(true),
            },
        ],
        default_mining_speed: 1.0,
        damage_per_block: 1,
        can_destroy_blocks_in_creative: true,
    });
    const FOOD: Option<Food> = None;
    const EQUIPPABLE: Option<EquipmentSlot> = None;
    const ENCHANTABLE: Option<u32> = Some(15);
    const REPAIRABLE: Option<ItemSet> = Some(ItemSet::Tag(&tags::ITEM_NETHERITE_TOOL_MATERIALS));
    const DAMAGE_RESISTANT: Option<&'static str> = Some("minecraft:is_fire");
    const USE_REMAINDER: Option<ItemId> = None;
    const ATTRIBUTE_MODIFIERS: &'static [AttributeModifier] = &[
        AttributeModifier {
            attribute: "minecraft:attack_damage",
            id: "minecraft:base_attack_damage",
            amount: 5.5,
            operation: ModifierOperation::AddValue,
            slot: SlotGroup::Mainhand,
        },
        AttributeModifier {
            attribute: "minecraft:attack_speed",
            id: "minecraft:base_attack_speed",
            amount: -3.0,
            operation: ModifierOperation::AddValue,
            slot: SlotGroup::Mainhand,
        },
    ];
    const BLOCK_TRANSFORMER: Option<&'static str> = Some("minecraft:shovel");
    const CRAFTS: &'static [Craft] = &[
        Craft::SmithingTransform {
            id: "minecraft:netherite_shovel_smithing",
            template: ItemSet::Direct(&[ItemId(1579)]),
            base: ItemSet::Direct(&[ItemId(1051)]),
            addition: ItemSet::Tag(&tags::ITEM_NETHERITE_TOOL_MATERIALS),
        },
        Craft::RepairItem { id: "minecraft:repair_item" },
    ];
    type Behavior = crate::family::Plain;
}
