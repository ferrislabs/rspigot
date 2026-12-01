use rspigot_blocks::BlockId;

use crate::{
    AttributeModifier, Craft, EquipmentSlot, Food, Item, ItemId, ItemSet, KineticCondition,
    KineticWeapon, ModifierOperation, Rarity, SlotGroup, Tool, tags,
};

pub struct NetheriteSpear;

impl Item for NetheriteSpear {
    const NAME: &'static str = "minecraft:netherite_spear";
    const ID: ItemId = ItemId(1453);
    const CLASS: &'static str = "Item";
    const MAX_STACK_SIZE: u8 = 1;
    const MAX_DAMAGE: Option<u32> = Some(2031);
    const WEAPON_DAMAGE: Option<u32> = Some(1);
    const RARITY: Rarity = Rarity::Common;
    const BLOCK: Option<BlockId> = None;
    const TOOL: Option<Tool> = None;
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
            amount: 4.0,
            operation: ModifierOperation::AddValue,
            slot: SlotGroup::Mainhand,
        },
        AttributeModifier {
            attribute: "minecraft:attack_speed",
            id: "minecraft:base_attack_speed",
            amount: -3.13043475151062,
            operation: ModifierOperation::AddValue,
            slot: SlotGroup::Mainhand,
        },
    ];
    const KINETIC_WEAPON: Option<KineticWeapon> = Some(KineticWeapon {
        contact_cooldown_ticks: 10,
        delay_ticks: 8,
        damage_multiplier: 1.2,
        forward_movement: 0.38,
        damage: Some(KineticCondition {
            max_duration_ticks: 175,
            min_speed: 0.0,
            min_relative_speed: 4.6,
        }),
        knockback: Some(KineticCondition {
            max_duration_ticks: 110,
            min_speed: 5.1,
            min_relative_speed: 0.0,
        }),
        dismount: Some(KineticCondition {
            max_duration_ticks: 50,
            min_speed: 9.0,
            min_relative_speed: 0.0,
        }),
        sound: Some("minecraft:item.spear.use"),
        hit_sound: Some("minecraft:item.spear.hit"),
    });
    const CRAFTS: &'static [Craft] = &[
        Craft::SmithingTransform {
            id: "minecraft:netherite_spear_smithing",
            template: ItemSet::Direct(&[ItemId(1579)]),
            base: ItemSet::Direct(&[ItemId(1452)]),
            addition: ItemSet::Tag(&tags::ITEM_NETHERITE_TOOL_MATERIALS),
        },
        Craft::RepairItem { id: "minecraft:repair_item" },
    ];
    type Behavior = crate::family::Plain;
}
