use rspigot_protocol::Protocol;

pub const REFERENCE: Protocol = Protocol::V26_3;

pub(crate) const ENTRY_COUNTS: [i32; 95] = [
    26, 40, 15, 1286, 49, 16, 10, 62, 5, 28, 23, 31, 14, 78, 15, 122, 16, 9, 2, 5, 31, 15, 6, 16,
    3, 6, 25, 161, 51, 4, 5, 61, 59, 6, 69, 4, 8, 1658, 20, 42, 2, 9, 2, 40, 115, 25, 40, 3, 21,
    128, 2, 2, 21, 3, 2, 46, 13, 5, 22, 8, 4, 10, 24, 11, 6, 1991, 3, 9, 7, 1, 2, 11, 58, 15, 7, 4,
    10, 2, 3, 44, 2, 58, 12, 11, 5, 18, 3, 1, 56, 3, 5, 11, 16, 11, 10,
];

pub(crate) const BLOCK_STATE_COUNT: u32 = 35723;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum StaticRegistry {
    Activity,
    Attribute,
    AttributeType,
    Block,
    BlockEntityType,
    BlockPredicateType,
    ChunkStatus,
    CommandArgumentType,
    ConsumeEffectType,
    ContextFloatProviderType,
    ContextIntProviderType,
    ContextKeySet,
    CreativeModeTab,
    CustomStat,
    DataComponentPredicateType,
    DataComponentType,
    DebugSubscription,
    DialogActionType,
    DialogBodyType,
    DialogType,
    EnchantmentEffectComponentType,
    EnchantmentEntityEffectType,
    EnchantmentLevelBasedValueType,
    EnchantmentLocationBasedEffectType,
    EnchantmentProviderType,
    EnchantmentValueEffectType,
    EntitySubPredicateType,
    EntityType,
    EnvironmentAttribute,
    FloatProviderType,
    Fluid,
    GameEvent,
    GameRule,
    HeightProviderType,
    IncomingRpcMethods,
    InputControlType,
    IntProviderType,
    Item,
    LootConditionType,
    LootFunctionType,
    LootNbtProviderType,
    LootPoolEntryType,
    LootScoreProviderType,
    MapDecorationType,
    MemoryModuleType,
    Menu,
    MobEffect,
    NumberFormatType,
    OutgoingRpcMethods,
    ParticleType,
    PermissionCheckType,
    PermissionType,
    PointOfInterestType,
    PosRuleTest,
    PositionSourceType,
    Potion,
    RecipeBookCategory,
    RecipeDisplay,
    RecipeSerializer,
    RecipeType,
    RuleBlockEntityModifier,
    RuleTest,
    SensorType,
    SlotDisplay,
    SlotSourceType,
    SoundEvent,
    SpawnConditionType,
    StatType,
    TestEnvironmentDefinitionType,
    TestFunction,
    TestInstanceType,
    TicketType,
    TriggerType,
    VillagerProfession,
    VillagerType,
    WorldgenBiomeSource,
    WorldgenBlockStateProviderType,
    WorldgenCarverType,
    WorldgenChunkGenerator,
    WorldgenDensityFunctionType,
    WorldgenFeatureSizeType,
    WorldgenFeatureType,
    WorldgenFoliagePlacerType,
    WorldgenMaterialConditionType,
    WorldgenMaterialRuleType,
    WorldgenPlacementModifierType,
    WorldgenPoolAliasBinding,
    WorldgenRootPlacerType,
    WorldgenStructurePiece,
    WorldgenStructurePlacement,
    WorldgenStructurePoolElement,
    WorldgenStructureProcessor,
    WorldgenStructureType,
    WorldgenTreeDecoratorType,
    WorldgenTrunkPlacerType,
}

