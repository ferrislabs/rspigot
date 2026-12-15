use std::cell::RefCell;
use std::collections::HashMap;

use rspigot_data::loot::Condition;
use rspigot_domain::item::ItemStack;
use rspigot_domain::{BlockPos, BlockStateId, EntityId, Vec3};
use rspigot_nbt::Compound;

use crate::advancement_facts::stack_of;
use crate::advancements::AdvancementEvent;
use crate::loot::{
    LevelRef, LightningFacts, LiveEntity, LootContext, LootEntity, LootLevel, PlayerFacts,
    condition_holds,
};
use crate::pack_data::{DamageEntry, TriggerConditions, TriggerEntry, parse_trigger_conditions};
use crate::ports::ClientLink;
use crate::server::Server;

const PLAYER_SLOT: &str = "player";
const SLOT_PREFIX: &str = "slots.";

thread_local! {
    static PARSED: RefCell<HashMap<(usize, usize), Option<&'static TriggerConditions>>> =
        RefCell::new(HashMap::new());
}

fn parsed(text: &'static str) -> Option<&'static TriggerConditions> {
    let key = (text.as_ptr() as usize, text.len());
    if let Some(known) = PARSED.with(|cache| cache.borrow().get(&key).copied()) {
        return known;
    }
    let found = match parse_trigger_conditions(text) {
        Ok(conditions) => Some(&*Box::leak(Box::new(conditions))),
        Err(error) => {
            tracing::warn!("Unusable advancement conditions: {error}");
            None
        }
    };
    PARSED.with(|cache| cache.borrow_mut().insert(key, found));
    found
}

pub(crate) struct EventLevel<'a, L: ClientLink> {
    pub(crate) server: &'a Server<L>,
    pub(crate) lightning: Option<(EntityId, i32)>,
}

impl<L: ClientLink> LootLevel for EventLevel<'_, L> {
    fn dimension(&self) -> &str {
        LootLevel::dimension(self.server)
    }

    fn is_loaded(&self, pos: BlockPos) -> bool {
        LootLevel::is_loaded(self.server, pos)
    }

    fn block(&self, pos: BlockPos) -> Option<BlockStateId> {
        LootLevel::block(self.server, pos)
    }

    fn block_entity(&self, pos: BlockPos) -> Option<Compound> {
        LootLevel::block_entity(self.server, pos)
    }

    fn biome(&self, pos: BlockPos) -> Option<&'static str> {
        LootLevel::biome(self.server, pos)
    }

    fn structures(&self, pos: BlockPos) -> Vec<String> {
        LootLevel::structures(self.server, pos)
    }

    fn smokey(&self, pos: BlockPos) -> bool {
        LootLevel::smokey(self.server, pos)
    }

    fn light(&self, pos: BlockPos) -> i32 {
        LootLevel::light(self.server, pos)
    }

    fn can_see_sky(&self, pos: BlockPos) -> bool {
        LootLevel::can_see_sky(self.server, pos)
    }

    fn live(&self, id: EntityId) -> Option<LiveEntity> {
        let mut live = LootLevel::live(self.server, id)?;
        if let Some((bolt, fires)) = self.lightning
            && bolt == id
        {
            live.lightning = Some(LightningFacts {
                blocks_set_on_fire: fires,
                struck: Vec::new(),
            });
        }
        Some(live)
    }

    fn nbt(&self, id: EntityId) -> Option<Compound> {
        LootLevel::nbt(self.server, id)
    }

    fn loot_facts(&self, id: EntityId) -> Option<LootEntity> {
        LootLevel::loot_facts(self.server, id)
    }

    fn player(&self, id: EntityId) -> Option<PlayerFacts> {
        LootLevel::player(self.server, id)
    }

    fn looking_at(&self, id: EntityId) -> Option<EntityId> {
        LootLevel::looking_at(self.server, id)
    }
}

