mod common;

use common::*;
use rspigot_core::events::{ClientEvent, Inbound};
use rspigot_core::plugins::events::EntityPotionEffectCause;
use rspigot_core::plugins::{EventKind, EventPayload, InventoryOrder, ItemSpec, Order};
use rspigot_domain::effect::{EffectDuration, EffectInstance};

const WATER_BREATHING: &str = "minecraft:water_breathing";
const HELMET_TICKS: u32 = 200;
const HEAD_SLOT: i32 = 39;
const SETTLE_TICKS: u32 = 5;

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn wear(s: &mut Scene, item: &str) {
    let alice = s.players[0].id;
    s.act(Order::Inventory {
        player: alice,
        order: InventoryOrder::Set {
            slot: HEAD_SLOT,
            item: Some(ItemSpec::of(item, 1)),
        },
    });
}

fn submerge(s: &mut Scene) {
    console(s, "fill -2 63 -2 2 72 2 minecraft:water");
}

fn applied(events: &[ClientEvent]) -> Vec<EffectInstance> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::EffectApplied { effect, .. }
                if effect.effect.name() == Some(WATER_BREATHING) =>
            {
                Some(*effect)
            }
            _ => None,
        })
        .collect()
}

fn removed(events: &[ClientEvent]) -> usize {
    events
        .iter()
        .filter(|event| {
            matches!(event, ClientEvent::EffectRemoved { effect, .. }
                if effect.name() == Some(WATER_BREATHING))
        })
        .count()
}

fn after(s: &mut Scene, ticks: u32) -> Vec<ClientEvent> {
    s.tick(ticks);
    s.players[0].link.take()
}

#[test]
fn a_turtle_helmet_out_of_water_gives_water_breathing_after_one_tick() {
    let mut s = scene(&["Alice"]);
    wear(&mut s, "minecraft:turtle_helmet");
    let events = after(&mut s, 1);
    let found = applied(&events);
    assert_eq!(found.len(), 1, "{events:?}");
    let effect = found[0];
    assert_eq!(effect.duration, EffectDuration::Ticks(HELMET_TICKS));
    assert_eq!(effect.amplifier, 0);
    assert!(!effect.ambient);
    assert!(!effect.visible);
    assert!(effect.show_icon);
}

#[test]
fn a_turtle_helmet_under_water_does_not_refresh_the_effect() {
    let mut s = scene(&["Alice"]);
    submerge(&mut s);
    wear(&mut s, "minecraft:turtle_helmet");
    let events = after(&mut s, SETTLE_TICKS);
    assert!(applied(&events).is_empty(), "{events:?}");
}

#[test]
fn the_effect_runs_out_once_the_wearer_stays_under_water() {
    let mut s = scene(&["Alice"]);
    wear(&mut s, "minecraft:turtle_helmet");
    after(&mut s, 1);
    submerge(&mut s);
    let events = after(&mut s, HELMET_TICKS + SETTLE_TICKS);
    assert_eq!(removed(&events), 1, "{events:?}");
    assert!(applied(&events).is_empty());
}

#[test]
fn no_helmet_gives_no_effect() {
    let mut s = scene(&["Alice"]);
    let events = after(&mut s, SETTLE_TICKS);
    assert!(applied(&events).is_empty());
}

#[test]
fn another_helmet_gives_no_effect() {
    let mut s = scene(&["Alice"]);
    wear(&mut s, "minecraft:iron_helmet");
    let events = after(&mut s, SETTLE_TICKS);
    assert!(applied(&events).is_empty());
}

#[test]
fn the_effect_goes_through_the_potion_event_with_the_turtle_helmet_cause() {
    let mut s = scene_with(&["Alice"], vec![deciding(1, EventKind::EntityPotionEffect)]);
    wear(&mut s, "minecraft:turtle_helmet");
    s.tick(1);
    let asked = last_asked(&s.plugin, EventKind::EntityPotionEffect);
    let EventPayload::EntityPotionEffect(payload) = &asked.payload else {
        panic!("expected a potion effect event");
    };
    assert_eq!(payload.cause, EntityPotionEffectCause::TurtleHelmet);
    assert_eq!(
        payload
            .new_effect
            .as_ref()
            .map(|effect| effect.key.as_str()),
        Some(WATER_BREATHING)
    );
}

#[test]
fn cancelling_the_event_leaves_the_wearer_without_the_effect() {
    let mut s = scene_with(&["Alice"], vec![deciding(1, EventKind::EntityPotionEffect)]);
    s.players[0].link.take();
    wear(&mut s, "minecraft:turtle_helmet");
    s.tick(1);
    let asked = last_asked(&s.plugin, EventKind::EntityPotionEffect);
    rule_on(&mut s.server, 1, asked.id, true, None);
    let events = after(&mut s, 1);
    assert!(applied(&events).is_empty(), "{events:?}");
}
