mod common;

use common::*;
use rspigot_core::config::PluginSettings;
use rspigot_core::events::{Direction, Hand, Inbound, PlayerInput};
use rspigot_core::plugins::{InventoryOrder, ItemSpec, Order};
use rspigot_domain::{BlockPos, Vec3};
use rspigot_entities::EntityKind as Kind;
use rspigot_nbt::{Compound, Tag};

const FLOOR: BlockPos = BlockPos::new(2, 63, 2);
const SPAWNER: BlockPos = BlockPos::new(2, 64, 2);

fn scene_of() -> Scene {
    let mut s = scene_on(
        server(PluginSettings::default()).with_rng_seed(9),
        &["Alice"],
        Vec::new(),
    );
    stream_chunk_of(&mut s, FLOOR);
    s.tick(2);
    s
}

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn egg(item: &str, components: Compound) -> ItemSpec {
    let mut spec = ItemSpec::of(item, 1);
    rspigot_nbt::write_network(&mut spec.components, &Tag::Compound(components));
    spec
}

fn entity_data(fields: Compound) -> Compound {
    Compound::new().with("minecraft:entity_data", fields)
}

fn hold(s: &mut Scene, item: ItemSpec) {
    let alice = s.players[0].clone();
    s.act(Order::Inventory {
        player: alice.id,
        order: InventoryOrder::Set {
            slot: 0,
            item: Some(item),
        },
    });
}

fn use_on(s: &mut Scene, pos: BlockPos) {
    let alice = s.players[0].clone();
    send_input(
        &mut s.server,
        &alice,
        PlayerInput::UseItemOn {
            hand: Hand::Main,
            pos,
            face: Direction::Up,
            cursor: Vec3::new(0.5, 1.0, 0.5),
            inside_block: false,
            sequence: 2,
        },
    );
    s.tick(2);
}

fn spawn(s: &mut Scene, item: ItemSpec) {
    console(s, "gamemode survival Alice");
    hold(s, item);
    use_on(s, FLOOR);
}

fn only(s: &Scene, kind: Kind) -> Compound {
    let all = s.server.entities_of(kind);
    assert_eq!(all.len(), 1, "{kind:?}");
    s.server.saved_entity(all[0].id).expect("saved entity")
}

fn spawner_entity(s: &Scene) -> Compound {
    s.server
        .block_entity_nbt(SPAWNER)
        .and_then(|data| data.get_compound("SpawnData").cloned())
        .and_then(|data| data.get_compound("entity").cloned())
        .expect("spawn data")
}

fn spawner_scene(operator: bool) -> Scene {
    let mut s = scene_of();
    console(&mut s, "setblock 2 64 2 minecraft:spawner");
    if operator {
        console(&mut s, "op Alice");
    }
    s
}

#[test]
fn a_spawn_egg_applies_the_entity_data_of_its_stack() {
    let mut s = scene_of();
    spawn(
        &mut s,
        egg(
            "minecraft:cow_spawn_egg",
            entity_data(
                Compound::new()
                    .with("id", "minecraft:cow")
                    .with("NoAI", 1i8)
                    .with("Silent", 1i8),
            ),
        ),
    );
    let saved = only(&s, Kind::Cow);
    assert_eq!(saved.get_i64("NoAI"), Some(1));
    assert_eq!(saved.get_i64("Silent"), Some(1));
}

#[test]
fn a_spawn_egg_spawns_the_type_named_by_its_entity_data() {
    let mut s = scene_of();
    spawn(
        &mut s,
        egg(
            "minecraft:pig_spawn_egg",
            entity_data(Compound::new().with("id", "minecraft:cow")),
        ),
    );
    assert_eq!(s.server.entities_of(Kind::Cow).len(), 1);
    assert!(s.server.entities_of(Kind::Pig).is_empty());
}

