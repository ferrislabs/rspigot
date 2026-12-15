mod common;

use std::sync::Arc;
use std::time::Duration;

use common::*;
use rspigot_core::events::Inbound;
use rspigot_core::plugins::{Answer, Question};
use rspigot_core::ports::{
    DatapackError, DatapackSource, PackContents, PackExtras, PackFile, PackMeta, PackRegistryFile,
};
use rspigot_domain::Identifier;

struct Packs(Vec<PackExtras>);

impl DatapackSource for Packs {
    fn read_packs(&self) -> Result<Vec<PackContents>, DatapackError> {
        Ok(vec![PackContents {
            name: "main".to_owned(),
            meta: PackMeta::default(),
            ..PackContents::default()
        }])
    }

    fn read_extras(&self) -> Result<Vec<PackExtras>, DatapackError> {
        Ok(self.0.clone())
    }
}

fn damage_type(id: &str, scaling: &str) -> PackRegistryFile {
    PackRegistryFile {
        registry: "damage_type".to_owned(),
        file: PackFile {
            id: Identifier::parse(id).expect("id"),
            text: format!(r#"{{"message_id":"custom","scaling":"{scaling}","exhaustion":0.0}}"#),
        },
    }
}

fn scene_with_types() -> Scene {
    let packs = Packs(vec![PackExtras {
        name: "main".to_owned(),
        registries: vec![
            damage_type("t:steady", "never"),
            damage_type("t:scaled", "always"),
        ],
        ..PackExtras::default()
    }]);
    let mut server = calm_server().with_datapacks(Arc::new(packs));
    server.start(Duration::from_secs(10));
    scene_on(server, &["Alice"], Vec::new())
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn health(s: &mut Scene) -> f32 {
    match s.ask(Question::Player(s.players[0].id)) {
        Answer::Player(state) => state.health,
        _ => panic!("expected the player"),
    }
}

fn after(command: &str) -> f32 {
    let mut s = scene_with_types();
    console(&mut s, "difficulty hard");
    console(&mut s, command);
    s.tick(1);
    health(&mut s)
}

#[test]
fn a_datapack_damage_type_is_accepted_and_hurts() {
    assert_eq!(after("damage Alice 4 t:steady"), 16.0);
}

#[test]
fn a_datapack_damage_type_applies_its_difficulty_scaling() {
    assert_eq!(after("damage Alice 4 t:scaled"), 14.0);
}

#[test]
fn an_unknown_damage_type_is_still_refused() {
    assert_eq!(after("damage Alice 4 t:missing"), 20.0);
}

#[test]
fn the_difficulty_scaling_of_a_datapack_type_applies_to_players_only() {
    let mut s = scene_with_types();
    console(&mut s, "difficulty hard");
    console(
        &mut s,
        "execute at Alice run summon minecraft:iron_golem ~2 ~ ~ {NoAI:1b}",
    );
    console(
        &mut s,
        "damage @e[type=minecraft:iron_golem,limit=1] 4 t:scaled",
    );
    s.tick(1);
    let golem = s
        .server
        .entities_of(rspigot_entities::EntityKind::IronGolem)[0]
        .id;
    let health = s
        .server
        .saved_entity(golem)
        .and_then(|nbt| nbt.get_f64("Health"));
    assert_eq!(health, Some(96.0));
}
