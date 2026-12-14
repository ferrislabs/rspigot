mod common;

use common::*;
use rspigot_core::plugins::{Answer, EntityOrder, EntityTrait, Order, Question};
use rspigot_domain::{EntityId, Vec3};
use rspigot_nbt::Tag;

const AT: Vec3 = Vec3::new(4.5, 64.0, 4.5);

fn arena() -> Scene {
    let mut s = scene(&["Alice"]);
    stream_chunk_of(&mut s, AT.block());
    s
}

fn spawn(s: &mut Scene, kind: &str) -> EntityId {
    let Answer::Spawned(view) = s.ask(Question::Spawn {
        kind: kind.into(),
        position: AT,
    }) else {
        panic!("expected the spawned {kind}");
    };
    view.id
}

fn change(s: &mut Scene, entity: EntityId, change: EntityTrait) {
    s.act(Order::Entity {
        entity,
        order: EntityOrder::Change(change),
    });
}

fn saved(s: &Scene, entity: EntityId) -> rspigot_nbt::Compound {
    s.server.saved_entity(entity).expect("the entity is saved")
}

fn refused(s: &Scene, word: &str) -> bool {
    s.warnings().iter().any(|warning| warning.contains(word))
}

#[test]
fn an_armor_stand_takes_its_flags_and_a_pose() {
    let mut s = arena();
    let stand = spawn(&mut s, "minecraft:armor_stand");

    change(&mut s, stand, EntityTrait::ArmorStandSmall(true));
    change(&mut s, stand, EntityTrait::ArmorStandArms(true));
    change(&mut s, stand, EntityTrait::ArmorStandNoBasePlate(true));
    change(&mut s, stand, EntityTrait::ArmorStandMarker(true));
    change(
        &mut s,
        stand,
        EntityTrait::ArmorStandPose {
            part: 3,
            x: 10.0,
            y: 20.0,
            z: 30.0,
        },
    );

    let data = saved(&s, stand);
    assert_eq!(data.get_bool("Small"), Some(true));
    assert_eq!(data.get_bool("ShowArms"), Some(true));
    assert_eq!(data.get_bool("NoBasePlate"), Some(true));
    assert_eq!(data.get_bool("Marker"), Some(true));
    let pose = data.get_compound("Pose").expect("a pose");
    assert_eq!(
        pose.get_list("RightArm"),
        Some(&[Tag::Float(10.0), Tag::Float(20.0), Tag::Float(30.0)][..])
    );
    assert!(s.warnings().is_empty());
}

#[test]
fn an_armor_stand_change_on_a_zombie_or_with_a_bad_part_is_refused() {
    let mut s = arena();
    let zombie = spawn(&mut s, "minecraft:zombie");
    let stand = spawn(&mut s, "minecraft:armor_stand");

    change(&mut s, zombie, EntityTrait::ArmorStandSmall(true));
    assert!(refused(&s, "armor_stand"));

    change(
        &mut s,
        stand,
        EntityTrait::ArmorStandPose {
            part: 9,
            x: 0.0,
            y: 0.0,
            z: 0.0,
        },
    );
    assert!(refused(&s, "pose"));
}

#[test]
fn an_arrow_takes_crit_pierce_damage_and_pickup() {
    let mut s = arena();
    let arrow = spawn(&mut s, "minecraft:arrow");

    change(&mut s, arrow, EntityTrait::ArrowCrit(true));
    change(&mut s, arrow, EntityTrait::ArrowPierceLevel(3));
    change(&mut s, arrow, EntityTrait::ArrowBaseDamage(5.5));
    change(&mut s, arrow, EntityTrait::ArrowPickup(1));

    let data = saved(&s, arrow);
    assert_eq!(data.get_bool("crit"), Some(true));
    assert_eq!(data.get_i64("PierceLevel"), Some(3));
    assert_eq!(data.get_f64("damage"), Some(5.5));
    assert_eq!(data.get_i64("pickup"), Some(1));
    assert!(s.warnings().is_empty());
}

#[test]
fn an_arrow_refuses_a_negative_damage_a_huge_pierce_and_an_unknown_pickup() {
    let mut s = arena();
    let arrow = spawn(&mut s, "minecraft:arrow");

    change(&mut s, arrow, EntityTrait::ArrowBaseDamage(-1.0));
    change(&mut s, arrow, EntityTrait::ArrowPierceLevel(300));
    change(&mut s, arrow, EntityTrait::ArrowPickup(7));

    assert_eq!(s.warnings().len(), 3);
}

#[test]
fn a_villager_takes_a_type_and_a_level() {
    let mut s = arena();
    let villager = spawn(&mut s, "minecraft:villager");

    change(&mut s, villager, EntityTrait::VillagerType(4));
    change(&mut s, villager, EntityTrait::VillagerLevel(4));

    let villager_data = saved(&s, villager);
    let data = villager_data
        .get_compound("VillagerData")
        .expect("villager data");
    assert_eq!(data.get_str("type"), Some("minecraft:snow"));
    assert_eq!(data.get_i64("level"), Some(4));
}

#[test]
fn a_villager_refuses_an_unknown_type_and_a_level_out_of_range() {
    let mut s = arena();
    let villager = spawn(&mut s, "minecraft:villager");

    change(&mut s, villager, EntityTrait::VillagerType(7));
    change(&mut s, villager, EntityTrait::VillagerLevel(6));
    change(&mut s, villager, EntityTrait::VillagerLevel(0));

    assert_eq!(s.warnings().len(), 3);
}
