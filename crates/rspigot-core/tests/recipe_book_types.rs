mod common;

use common::*;
use rspigot_core::commands::{CommandOutcome, CommandSender, execute};
use rspigot_core::events::{BookDisplay, BookEntry, ClientEvent};

const STONECUTTING: &str = "minecraft:stone_bricks_from_stone_stonecutting";
const SMITHING: &str = "minecraft:netherite_axe_smithing";
const TRIM: &str = "minecraft:bolt_armor_trim_smithing_template_smithing_trim";
const CAMPFIRE: &str = "minecraft:cooked_beef_from_campfire_cooking";
const STONECUTTING_ADVANCEMENT: &str =
    "minecraft:recipes/building_blocks/stone_bricks_from_stone_stonecutting";

fn added(player: &Player) -> Vec<BookEntry> {
    player
        .link
        .take()
        .into_iter()
        .filter_map(|event| match event {
            ClientEvent::RecipeBookAdd { entries, .. } => Some(entries),
            _ => None,
        })
        .flatten()
        .collect()
}

fn give(s: &mut Scene, recipe: &str) {
    let line = format!("recipe give Alice {recipe}");
    assert_eq!(
        execute(&mut s.server, CommandSender::Console, &line),
        CommandOutcome::Success
    );
}

#[test]
fn recipe_give_unlocks_a_stonecutting_a_smithing_and_a_campfire_recipe_and_the_client_receives_them()
 {
    let mut s = scene(&["Alice"]);
    let alice = s.players[0].clone();
    alice.link.take();
    for recipe in [STONECUTTING, SMITHING, TRIM, CAMPFIRE] {
        give(&mut s, recipe);
    }
    let known = s.server.known_recipes(alice.id);
    for recipe in [STONECUTTING, SMITHING, TRIM, CAMPFIRE] {
        assert!(known.contains(&recipe), "{recipe}");
    }
    let entries = added(&alice);
    assert_eq!(entries.len(), 4);
    assert!(
        entries
            .iter()
            .any(|e| matches!(e.display, BookDisplay::Stonecutter { .. }) && e.category == 10)
    );
    assert!(
        entries
            .iter()
            .filter(|e| matches!(e.display, BookDisplay::Smithing { .. }) && e.category == 11)
            .count()
            == 2
    );
    assert!(
        entries
            .iter()
            .any(|e| matches!(e.display, BookDisplay::Furnace { .. }) && e.category == 12)
    );
    assert!(entries.iter().all(|e| e.notify && e.highlight));
}

#[test]
fn an_advancement_reward_unlocks_a_stonecutting_recipe_and_the_client_receives_it() {
    let mut s = scene(&["Alice"]);
    let alice = s.players[0].clone();
    alice.link.take();
    let line = format!("advancement grant Alice only {STONECUTTING_ADVANCEMENT}");
    assert_eq!(
        execute(&mut s.server, CommandSender::Console, &line),
        CommandOutcome::Success
    );
    assert!(s.server.known_recipes(alice.id).contains(&STONECUTTING));
    assert!(
        added(&alice)
            .iter()
            .any(|e| matches!(e.display, BookDisplay::Stonecutter { .. }))
    );
}

#[test]
fn recipe_give_all_unlocks_every_recipe_of_the_book() {
    let mut s = scene(&["Alice"]);
    let alice = s.players[0].clone();
    give(&mut s, "*");
    assert_eq!(
        s.server.known_recipes(alice.id).len(),
        rspigot_data::recipe_book::all().len()
    );
}
