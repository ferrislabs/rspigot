use rspigot_blocks::BlockId;

use crate::{
    AttributeModifier, Craft, EquipmentSlot, Food, Item, ItemId, ItemSet, KineticCondition,
    KineticWeapon, ModifierOperation, Product, Rarity, SlotGroup, Tool, tags,
};

pub struct DiamondSpear;

impl Item for DiamondSpear {
    const NAME: &'static str = "minecraft:diamond_spear";
    const ID: ItemId = ItemId(1452);
    const CLASS: &'static str = "Item";
    const MAX_STACK_SIZE: u8 = 1;
    const MAX_DAMAGE: Option<u32> = Some(1561);
    const WEAPON_DAMAGE: Option<u32> = Some(1);
    const RARITY: Rarity = Rarity::Common;
    const BLOCK: Option<BlockId> = None;
    const TOOL: Option<Tool> = None;
    const FOOD: Option<Food> = None;
    const EQUIPPABLE: Option<EquipmentSlot> = None;
    const ENCHANTABLE: Option<u32> = Some(10);
    const REPAIRABLE: Option<ItemSet> = Some(ItemSet::Tag(&tags::ITEM_DIAMOND_TOOL_MATERIALS));
    const DAMAGE_RESISTANT: Option<&'static str> = None;
    const USE_REMAINDER: Option<ItemId> = None;
    const ATTRIBUTE_MODIFIERS: &'static [AttributeModifier] = &[
        AttributeModifier {
            attribute: "minecraft:attack_damage",
            id: "minecraft:base_attack_damage",
            amount: 3.0,
            operation: ModifierOperation::AddValue,
            slot: SlotGroup::Mainhand,
        },
        AttributeModifier {
            attribute: "minecraft:attack_speed",
            id: "minecraft:base_attack_speed",
            amount: -3.0476189851760864,
            operation: ModifierOperation::AddValue,
            slot: SlotGroup::Mainhand,
        },
    ];
    const KINETIC_WEAPON: Option<KineticWeapon> = Some(KineticWeapon {
        contact_cooldown_ticks: 10,
        delay_ticks: 10,
        damage_multiplier: 1.075,
        forward_movement: 0.38,
        damage: Some(KineticCondition {
            max_duration_ticks: 200,
            min_speed: 0.0,
            min_relative_speed: 4.6,
        }),
        knockback: Some(KineticCondition {
            max_duration_ticks: 130,
            min_speed: 5.1,
            min_relative_speed: 0.0,
        }),
        dismount: Some(KineticCondition {
            max_duration_ticks: 60,
            min_speed: 10.0,
            min_relative_speed: 0.0,
        }),
        sound: Some("minecraft:item.spear.use"),
        hit_sound: Some("minecraft:item.spear.hit"),
    });
    const CRAFTS: &'static [Craft] = &[
        Craft::Shaped {
            id: "minecraft:diamond_spear",
            width: 3,
            height: 3,
            symmetrical: false,
            cells: &[
                None,
                None,
                Some(ItemSet::Tag(&tags::ITEM_DIAMOND_TOOL_MATERIALS)),
                None,
                Some(ItemSet::Direct(&[ItemId(1060)])),
                None,
                Some(ItemSet::Direct(&[ItemId(1060)])),
                None,
                None,
            ],
            product: Product::of(1),
        },
        Craft::RepairItem { id: "minecraft:repair_item" },
    ];
    type Behavior = crate::family::Plain;
}
