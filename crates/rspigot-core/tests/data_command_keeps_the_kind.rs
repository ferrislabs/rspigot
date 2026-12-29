mod common;

use common::*;
use rspigot_core::events::{ClientEvent, EntityKind, Inbound};

const SETTLE_TICKS: u32 = 40;

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn assert_kind_kept(s: &mut Scene, command: &str) {
    console(s, "kill @e[type=!minecraft:player]");
    s.tick(SETTLE_TICKS);
    s.players[0].link.take();
    console(s, "summon minecraft:zombie_villager 8.5 64 8.5");
    s.tick(SETTLE_TICKS);
    let (entity, announced) = s.players[0]
        .link
        .take()
        .iter()
        .find_map(|event| match event {
            ClientEvent::SpawnEntity {
                entity,
                kind: kind @ EntityKind::Other(_),
                ..
            } => Some((*entity, *kind)),
            _ => None,
        })
        .expect("the spawn of the zombie villager");

    console(s, command);
    s.tick(SETTLE_TICKS);

    let mut described = 0;
    for event in s.players[0].link.take() {
        match event {
            ClientEvent::RemoveEntities(ids) => assert!(!ids.contains(&entity), "{command}"),
            ClientEvent::SpawnEntity { entity: other, .. } => {
                assert_ne!(other, entity, "{command}");
            }
            ClientEvent::EntityMetadata {
                entity: other,
                kind,
                ..
            } if other == entity => {
                assert_eq!(kind, announced, "{command}");
                described += 1;
            }
            _ => {}
        }
    }
    assert!(
        described > 0,
        "{command}: no metadata of the entity was sent"
    );
}

#[test]
fn a_data_command_cannot_change_the_entity_kind() {
    let mut s = scene(&["Alice"]);
    s.tick(SETTLE_TICKS);
    assert_kind_kept(
        &mut s,
        "data modify entity @e[type=minecraft:zombie_villager,limit=1] id set value \"minecraft:sheep\"",
    );
    assert_kind_kept(
        &mut s,
        "data merge entity @e[type=minecraft:zombie_villager,limit=1] {id:\"minecraft:sheep\"}",
    );
}