pub(crate) struct Subject<'a> {
    pub(crate) event: &'a AdvancementEvent,
    pub(crate) player: &'a LootEntity,
    pub(crate) level: LevelRef<'a>,
    pub(crate) position: Vec3,
    pub(crate) anchor: BlockPos,
    pub(crate) block: Option<BlockStateId>,
    pub(crate) tool: Option<ItemStack>,
}

impl<'a> Subject<'a> {
    fn context<'b>(
        &'b self,
        this: Option<&'b LootEntity>,
        tool: Option<&'b ItemStack>,
        origin: Vec3,
    ) -> LootContext<'b> {
        LootContext {
            this,
            tool: tool.or(self.tool.as_ref()),
            origin: Some(origin),
            block: self.block,
            damage: self.event.damage.as_ref().map(|damage| &damage.loot),
            player: Some(self.player),
            level: Some(self.level),
            ..LootContext::default()
        }
    }

    fn holds(&self, condition: &Condition, context: &LootContext) -> bool {
        condition_holds(condition, context, &mut rand::rng())
    }

    fn with_entity(&self, condition: &Condition, entity: Option<&LootEntity>) -> bool {
        self.holds(condition, &self.context(entity, None, self.position))
    }

    fn with_tool(&self, condition: &Condition, tool: &ItemStack) -> bool {
        self.holds(
            condition,
            &self.context(Some(self.player), Some(tool), self.position),
        )
    }

    fn each_taken(&self, wanted: &[Condition], stacks: &[ItemStack]) -> bool {
        let mut used = vec![false; stacks.len()];
        wanted.iter().all(|condition| {
            let found = stacks
                .iter()
                .enumerate()
                .find(|(at, stack)| !used[*at] && self.with_tool(condition, stack));
            found.map(|(at, _)| used[at] = true).is_some()
        })
    }

    fn amount(&self, name: &str) -> Option<f64> {
        self.event
            .amounts
            .iter()
            .find(|(known, _)| *known == name)
            .map(|(_, value)| *value)
    }

    fn damage_holds(&self, entry: &DamageEntry) -> bool {
        let Some(damage) = self.event.damage.as_ref() else {
            return false;
        };
        entry.dealt.contains(damage.dealt)
            && entry.taken.contains(damage.taken)
            && entry.blocked.is_none_or(|wanted| wanted == damage.blocked)
            && entry
                .source
                .iter()
                .chain(entry.dealer.iter())
                .all(|condition| {
                    self.holds(
                        condition,
                        &self.context(Some(self.player), None, self.position),
                    )
                })
    }

    fn entry_holds(&self, entry: &TriggerEntry) -> bool {
        let event = self.event;
        match entry {
            TriggerEntry::Item(condition) => self.holds(
                condition,
                &self.context(Some(self.player), None, self.position),
            ),
            TriggerEntry::Inventory(wanted) => wanted.iter().all(|condition| {
                event
                    .inventory
                    .iter()
                    .any(|item| self.with_tool(condition, &stack_of(*item)))
            }),
            TriggerEntry::Weapon(condition) => match event.weapon {
                Some(item) => self.with_tool(condition, &stack_of(item)),
                None => self.holds(
                    condition,
                    &self.context(Some(self.player), None, self.position),
                ),
            },
            TriggerEntry::Ingredients(wanted) => {
                let stacks: Vec<ItemStack> =
                    event.ingredients.iter().map(|id| stack_of(*id)).collect();
                self.each_taken(wanted, &stacks)
            }
            TriggerEntry::Block(condition) => self.holds(
                condition,
                &self.context(Some(self.player), None, self.position),
            ),
            TriggerEntry::Entity { slot, condition } if *slot == PLAYER_SLOT => {
                self.with_entity(condition, Some(self.player))
            }
            TriggerEntry::Entity { slot, condition } => {
                let mut named = event.entities.iter().filter(|(name, _)| name == slot);
                let Some(first) = named.next() else {
                    return self.with_entity(condition, None);
                };
                std::iter::once(first)
                    .chain(named)
                    .any(|(_, entity)| self.with_entity(condition, Some(entity)))
            }
            TriggerEntry::Location(condition) => self.holds(
                condition,
                &self.context(Some(self.player), None, self.anchor.center()),
            ),
            TriggerEntry::Victims(wanted) => {
                let mut used = vec![false; event.victims.len()];
                wanted.iter().all(|condition| {
                    let found = event.victims.iter().enumerate().find(|(at, victim)| {
                        !used[*at] && self.with_entity(condition, Some(victim))
                    });
                    found.map(|(at, _)| used[at] = true).is_some()
                })
            }
            TriggerEntry::Effects(condition) => self.with_entity(condition, Some(self.player)),
            TriggerEntry::Damage(entry) => self.damage_holds(entry),
            TriggerEntry::KillingBlow(condition) => self.holds(
                condition,
                &self.context(Some(self.player), None, self.position),
            ),
            TriggerEntry::Distance(predicate) => event
                .distance
                .is_some_and(|to| predicate.matches([0.0; 3], to)),
            TriggerEntry::Start(condition) => event.start.is_some_and(|start| {
                self.holds(condition, &self.context(Some(self.player), None, start))
            }),
            TriggerEntry::Amount { name, range } => self
                .amount(name)
                .is_some_and(|value| range.contains(value as i32)),
            TriggerEntry::SlotCount { name, range } => event
                .amounts
                .iter()
                .find(|(known, _)| known.strip_prefix(SLOT_PREFIX) == Some(name))
                .is_some_and(|(_, value)| range.contains(*value as i32)),
            TriggerEntry::Recipes(wanted) => event
                .recipe
                .as_deref()
                .is_some_and(|recipe| wanted.contains(&recipe)),
            TriggerEntry::LootTables(wanted) => event
                .loot_table
                .as_deref()
                .is_some_and(|table| wanted.contains(&table)),
            TriggerEntry::To(wanted) => event.to.as_deref() == Some(*wanted),
        }
    }
}

