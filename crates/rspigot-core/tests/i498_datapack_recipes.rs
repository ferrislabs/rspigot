mod common;

use std::num::NonZeroU8;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use common::{Link, calm_server};
use rspigot_core::ports::{
    DatapackError, DatapackSource, PackContents, PackExtras, PackFile, PackMeta,
};
use rspigot_core::server::Server;
use rspigot_domain::item::{ItemStack, Slot};
use rspigot_domain::plugin_recipes::{self, Body};
use rspigot_domain::{Identifier, brewing, crafting, potion, smithing};
use rspigot_items::ItemKind;

#[derive(Default)]
struct Packs(Mutex<(Vec<PackContents>, Vec<PackExtras>)>);

impl DatapackSource for Packs {
    fn read_packs(&self) -> Result<Vec<PackContents>, DatapackError> {
        Ok(self.0.lock().expect("packs").0.clone())
    }

    fn read_extras(&self) -> Result<Vec<PackExtras>, DatapackError> {
        Ok(self.0.lock().expect("packs").1.clone())
    }
}

fn load(recipes: &[(&str, &str)]) -> Server<Link> {
    let files = recipes
        .iter()
        .map(|(id, text)| PackFile {
            id: Identifier::parse(id).expect("id"),
            text: (*text).to_owned(),
        })
        .collect();
    let packs = Packs(Mutex::new((
        vec![PackContents {
            name: "main".to_owned(),
            meta: PackMeta::default(),
            ..PackContents::default()
        }],
        vec![PackExtras {
            name: "main".to_owned(),
            recipes: files,
            ..PackExtras::default()
        }],
    )));
    let mut server = calm_server().with_datapacks(Arc::new(packs));
    server.start(Duration::from_secs(10));
    server
}

fn stack(kind: ItemKind, count: u8) -> Slot {
    Some(ItemStack::new(kind.id(), NonZeroU8::new(count).unwrap()))
}

fn grid(items: &[Slot]) -> Vec<Slot> {
    let mut slots = vec![None; 9];
    for (index, item) in items.iter().enumerate() {
        slots[index] = item.clone();
    }
    slots
}

#[test]
fn a_transmute_recipe_turns_a_named_shulker_box_red_and_keeps_its_components() {
    let _server = load(&[(
        "t:red_box",
        r##"{"type":"minecraft:crafting_transmute","input":"#minecraft:shulker_boxes","material":"minecraft:sugar","result":{"id":"minecraft:red_shulker_box"}}"##,
    )]);
    let mut named = stack(ItemKind::ShulkerBox, 1).unwrap();
    named.components.insert("minecraft:custom_name", "Box");
    let made = crafting::result(3, 3, &grid(&[Some(named), stack(ItemKind::Sugar, 1)])).unwrap();
    assert_eq!(made.item, ItemKind::RedShulkerBox.id());
    assert_eq!(
        made.components.get_str("minecraft:custom_name"),
        Some("Box")
    );
}

#[test]
fn a_transmute_recipe_with_a_material_count_adds_it_to_the_result() {
    let _server = load(&[(
        "t:rods",
        r##"{"type":"minecraft:crafting_transmute","input":"minecraft:stick","material":"minecraft:sugar","material_count":{"min":1,"max":8},"add_material_count_to_result":true,"result":{"id":"minecraft:blaze_rod"}}"##,
    )]);
    let slots = grid(&[
        stack(ItemKind::Stick, 1),
        stack(ItemKind::Sugar, 1),
        stack(ItemKind::Sugar, 1),
        stack(ItemKind::Sugar, 1),
    ]);
    let made = crafting::result(3, 3, &slots).unwrap();
    assert_eq!(made.item, ItemKind::BlazeRod.id());
    assert_eq!(made.count.get(), 4);
}

#[test]
fn a_smithing_trim_recipe_loads_as_a_trim_body_and_the_table_applies_it() {
    let _server = load(&[(
        "t:trim",
        r#"{"type":"minecraft:smithing_trim","template":"minecraft:stick","base":"minecraft:iron_helmet","addition":"minecraft:copper_ingot","pattern":"minecraft:sentry"}"#,
    )]);
    assert!(plugin_recipes::with(|recipes| matches!(
        recipes.get("t:trim").map(|recipe| &recipe.body),
        Some(Body::SmithingTrim { pattern, .. }) if pattern == "minecraft:sentry"
    )));
    let made = smithing::craft(
        &stack(ItemKind::Stick, 1),
        &stack(ItemKind::IronHelmet, 1),
        &stack(ItemKind::CopperIngot, 1),
    );
    let smithing::Outcome::Made(made) = made else {
        panic!("no trim");
    };
    let trim = made.components.get_compound("minecraft:trim").unwrap();
    assert_eq!(trim.get_str("pattern"), Some("minecraft:sentry"));
}

#[test]
fn a_shaped_result_keeps_its_components_and_removal_markers() {
    let _server = load(&[(
        "t:named",
        r##"{"type":"minecraft:crafting_shaped","key":{"#":"minecraft:sugar"},"pattern":["#"],"result":{"id":"minecraft:diamond_sword","components":{"minecraft:custom_name":"Épée","!minecraft:max_damage":{}}}}"##,
    )]);
    let made = crafting::result(3, 3, &grid(&[stack(ItemKind::Sugar, 1)])).unwrap();
    assert_eq!(made.item, ItemKind::DiamondSword.id());
    assert_eq!(
        made.components.get_str("minecraft:custom_name"),
        Some("Épée")
    );
    assert!(made.components.contains_key("!minecraft:max_damage"));
}