#[test]
fn a_spawn_egg_applies_its_variant_components() {
    let mut s = scene_of();
    spawn(
        &mut s,
        egg(
            "minecraft:chicken_spawn_egg",
            Compound::new().with("minecraft:chicken/variant", "minecraft:cold"),
        ),
    );
    assert_eq!(
        only(&s, Kind::Chicken).get_str("variant"),
        Some("minecraft:cold")
    );
    let mut s = scene_of();
    spawn(
        &mut s,
        egg(
            "minecraft:sheep_spawn_egg",
            Compound::new().with("minecraft:sheep/color", "red"),
        ),
    );
    assert_eq!(only(&s, Kind::Sheep).get_i64("Color"), Some(14));
}

#[test]
fn a_spawn_egg_applies_the_variant_and_the_collar_of_a_cat() {
    let mut s = scene_of();
    spawn(
        &mut s,
        egg(
            "minecraft:cat_spawn_egg",
            Compound::new()
                .with("minecraft:cat/variant", "minecraft:black")
                .with("minecraft:cat/collar", "blue"),
        ),
    );
    let saved = only(&s, Kind::Cat);
    assert_eq!(saved.get_str("variant"), Some("minecraft:black"));
    assert_eq!(saved.get_i64("CollarColor"), Some(11));
}

#[test]
fn a_player_who_is_not_an_operator_cannot_set_operator_only_entity_data() {
    let mut s = scene_of();
    spawn(
        &mut s,
        egg(
            "minecraft:pig_spawn_egg",
            entity_data(
                Compound::new()
                    .with("id", "minecraft:command_block_minecart")
                    .with("Command", "say hi"),
            ),
        ),
    );
    let saved = only(&s, Kind::CommandBlockMinecart);
    assert!(saved.get_str("Command").is_none_or(str::is_empty));
}

#[test]
fn an_operator_sets_operator_only_entity_data() {
    let mut s = scene_of();
    console(&mut s, "op Alice");
    spawn(
        &mut s,
        egg(
            "minecraft:pig_spawn_egg",
            entity_data(
                Compound::new()
                    .with("id", "minecraft:command_block_minecart")
                    .with("Command", "say hi"),
            ),
        ),
    );
    assert_eq!(
        only(&s, Kind::CommandBlockMinecart).get_str("Command"),
        Some("say hi")
    );
}

#[test]
fn a_spawn_egg_used_on_a_spawner_merges_the_entity_data_for_an_operator() {
    let mut s = spawner_scene(true);
    console(&mut s, "gamemode survival Alice");
    hold(
        &mut s,
        egg(
            "minecraft:zombie_spawn_egg",
            entity_data(
                Compound::new()
                    .with("id", "minecraft:zombie")
                    .with("NoAI", 1i8),
            ),
        ),
    );
    use_on(&mut s, SPAWNER);
    let entity = spawner_entity(&s);
    assert_eq!(entity.get_str("id"), Some("minecraft:zombie"));
    assert_eq!(entity.get_i64("NoAI"), Some(1));
}

#[test]
fn a_spawn_egg_used_on_a_spawner_ignores_the_entity_data_for_a_player_who_is_not_an_operator() {
    let mut s = spawner_scene(false);
    console(&mut s, "gamemode survival Alice");
    hold(
        &mut s,
        egg(
            "minecraft:zombie_spawn_egg",
            entity_data(
                Compound::new()
                    .with("id", "minecraft:zombie")
                    .with("NoAI", 1i8),
            ),
        ),
    );
    use_on(&mut s, SPAWNER);
    let entity = spawner_entity(&s);
    assert_eq!(entity.get_str("id"), Some("minecraft:zombie"));
    assert!(entity.get_i64("NoAI").is_none());
}

#[test]
fn a_spawn_egg_used_on_a_spawner_takes_the_type_of_its_entity_data() {
    let mut s = spawner_scene(false);
    console(&mut s, "gamemode survival Alice");
    hold(
        &mut s,
        egg(
            "minecraft:pig_spawn_egg",
            entity_data(Compound::new().with("id", "minecraft:cow")),
        ),
    );
    use_on(&mut s, SPAWNER);
    assert_eq!(spawner_entity(&s).get_str("id"), Some("minecraft:cow"));
}