impl StaticRegistry {
    pub const ALL: &'static [StaticRegistry] = &[
        StaticRegistry::Activity,
        StaticRegistry::Attribute,
        StaticRegistry::AttributeType,
        StaticRegistry::Block,
        StaticRegistry::BlockEntityType,
        StaticRegistry::BlockPredicateType,
        StaticRegistry::ChunkStatus,
        StaticRegistry::CommandArgumentType,
        StaticRegistry::ConsumeEffectType,
        StaticRegistry::ContextFloatProviderType,
        StaticRegistry::ContextIntProviderType,
        StaticRegistry::ContextKeySet,
        StaticRegistry::CreativeModeTab,
        StaticRegistry::CustomStat,
        StaticRegistry::DataComponentPredicateType,
        StaticRegistry::DataComponentType,
        StaticRegistry::DebugSubscription,
        StaticRegistry::DialogActionType,
        StaticRegistry::DialogBodyType,
        StaticRegistry::DialogType,
        StaticRegistry::EnchantmentEffectComponentType,
        StaticRegistry::EnchantmentEntityEffectType,
        StaticRegistry::EnchantmentLevelBasedValueType,
        StaticRegistry::EnchantmentLocationBasedEffectType,
        StaticRegistry::EnchantmentProviderType,
        StaticRegistry::EnchantmentValueEffectType,
        StaticRegistry::EntitySubPredicateType,
        StaticRegistry::EntityType,
        StaticRegistry::EnvironmentAttribute,
        StaticRegistry::FloatProviderType,
        StaticRegistry::Fluid,
        StaticRegistry::GameEvent,
        StaticRegistry::GameRule,
        StaticRegistry::HeightProviderType,
        StaticRegistry::IncomingRpcMethods,
        StaticRegistry::InputControlType,
        StaticRegistry::IntProviderType,
        StaticRegistry::Item,
        StaticRegistry::LootConditionType,
        StaticRegistry::LootFunctionType,
        StaticRegistry::LootNbtProviderType,
        StaticRegistry::LootPoolEntryType,
        StaticRegistry::LootScoreProviderType,
        StaticRegistry::MapDecorationType,
        StaticRegistry::MemoryModuleType,
        StaticRegistry::Menu,
        StaticRegistry::MobEffect,
        StaticRegistry::NumberFormatType,
        StaticRegistry::OutgoingRpcMethods,
        StaticRegistry::ParticleType,
        StaticRegistry::PermissionCheckType,
        StaticRegistry::PermissionType,
        StaticRegistry::PointOfInterestType,
        StaticRegistry::PosRuleTest,
        StaticRegistry::PositionSourceType,
        StaticRegistry::Potion,
        StaticRegistry::RecipeBookCategory,
        StaticRegistry::RecipeDisplay,
        StaticRegistry::RecipeSerializer,
        StaticRegistry::RecipeType,
        StaticRegistry::RuleBlockEntityModifier,
        StaticRegistry::RuleTest,
        StaticRegistry::SensorType,
        StaticRegistry::SlotDisplay,
        StaticRegistry::SlotSourceType,
        StaticRegistry::SoundEvent,
        StaticRegistry::SpawnConditionType,
        StaticRegistry::StatType,
        StaticRegistry::TestEnvironmentDefinitionType,
        StaticRegistry::TestFunction,
        StaticRegistry::TestInstanceType,
        StaticRegistry::TicketType,
        StaticRegistry::TriggerType,
        StaticRegistry::VillagerProfession,
        StaticRegistry::VillagerType,
        StaticRegistry::WorldgenBiomeSource,
        StaticRegistry::WorldgenBlockStateProviderType,
        StaticRegistry::WorldgenCarverType,
        StaticRegistry::WorldgenChunkGenerator,
        StaticRegistry::WorldgenDensityFunctionType,
        StaticRegistry::WorldgenFeatureSizeType,
        StaticRegistry::WorldgenFeatureType,
        StaticRegistry::WorldgenFoliagePlacerType,
        StaticRegistry::WorldgenMaterialConditionType,
        StaticRegistry::WorldgenMaterialRuleType,
        StaticRegistry::WorldgenPlacementModifierType,
        StaticRegistry::WorldgenPoolAliasBinding,
        StaticRegistry::WorldgenRootPlacerType,
        StaticRegistry::WorldgenStructurePiece,
        StaticRegistry::WorldgenStructurePlacement,
        StaticRegistry::WorldgenStructurePoolElement,
        StaticRegistry::WorldgenStructureProcessor,
        StaticRegistry::WorldgenStructureType,
        StaticRegistry::WorldgenTreeDecoratorType,
        StaticRegistry::WorldgenTrunkPlacerType,
    ];

    pub fn from_name(name: &str) -> Option<StaticRegistry> {
        match name {
            "minecraft:activity" => Some(StaticRegistry::Activity),
            "minecraft:attribute" => Some(StaticRegistry::Attribute),
            "minecraft:attribute_type" => Some(StaticRegistry::AttributeType),
            "minecraft:block" => Some(StaticRegistry::Block),
            "minecraft:block_entity_type" => Some(StaticRegistry::BlockEntityType),
            "minecraft:block_predicate_type" => Some(StaticRegistry::BlockPredicateType),
            "minecraft:chunk_status" => Some(StaticRegistry::ChunkStatus),
            "minecraft:command_argument_type" => Some(StaticRegistry::CommandArgumentType),
            "minecraft:consume_effect_type" => Some(StaticRegistry::ConsumeEffectType),
            "minecraft:context_float_provider_type" => {
                Some(StaticRegistry::ContextFloatProviderType)
            }
            "minecraft:context_int_provider_type" => Some(StaticRegistry::ContextIntProviderType),
            "minecraft:context_key_set" => Some(StaticRegistry::ContextKeySet),
            "minecraft:creative_mode_tab" => Some(StaticRegistry::CreativeModeTab),
            "minecraft:custom_stat" => Some(StaticRegistry::CustomStat),
            "minecraft:data_component_predicate_type" => {
                Some(StaticRegistry::DataComponentPredicateType)
            }
            "minecraft:data_component_type" => Some(StaticRegistry::DataComponentType),
            "minecraft:debug_subscription" => Some(StaticRegistry::DebugSubscription),
            "minecraft:dialog_action_type" => Some(StaticRegistry::DialogActionType),
            "minecraft:dialog_body_type" => Some(StaticRegistry::DialogBodyType),
            "minecraft:dialog_type" => Some(StaticRegistry::DialogType),
            "minecraft:enchantment_effect_component_type" => {
                Some(StaticRegistry::EnchantmentEffectComponentType)
            }
            "minecraft:enchantment_entity_effect_type" => {
                Some(StaticRegistry::EnchantmentEntityEffectType)
            }
            "minecraft:enchantment_level_based_value_type" => {
                Some(StaticRegistry::EnchantmentLevelBasedValueType)
            }
            "minecraft:enchantment_location_based_effect_type" => {
                Some(StaticRegistry::EnchantmentLocationBasedEffectType)
            }
            "minecraft:enchantment_provider_type" => Some(StaticRegistry::EnchantmentProviderType),
            "minecraft:enchantment_value_effect_type" => {
                Some(StaticRegistry::EnchantmentValueEffectType)
            }
            "minecraft:entity_sub_predicate_type" => Some(StaticRegistry::EntitySubPredicateType),
            "minecraft:entity_type" => Some(StaticRegistry::EntityType),
            "minecraft:environment_attribute" => Some(StaticRegistry::EnvironmentAttribute),
            "minecraft:float_provider_type" => Some(StaticRegistry::FloatProviderType),
            "minecraft:fluid" => Some(StaticRegistry::Fluid),
            "minecraft:game_event" => Some(StaticRegistry::GameEvent),
            "minecraft:game_rule" => Some(StaticRegistry::GameRule),
            "minecraft:height_provider_type" => Some(StaticRegistry::HeightProviderType),
            "minecraft:incoming_rpc_methods" => Some(StaticRegistry::IncomingRpcMethods),
            "minecraft:input_control_type" => Some(StaticRegistry::InputControlType),
            "minecraft:int_provider_type" => Some(StaticRegistry::IntProviderType),
            "minecraft:item" => Some(StaticRegistry::Item),
            "minecraft:loot_condition_type" => Some(StaticRegistry::LootConditionType),
            "minecraft:loot_function_type" => Some(StaticRegistry::LootFunctionType),
            "minecraft:loot_nbt_provider_type" => Some(StaticRegistry::LootNbtProviderType),
            "minecraft:loot_pool_entry_type" => Some(StaticRegistry::LootPoolEntryType),
            "minecraft:loot_score_provider_type" => Some(StaticRegistry::LootScoreProviderType),
            "minecraft:map_decoration_type" => Some(StaticRegistry::MapDecorationType),
            "minecraft:memory_module_type" => Some(StaticRegistry::MemoryModuleType),
            "minecraft:menu" => Some(StaticRegistry::Menu),
            "minecraft:mob_effect" => Some(StaticRegistry::MobEffect),
            "minecraft:number_format_type" => Some(StaticRegistry::NumberFormatType),
            "minecraft:outgoing_rpc_methods" => Some(StaticRegistry::OutgoingRpcMethods),
            "minecraft:particle_type" => Some(StaticRegistry::ParticleType),
            "minecraft:permission_check_type" => Some(StaticRegistry::PermissionCheckType),
            "minecraft:permission_type" => Some(StaticRegistry::PermissionType),
            "minecraft:point_of_interest_type" => Some(StaticRegistry::PointOfInterestType),
            "minecraft:pos_rule_test" => Some(StaticRegistry::PosRuleTest),
            "minecraft:position_source_type" => Some(StaticRegistry::PositionSourceType),
            "minecraft:potion" => Some(StaticRegistry::Potion),
            "minecraft:recipe_book_category" => Some(StaticRegistry::RecipeBookCategory),
            "minecraft:recipe_display" => Some(StaticRegistry::RecipeDisplay),
            "minecraft:recipe_serializer" => Some(StaticRegistry::RecipeSerializer),
            "minecraft:recipe_type" => Some(StaticRegistry::RecipeType),
            "minecraft:rule_block_entity_modifier" => Some(StaticRegistry::RuleBlockEntityModifier),
            "minecraft:rule_test" => Some(StaticRegistry::RuleTest),
            "minecraft:sensor_type" => Some(StaticRegistry::SensorType),
            "minecraft:slot_display" => Some(StaticRegistry::SlotDisplay),
            "minecraft:slot_source_type" => Some(StaticRegistry::SlotSourceType),
            "minecraft:sound_event" => Some(StaticRegistry::SoundEvent),
            "minecraft:spawn_condition_type" => Some(StaticRegistry::SpawnConditionType),
            "minecraft:stat_type" => Some(StaticRegistry::StatType),
            "minecraft:test_environment_definition_type" => {
                Some(StaticRegistry::TestEnvironmentDefinitionType)
            }
            "minecraft:test_function" => Some(StaticRegistry::TestFunction),
            "minecraft:test_instance_type" => Some(StaticRegistry::TestInstanceType),
            "minecraft:ticket_type" => Some(StaticRegistry::TicketType),
            "minecraft:trigger_type" => Some(StaticRegistry::TriggerType),
            "minecraft:villager_profession" => Some(StaticRegistry::VillagerProfession),
            "minecraft:villager_type" => Some(StaticRegistry::VillagerType),
            "minecraft:worldgen/biome_source" => Some(StaticRegistry::WorldgenBiomeSource),
            "minecraft:worldgen/block_state_provider_type" => {
                Some(StaticRegistry::WorldgenBlockStateProviderType)
            }
            "minecraft:worldgen/carver_type" => Some(StaticRegistry::WorldgenCarverType),
            "minecraft:worldgen/chunk_generator" => Some(StaticRegistry::WorldgenChunkGenerator),
            "minecraft:worldgen/density_function_type" => {
                Some(StaticRegistry::WorldgenDensityFunctionType)
            }
            "minecraft:worldgen/feature_size_type" => Some(StaticRegistry::WorldgenFeatureSizeType),
            "minecraft:worldgen/feature_type" => Some(StaticRegistry::WorldgenFeatureType),
            "minecraft:worldgen/foliage_placer_type" => {
                Some(StaticRegistry::WorldgenFoliagePlacerType)
            }
            "minecraft:worldgen/material_condition_type" => {
                Some(StaticRegistry::WorldgenMaterialConditionType)
            }
            "minecraft:worldgen/material_rule_type" => {
                Some(StaticRegistry::WorldgenMaterialRuleType)
            }
            "minecraft:worldgen/placement_modifier_type" => {
                Some(StaticRegistry::WorldgenPlacementModifierType)
            }
            "minecraft:worldgen/pool_alias_binding" => {
                Some(StaticRegistry::WorldgenPoolAliasBinding)
            }
            "minecraft:worldgen/root_placer_type" => Some(StaticRegistry::WorldgenRootPlacerType),
            "minecraft:worldgen/structure_piece" => Some(StaticRegistry::WorldgenStructurePiece),
            "minecraft:worldgen/structure_placement" => {
                Some(StaticRegistry::WorldgenStructurePlacement)
            }
            "minecraft:worldgen/structure_pool_element" => {
                Some(StaticRegistry::WorldgenStructurePoolElement)
            }
            "minecraft:worldgen/structure_processor" => {
                Some(StaticRegistry::WorldgenStructureProcessor)
            }
            "minecraft:worldgen/structure_type" => Some(StaticRegistry::WorldgenStructureType),
            "minecraft:worldgen/tree_decorator_type" => {
                Some(StaticRegistry::WorldgenTreeDecoratorType)
            }
            "minecraft:worldgen/trunk_placer_type" => Some(StaticRegistry::WorldgenTrunkPlacerType),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            StaticRegistry::Activity => "minecraft:activity",
            StaticRegistry::Attribute => "minecraft:attribute",
            StaticRegistry::AttributeType => "minecraft:attribute_type",
            StaticRegistry::Block => "minecraft:block",
            StaticRegistry::BlockEntityType => "minecraft:block_entity_type",
            StaticRegistry::BlockPredicateType => "minecraft:block_predicate_type",
            StaticRegistry::ChunkStatus => "minecraft:chunk_status",
            StaticRegistry::CommandArgumentType => "minecraft:command_argument_type",
            StaticRegistry::ConsumeEffectType => "minecraft:consume_effect_type",
            StaticRegistry::ContextFloatProviderType => "minecraft:context_float_provider_type",
            StaticRegistry::ContextIntProviderType => "minecraft:context_int_provider_type",
            StaticRegistry::ContextKeySet => "minecraft:context_key_set",
            StaticRegistry::CreativeModeTab => "minecraft:creative_mode_tab",
            StaticRegistry::CustomStat => "minecraft:custom_stat",
            StaticRegistry::DataComponentPredicateType => "minecraft:data_component_predicate_type",
            StaticRegistry::DataComponentType => "minecraft:data_component_type",
            StaticRegistry::DebugSubscription => "minecraft:debug_subscription",
            StaticRegistry::DialogActionType => "minecraft:dialog_action_type",
            StaticRegistry::DialogBodyType => "minecraft:dialog_body_type",
            StaticRegistry::DialogType => "minecraft:dialog_type",
            StaticRegistry::EnchantmentEffectComponentType => {
                "minecraft:enchantment_effect_component_type"
            }
            StaticRegistry::EnchantmentEntityEffectType => {
                "minecraft:enchantment_entity_effect_type"
            }
            StaticRegistry::EnchantmentLevelBasedValueType => {
                "minecraft:enchantment_level_based_value_type"
            }
            StaticRegistry::EnchantmentLocationBasedEffectType => {
                "minecraft:enchantment_location_based_effect_type"
            }
            StaticRegistry::EnchantmentProviderType => "minecraft:enchantment_provider_type",
            StaticRegistry::EnchantmentValueEffectType => "minecraft:enchantment_value_effect_type",
            StaticRegistry::EntitySubPredicateType => "minecraft:entity_sub_predicate_type",
            StaticRegistry::EntityType => "minecraft:entity_type",
            StaticRegistry::EnvironmentAttribute => "minecraft:environment_attribute",
            StaticRegistry::FloatProviderType => "minecraft:float_provider_type",
            StaticRegistry::Fluid => "minecraft:fluid",
            StaticRegistry::GameEvent => "minecraft:game_event",
            StaticRegistry::GameRule => "minecraft:game_rule",
            StaticRegistry::HeightProviderType => "minecraft:height_provider_type",
            StaticRegistry::IncomingRpcMethods => "minecraft:incoming_rpc_methods",
            StaticRegistry::InputControlType => "minecraft:input_control_type",
            StaticRegistry::IntProviderType => "minecraft:int_provider_type",
            StaticRegistry::Item => "minecraft:item",
            StaticRegistry::LootConditionType => "minecraft:loot_condition_type",
            StaticRegistry::LootFunctionType => "minecraft:loot_function_type",
            StaticRegistry::LootNbtProviderType => "minecraft:loot_nbt_provider_type",
            StaticRegistry::LootPoolEntryType => "minecraft:loot_pool_entry_type",
            StaticRegistry::LootScoreProviderType => "minecraft:loot_score_provider_type",
            StaticRegistry::MapDecorationType => "minecraft:map_decoration_type",
            StaticRegistry::MemoryModuleType => "minecraft:memory_module_type",
            StaticRegistry::Menu => "minecraft:menu",
            StaticRegistry::MobEffect => "minecraft:mob_effect",
            StaticRegistry::NumberFormatType => "minecraft:number_format_type",
            StaticRegistry::OutgoingRpcMethods => "minecraft:outgoing_rpc_methods",
            StaticRegistry::ParticleType => "minecraft:particle_type",
            StaticRegistry::PermissionCheckType => "minecraft:permission_check_type",
            StaticRegistry::PermissionType => "minecraft:permission_type",
            StaticRegistry::PointOfInterestType => "minecraft:point_of_interest_type",
            StaticRegistry::PosRuleTest => "minecraft:pos_rule_test",
            StaticRegistry::PositionSourceType => "minecraft:position_source_type",
            StaticRegistry::Potion => "minecraft:potion",
            StaticRegistry::RecipeBookCategory => "minecraft:recipe_book_category",
            StaticRegistry::RecipeDisplay => "minecraft:recipe_display",
            StaticRegistry::RecipeSerializer => "minecraft:recipe_serializer",
            StaticRegistry::RecipeType => "minecraft:recipe_type",
            StaticRegistry::RuleBlockEntityModifier => "minecraft:rule_block_entity_modifier",
            StaticRegistry::RuleTest => "minecraft:rule_test",
            StaticRegistry::SensorType => "minecraft:sensor_type",
            StaticRegistry::SlotDisplay => "minecraft:slot_display",
            StaticRegistry::SlotSourceType => "minecraft:slot_source_type",
            StaticRegistry::SoundEvent => "minecraft:sound_event",
            StaticRegistry::SpawnConditionType => "minecraft:spawn_condition_type",
            StaticRegistry::StatType => "minecraft:stat_type",
            StaticRegistry::TestEnvironmentDefinitionType => {
                "minecraft:test_environment_definition_type"
            }
            StaticRegistry::TestFunction => "minecraft:test_function",
            StaticRegistry::TestInstanceType => "minecraft:test_instance_type",
            StaticRegistry::TicketType => "minecraft:ticket_type",
            StaticRegistry::TriggerType => "minecraft:trigger_type",
            StaticRegistry::VillagerProfession => "minecraft:villager_profession",
            StaticRegistry::VillagerType => "minecraft:villager_type",
            StaticRegistry::WorldgenBiomeSource => "minecraft:worldgen/biome_source",
            StaticRegistry::WorldgenBlockStateProviderType => {
                "minecraft:worldgen/block_state_provider_type"
            }
            StaticRegistry::WorldgenCarverType => "minecraft:worldgen/carver_type",
            StaticRegistry::WorldgenChunkGenerator => "minecraft:worldgen/chunk_generator",
            StaticRegistry::WorldgenDensityFunctionType => {
                "minecraft:worldgen/density_function_type"
            }
            StaticRegistry::WorldgenFeatureSizeType => "minecraft:worldgen/feature_size_type",
            StaticRegistry::WorldgenFeatureType => "minecraft:worldgen/feature_type",
            StaticRegistry::WorldgenFoliagePlacerType => "minecraft:worldgen/foliage_placer_type",
            StaticRegistry::WorldgenMaterialConditionType => {
                "minecraft:worldgen/material_condition_type"
            }
            StaticRegistry::WorldgenMaterialRuleType => "minecraft:worldgen/material_rule_type",
            StaticRegistry::WorldgenPlacementModifierType => {
                "minecraft:worldgen/placement_modifier_type"
            }
            StaticRegistry::WorldgenPoolAliasBinding => "minecraft:worldgen/pool_alias_binding",
            StaticRegistry::WorldgenRootPlacerType => "minecraft:worldgen/root_placer_type",
            StaticRegistry::WorldgenStructurePiece => "minecraft:worldgen/structure_piece",
            StaticRegistry::WorldgenStructurePlacement => "minecraft:worldgen/structure_placement",
            StaticRegistry::WorldgenStructurePoolElement => {
                "minecraft:worldgen/structure_pool_element"
            }
            StaticRegistry::WorldgenStructureProcessor => "minecraft:worldgen/structure_processor",
            StaticRegistry::WorldgenStructureType => "minecraft:worldgen/structure_type",
            StaticRegistry::WorldgenTreeDecoratorType => "minecraft:worldgen/tree_decorator_type",
            StaticRegistry::WorldgenTrunkPlacerType => "minecraft:worldgen/trunk_placer_type",
        }
    }
}