#[test]
fn redefined_and_added_special_recipes_craft_like_their_vanilla_type() {
    let _server = load(&[
        (
            "minecraft:firework_star",
            r##"{"type":"minecraft:crafting_special_firework_star","dye":"#minecraft:dyes","fuel":"minecraft:sugar","result":{"id":"minecraft:firework_star"},"shapes":{"burst":"minecraft:feather","creeper":"#minecraft:skulls","large_ball":"minecraft:fire_charge","star":"minecraft:gold_nugget"},"trail":"minecraft:diamond","twinkle":"minecraft:glowstone_dust"}"##,
        ),
        (
            "t:boots",
            r##"{"type":"minecraft:crafting_dye","dye":"#minecraft:dyes","result":{"id":"minecraft:leather_boots"},"target":"minecraft:leather_boots"}"##,
        ),
        (
            "t:arrows",
            r#"{"type":"minecraft:crafting_imbue","material":"minecraft:arrow","result":{"count":8,"id":"minecraft:tipped_arrow"},"source":"minecraft:lingering_potion"}"#,
        ),
        (
            "t:pot",
            r##"{"type":"minecraft:crafting_decorated_pot","back":"minecraft:brick","front":"minecraft:brick","left":"minecraft:brick","right":"minecraft:brick","result":{"id":"minecraft:decorated_pot"}}"##,
        ),
        (
            "t:copy",
            r##"{"type":"minecraft:crafting_special_bookcloning","material":"minecraft:writable_book","result":{"id":"minecraft:written_book"},"source":"minecraft:written_book"}"##,
        ),
    ]);
    let star = |fuel| crafting::result(3, 3, &grid(&[stack(fuel, 1), stack(ItemKind::RedDye, 1)]));
    assert_eq!(
        star(ItemKind::Sugar).map(|made| made.item),
        Some(ItemKind::FireworkStar.id())
    );
    assert_eq!(star(ItemKind::Gunpowder), None);
    let boots = crafting::result(
        3,
        3,
        &grid(&[stack(ItemKind::LeatherBoots, 1), stack(ItemKind::RedDye, 1)]),
    )
    .unwrap();
    assert!(boots.components.contains_key("minecraft:dyed_color"));
    let arrows = crafting::result(
        3,
        3,
        &(0..9)
            .map(|cell| {
                if cell == 4 {
                    stack(ItemKind::LingeringPotion, 1)
                } else {
                    stack(ItemKind::Arrow, 1)
                }
            })
            .collect::<Vec<_>>(),
    )
    .unwrap();
    assert_eq!(arrows.item, ItemKind::TippedArrow.id());
    assert_eq!(arrows.count.get(), 8);
    let pot = crafting::result(
        3,
        3,
        &grid(&[
            None,
            stack(ItemKind::Brick, 1),
            None,
            stack(ItemKind::Brick, 1),
            None,
            stack(ItemKind::Brick, 1),
            None,
            stack(ItemKind::Brick, 1),
        ]),
    )
    .unwrap();
    assert_eq!(pot.item, ItemKind::DecoratedPot.id());
    let mut book = stack(ItemKind::WrittenBook, 1).unwrap();
    book.components.insert(
        "minecraft:written_book_content",
        rspigot_nbt::Compound::new().with("generation", 0),
    );
    let copies =
        crafting::result(3, 3, &grid(&[Some(book), stack(ItemKind::WritableBook, 1)])).unwrap();
    assert_eq!(copies.item, ItemKind::WrittenBook.id());
    assert_eq!(copies.count.get(), 1);
}

#[test]
fn a_brewing_recipe_mixes_and_a_same_id_recipe_replaces_the_vanilla_one() {
    let _server = load(&[
        (
            "t:swift",
            r#"{"type":"minecraft:brewing","input":{"item":"minecraft:potion","potion_contents":{"potions":"minecraft:awkward"}},"reagent":{"item":"minecraft:sugar"},"output":{"id":"minecraft:potion","components":{"minecraft:potion_contents":{"potion":"minecraft:swiftness"}}}}"#,
        ),
        (
            "minecraft:brewing/lingering_potion_awkward_blaze_powder",
            r#"{"type":"minecraft:brewing","input":{"item":"minecraft:lingering_potion","potion_contents":{"potions":"minecraft:awkward"}},"reagent":{"item":"minecraft:breeze_rod"},"output":{"id":"minecraft:lingering_potion","components":{"minecraft:potion_contents":{"potion":"minecraft:strength"}}}}"#,
        ),
    ]);
    let awkward = potion::stack(ItemKind::Potion, "minecraft:awkward");
    let sugar = stack(ItemKind::Sugar, 1).unwrap();
    let mixed = brewing::mixed(&awkward, &sugar).unwrap();
    assert!(potion::PotionContents::of(&mixed).is("minecraft:swiftness"));
    assert!(brewing::is_reagent(&sugar));
    let lingering = potion::stack(ItemKind::LingeringPotion, "minecraft:awkward");
    let blaze = stack(ItemKind::BlazePowder, 1).unwrap();
    assert_eq!(brewing::mixed(&lingering, &blaze), Some(lingering.clone()));
    let breeze = stack(ItemKind::BreezeRod, 1).unwrap();
    let strong = brewing::mixed(&lingering, &breeze).unwrap();
    assert!(potion::PotionContents::of(&strong).is("minecraft:strength"));
}
