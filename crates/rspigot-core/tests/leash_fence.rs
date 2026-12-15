mod common;

use common::*;
use rspigot_core::events::{Direction, Hand, Inbound, PlayerInput};
use rspigot_domain::{BlockPos, EntityId, Vec3};
use rspigot_entities::EntityKind as Kind;

const FENCE: BlockPos = BlockPos::new(3, 64, 3);

fn console(s: &mut Scene, line: &str) {
    s.server.handle(Inbound::Console(line.to_owned()));
    s.server.deliver();
}

fn summoned(s: &mut Scene, line: &str, kind: Kind) -> EntityId {
    let before: Vec<EntityId> = s.server.entities_of(kind).iter().map(|e| e.id).collect();
    console(s, line);
    s.server
        .entities_of(kind)
        .iter()
        .map(|e| e.id)
        .find(|id| !before.contains(id))
        .expect("a new entity")
}

fn click(s: &mut Scene, player: &Player, target: EntityId) {
    send_input(
        &mut s.server,
        player,
        PlayerInput::Interact {
            target,
            hand: Hand::Main,
            sneaking: false,
            location: Vec3::new(0.0, 0.5, 0.0),
        },
    );
}

fn use_block(s: &mut Scene, player: &Player, pos: BlockPos) {
    s.server.handle(Inbound::Input {
        player: player.id,
        input: PlayerInput::UseItemOn {
            hand: Hand::Main,
            pos,
            face: Direction::Up,
            cursor: Vec3::new(0.5, 1.0, 0.5),
            inside_block: false,
            sequence: 1,
        },
    });
    s.server.deliver();
}

fn holder_block(s: &Scene, mob: EntityId) -> Option<Vec<i32>> {
    s.server
        .saved_entity(mob)
        .and_then(|nbt| nbt.get_int_array("leash").map(<[i32]>::to_vec))
}

fn knots(s: &Scene) -> usize {
    s.server.entities_of(Kind::LeashKnot).len()
}

fn led_cow_and_a_fence(s: &mut Scene) -> EntityId {
    let alice = s.players[0].clone();
    console(s, "give Alice lead 2");
    console(s, "setblock 3 64 3 minecraft:oak_fence");
    let cow = summoned(s, "summon cow 1.5 64 0.5 {NoAI:1b}", Kind::Cow);
    click(s, &alice, cow);
    cow
}

#[test]
fn clicking_a_fence_ties_the_led_mob_to_a_knot_on_it() {
    let mut s = scene(&["Alice"]);
    let alice = s.players[0].clone();
    let cow = led_cow_and_a_fence(&mut s);
    assert_eq!(knots(&s), 0);
    use_block(&mut s, &alice, FENCE);
    s.tick(1);
    assert_eq!(knots(&s), 1);
    assert_eq!(holder_block(&s, cow), Some(vec![FENCE.x, FENCE.y, FENCE.z]));
}

#[test]
fn clicking_the_knot_takes_the_mob_back() {
    let mut s = scene(&["Alice"]);
    let alice = s.players[0].clone();
    let cow = led_cow_and_a_fence(&mut s);
    use_block(&mut s, &alice, FENCE);
    s.tick(1);
    let knot = s.server.entities_of(Kind::LeashKnot)[0].id;
    click(&mut s, &alice, knot);
    s.tick(2);
    assert_eq!(knots(&s), 0);
    assert_eq!(holder_block(&s, cow), None);
    assert!(
        s.server
            .saved_entity(cow)
            .is_some_and(|nbt| nbt.get("leash").is_some())
    );
}

#[test]
fn punching_the_knot_frees_the_mob() {
    let mut s = scene(&["Alice"]);
    let alice = s.players[0].clone();
    let cow = led_cow_and_a_fence(&mut s);
    use_block(&mut s, &alice, FENCE);
    s.tick(1);
    let knot = s.server.entities_of(Kind::LeashKnot)[0].id;
    send_input(&mut s.server, &alice, PlayerInput::Attack(knot));
    s.tick(2);
    assert_eq!(knots(&s), 0);
    assert!(
        s.server
            .saved_entity(cow)
            .is_some_and(|nbt| nbt.get("leash").is_none())
    );
}
