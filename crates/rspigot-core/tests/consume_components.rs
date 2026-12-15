mod common;

use common::*;
use rspigot_core::config::PluginSettings;
use rspigot_core::events::{Hand, PlayerInput};
use rspigot_core::plugins::{Answer, InventoryOrder, ItemSpec, Order, PlayerState, Question};
use rspigot_domain::Rotation;
use rspigot_nbt::{Compound, Tag};

const SEED: u64 = 11;

fn scene_of() -> Scene {
    scene_on(
        server(PluginSettings::default()).with_rng_seed(SEED),
        &["Alice"],
        Vec::new(),
    )
}

fn stack(item: &str, components: Compound) -> ItemSpec {
    let mut spec = ItemSpec::of(item, 1);
    rspigot_nbt::write_network(&mut spec.components, &Tag::Compound(components));
    spec
}

fn eat(s: &mut Scene, item: ItemSpec) {
    let alice = s.players[0].clone();
    s.act(Order::Inventory {
        player: alice.id,
        order: InventoryOrder::Set {
            slot: 0,
            item: Some(item),
        },
    });
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItem {
            hand: Hand::Main,
            sequence: 1,
            rotation: Rotation::new(0.0, 0.0),
        },
    );
    s.tick(70);
}

fn state(s: &mut Scene) -> PlayerState {
    let Answer::Player(state) = s.ask(Question::Player(s.players[0].id)) else {
        panic!("expected Alice");
    };
    state
}

fn has(state: &PlayerState, key: &str) -> bool {
    state.effects.iter().any(|effect| effect.key == key)
}

#[test]
fn potion_contents_on_a_consumable_stick_apply_their_effects() {
    let mut s = scene_of();
    eat(
        &mut s,
        stack(
            "minecraft:stick",
            Compound::new()
                .with("minecraft:consumable", Compound::new())
                .with(
                    "minecraft:potion_contents",
                    Compound::new().with("potion", "minecraft:swiftness"),
                ),
        ),
    );
    assert!(has(&state(&mut s), "minecraft:speed"));
}

#[test]
fn stew_effects_on_a_consumable_stick_apply_their_effects() {
    let mut s = scene_of();
    eat(
        &mut s,
        stack(
            "minecraft:stick",
            Compound::new()
                .with("minecraft:consumable", Compound::new())
                .with(
                    "minecraft:suspicious_stew_effects",
                    Tag::List(vec![Tag::Compound(
                        Compound::new()
                            .with("id", "minecraft:blindness")
                            .with("duration", 160),
                    )]),
                ),
        ),
    );
    assert!(has(&state(&mut s), "minecraft:blindness"));
}

#[test]
fn a_stick_without_those_components_applies_no_effect() {
    let mut s = scene_of();
    eat(
        &mut s,
        stack(
            "minecraft:stick",
            Compound::new().with("minecraft:consumable", Compound::new()),
        ),
    );
    assert!(state(&mut s).effects.is_empty());
}