pub(crate) fn matches(conditions: Option<&'static str>, subject: &Subject) -> bool {
    let Some(text) = conditions else {
        return true;
    };
    parsed(text).is_some_and(|conditions| {
        conditions
            .entries
            .iter()
            .all(|entry| subject.entry_holds(entry))
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::num::NonZeroU8;

    use rspigot_blocks::BlockKind;
    use rspigot_data::loot::EquipmentSlotName;
    use rspigot_entities::EntityKind;
    use rspigot_items::ItemKind;

    use super::*;

    const PLAYER: EntityId = EntityId(1);
    const FEET: BlockPos = BlockPos::new(0, 63, 0);

    const DISTRACT: &str = r##"{"entity":{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:entity_type":"minecraft:piglin","minecraft:flags":{"is_baby":false}}},"item":{"items":"minecraft:gold_ingot"},"player":{"type":"minecraft:inverted","term":{"type":"minecraft:any_of","terms":[{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:equipment":{"head":{"items":"#minecraft:piglin_safe_armor"}}}},{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:equipment":{"chest":{"items":"#minecraft:piglin_safe_armor"}}}},{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:equipment":{"legs":{"items":"#minecraft:piglin_safe_armor"}}}},{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:equipment":{"feet":{"items":"#minecraft:piglin_safe_armor"}}}}]}}}"##;
    const POWDER_SNOW: &str = r#"{"player":{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:equipment":{"feet":{"items":"minecraft:leather_boots"}},"minecraft:stepping_on":{"block":{"blocks":"minecraft:powder_snow"}}}}}"#;

    #[derive(Default)]
    struct Fake {
        live: HashMap<EntityId, LiveEntity>,
        blocks: HashMap<BlockPos, BlockStateId>,
    }

    impl LootLevel for Fake {
        fn dimension(&self) -> &str {
            "minecraft:overworld"
        }

        fn is_loaded(&self, _: BlockPos) -> bool {
            true
        }

        fn block(&self, pos: BlockPos) -> Option<BlockStateId> {
            self.blocks.get(&pos).copied()
        }

        fn block_entity(&self, _: BlockPos) -> Option<Compound> {
            None
        }

        fn biome(&self, _: BlockPos) -> Option<&'static str> {
            None
        }

        fn structures(&self, _: BlockPos) -> Vec<String> {
            Vec::new()
        }

        fn smokey(&self, _: BlockPos) -> bool {
            false
        }

        fn light(&self, _: BlockPos) -> i32 {
            0
        }

        fn can_see_sky(&self, _: BlockPos) -> bool {
            false
        }

        fn live(&self, id: EntityId) -> Option<LiveEntity> {
            self.live.get(&id).cloned()
        }

        fn nbt(&self, _: EntityId) -> Option<Compound> {
            None
        }

        fn loot_facts(&self, _: EntityId) -> Option<LootEntity> {
            None
        }
    }

    fn worn(slot: EquipmentSlotName, item: ItemKind) -> (EquipmentSlotName, ItemStack) {
        (slot, ItemStack::new(item.id(), NonZeroU8::MIN))
    }

    fn level_with(equipment: Vec<(EquipmentSlotName, ItemStack)>, floor: BlockKind) -> Fake {
        let mut fake = Fake::default();
        fake.live.insert(
            PLAYER,
            LiveEntity {
                position: Vec3::new(0.5, 64.0, 0.5),
                on_ground: true,
                on_pos: FEET,
                equipment,
                ..LiveEntity::default()
            },
        );
        fake.blocks.insert(FEET, floor.default_state());
        fake
    }

    fn leaked(text: String) -> &'static str {
        Box::leak(text.into_boxed_str())
    }

    fn me() -> LootEntity {
        LootEntity {
            id: Some(PLAYER),
            ..LootEntity::of(EntityKind::Player)
        }
    }

    fn holds(text: &'static str, event: &AdvancementEvent, fake: &Fake) -> bool {
        let player = me();
        let subject = Subject {
            event,
            player: &player,
            level: LevelRef(fake),
            position: Vec3::new(0.5, 64.0, 0.5),
            anchor: BlockPos::new(0, 64, 0),
            block: None,
            tool: event.item.map(crate::advancement_facts::stack_of),
        };
        matches(Some(text), &subject)
    }

    fn piglin_event() -> AdvancementEvent {
        let mut event = AdvancementEvent::named("minecraft:thrown_item_picked_up_by_entity");
        event.item = Some(ItemKind::GoldIngot.id().0);
        event
            .entities
            .push(("entity", LootEntity::of(EntityKind::Piglin)));
        event
    }

    #[test]
    fn missing_conditions_always_hold() {
        let player = me();
        let event = AdvancementEvent::named("minecraft:tick");
        let fake = Fake::default();
        let subject = Subject {
            event: &event,
            player: &player,
            level: LevelRef(&fake),
            position: Vec3::ZERO,
            anchor: BlockPos::new(0, 0, 0),
            block: None,
            tool: None,
        };
        assert!(matches(None, &subject));
    }

    #[test]
    fn unusable_conditions_never_hold() {
        let event = AdvancementEvent::named("minecraft:tick");
        assert!(!holds(r#"{"surprise":{}}"#, &event, &Fake::default()));
    }

    #[test]
    fn a_piglin_is_distracted_by_a_player_with_no_gold_armor() {
        let fake = level_with(
            vec![worn(EquipmentSlotName::Chest, ItemKind::IronChestplate)],
            BlockKind::Stone,
        );
        assert!(holds(DISTRACT, &piglin_event(), &fake));
    }

    #[test]
    fn a_piglin_is_not_distracted_by_a_player_in_gold_armor_in_any_slot() {
        for (slot, item) in [
            (EquipmentSlotName::Head, ItemKind::GoldenHelmet),
            (EquipmentSlotName::Chest, ItemKind::GoldenChestplate),
            (EquipmentSlotName::Legs, ItemKind::GoldenLeggings),
            (EquipmentSlotName::Feet, ItemKind::GoldenBoots),
        ] {
            let fake = level_with(vec![worn(slot, item)], BlockKind::Stone);
            assert!(!holds(DISTRACT, &piglin_event(), &fake), "{item:?}");
        }
    }

    #[test]
    fn a_baby_piglin_or_another_item_does_not_count() {
        let fake = level_with(Vec::new(), BlockKind::Stone);
        let mut baby = piglin_event();
        baby.entities[0].1.baby = true;
        assert!(!holds(DISTRACT, &baby, &fake));
        let mut wrong = piglin_event();
        wrong.item = Some(ItemKind::Stick.id().0);
        assert!(!holds(DISTRACT, &wrong, &fake));
    }

    #[test]
    fn leather_boots_on_powder_snow_hold_and_nothing_else_does() {
        let event = AdvancementEvent::named("minecraft:location");
        let boots = vec![worn(EquipmentSlotName::Feet, ItemKind::LeatherBoots)];
        assert!(holds(
            POWDER_SNOW,
            &event,
            &level_with(boots.clone(), BlockKind::PowderSnow)
        ));
        assert!(!holds(
            POWDER_SNOW,
            &event,
            &level_with(boots, BlockKind::Stone)
        ));
        assert!(!holds(
            POWDER_SNOW,
            &event,
            &level_with(Vec::new(), BlockKind::PowderSnow)
        ));
        let iron = vec![worn(EquipmentSlotName::Feet, ItemKind::IronBoots)];
        assert!(!holds(
            POWDER_SNOW,
            &event,
            &level_with(iron, BlockKind::PowderSnow)
        ));
    }

    #[test]
    fn ranges_distances_and_slot_counts_read_the_event() {
        let fake = Fake::default();
        let mut event = AdvancementEvent::named("minecraft:nether_travel");
        event.amounts.push(("level", 4.0));
        event.amounts.push(("slots.occupied", 12.0));
        event.distance = Some([6000.0, 10.0, 4000.0]);
        assert!(holds(r#"{"level":4}"#, &event, &fake));
        assert!(holds(r#"{"level":{"min":1}}"#, &event, &fake));
        assert!(!holds(r#"{"level":{"max":3}}"#, &event, &fake));
        assert!(holds(r#"{"slots":{"occupied":{"min":10}}}"#, &event, &fake));
        assert!(!holds(r#"{"slots":{"empty":{"min":1}}}"#, &event, &fake));
        assert!(holds(
            r#"{"distance":{"horizontal":{"min":7000.0}}}"#,
            &event,
            &fake
        ));
        assert!(!holds(
            r#"{"distance":{"horizontal":{"min":8000.0}}}"#,
            &event,
            &fake
        ));
    }

    #[test]
    fn recipes_dimensions_and_loot_tables_compare_by_id() {
        let fake = Fake::default();
        let mut event = AdvancementEvent::named("minecraft:recipe_crafted");
        event.recipe = Some("minecraft:crafter".to_owned());
        event.to = Some("minecraft:the_end".to_owned());
        event.loot_table = Some("minecraft:archaeology/desert_well".to_owned());
        assert!(holds(r#"{"recipes":"minecraft:crafter"}"#, &event, &fake));
        assert!(!holds(r#"{"recipes":"minecraft:other"}"#, &event, &fake));
        assert!(holds(r#"{"to":"minecraft:the_end"}"#, &event, &fake));
        assert!(holds(
            r#"{"loot_tables":"minecraft:archaeology/desert_well"}"#,
            &event,
            &fake
        ));
    }

    #[test]
    fn victims_need_one_distinct_entity_per_predicate() {
        let fake = Fake::default();
        let mut event = AdvancementEvent::named("minecraft:channeled_lightning");
        event.victims = vec![LootEntity::of(EntityKind::Villager)];
        let one = r#"{"type":"minecraft:entity_properties","entity":"this","predicate":{"minecraft:entity_type":"minecraft:villager"}}"#;
        let two = leaked(format!(r#"{{"victims":[{one},{one}]}}"#));
        assert!(!holds(two, &event, &fake));
        event.victims.push(LootEntity::of(EntityKind::Villager));
        assert!(holds(two, &event, &fake));
    }

    #[test]
    fn an_item_condition_reads_a_direct_item_and_a_tag() {
        let fake = Fake::default();
        let mut event = AdvancementEvent::named("minecraft:consume_item");
        event.item = Some(ItemKind::Crossbow.id().0);
        let crossbow = r#"{"item":{"items":"minecraft:crossbow"}}"#;
        assert!(holds(crossbow, &event, &fake));
        assert!(!holds(
            r#"{"item":{"items":"minecraft:bow"}}"#,
            &event,
            &fake
        ));
        let planks = r##"{"item":{"items":"#minecraft:planks"}}"##;
        assert!(!holds(planks, &event, &fake));
        event.item = Some(ItemKind::OakPlanks.id().0);
        assert!(holds(planks, &event, &fake));
    }

    #[test]
    fn a_jukebox_playable_item_predicate_reads_the_stack() {
        let fake = Fake::default();
        let mut event = AdvancementEvent::named("minecraft:item_used_on_block");
        event.item = Some(ItemKind::MusicDiscCat.id().0);
        let tool = r#"{"location":{"type":"minecraft:match_tool","predicate":{"predicates":{"minecraft:jukebox_playable":{}}}}}"#;
        assert!(holds(tool, &event, &fake));
        event.item = Some(ItemKind::Stick.id().0);
        assert!(!holds(tool, &event, &fake));
    }

    #[test]
    fn an_inventory_condition_reads_items() {
        let fake = Fake::default();
        let mut event = AdvancementEvent::named("minecraft:inventory_changed");
        event.inventory = vec![ItemKind::Diamond.id().0];
        let held = r#"{"items":[{"items":"minecraft:diamond"}]}"#;
        assert!(holds(held, &event, &fake));
        assert!(!holds(
            leaked(held.replace("diamond", "emerald")),
            &event,
            &fake
        ));
    }

    #[test]
    fn a_start_position_is_checked_at_the_start() {
        let fake = Fake::default();
        let mut event = AdvancementEvent::named("minecraft:fall_from_height");
        event.start = Some(Vec3::new(0.5, 330.0, 0.5));
        let high = r#"{"start_position":{"position":{"y":{"min":319.0}}}}"#;
        assert!(holds(high, &event, &fake));
        assert!(!holds(
            leaked(high.replace("319.0", "400.0")),
            &event,
            &fake
        ));
    }

    #[test]
    fn an_ominous_banner_on_a_raider_head_completes_voluntary_exile() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../re/server/data/minecraft/advancement/adventure/voluntary_exile.json");
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let file: serde_json::Value = serde_json::from_str(&text).unwrap();
        let conditions = leaked(file["criteria"]["voluntary_exile"]["conditions"].to_string());
        let mut fake = level_with(Vec::new(), BlockKind::Stone);
        let raider = EntityId(2);
        let banner = rspigot_domain::entity::species::raider::ominous_banner();
        fake.live.insert(
            raider,
            LiveEntity {
                equipment: vec![(EquipmentSlotName::Head, banner)],
                ..LiveEntity::default()
            },
        );
        let mut event = AdvancementEvent::named("minecraft:player_killed_entity");
        event.entities.push((
            "entity",
            LootEntity {
                id: Some(raider),
                ..LootEntity::of(EntityKind::Pillager)
            },
        ));
        assert!(holds(conditions, &event, &fake));
        fake.live.get_mut(&raider).unwrap().equipment.clear();
        assert!(!holds(conditions, &event, &fake));
    }
}
