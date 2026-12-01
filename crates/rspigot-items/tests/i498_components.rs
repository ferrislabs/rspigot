use rspigot_items::{BrewingFuel, ItemKind, KineticCondition, KineticWeapon, MobVisibility};

#[test]
fn iron_axe_has_the_axe_block_transformer() {
    assert_eq!(ItemKind::IronAxe.block_transformer(), Some("minecraft:axe"));
    assert_eq!(ItemKind::IronHoe.block_transformer(), Some("minecraft:hoe"));
    assert_eq!(
        ItemKind::IronShovel.block_transformer(),
        Some("minecraft:shovel")
    );
}

#[test]
fn blaze_powder_brewing_fuel_resolves_the_context_providers() {
    assert_eq!(
        ItemKind::BlazePowder.brewing_fuel(),
        Some(BrewingFuel {
            uses: 20,
            speed: 1.0
        })
    );
}

#[test]
fn iron_spear_kinetic_weapon_copies_the_report() {
    assert_eq!(
        ItemKind::IronSpear.kinetic_weapon(),
        Some(KineticWeapon {
            contact_cooldown_ticks: 10,
            delay_ticks: 12,
            damage_multiplier: 0.95,
            forward_movement: 0.38,
            damage: Some(KineticCondition {
                max_duration_ticks: 225,
                min_speed: 0.0,
                min_relative_speed: 4.6,
            }),
            knockback: Some(KineticCondition {
                max_duration_ticks: 135,
                min_speed: 5.1,
                min_relative_speed: 0.0,
            }),
            dismount: Some(KineticCondition {
                max_duration_ticks: 50,
                min_speed: 11.0,
                min_relative_speed: 0.0,
            }),
            sound: Some("minecraft:item.spear.use"),
            hit_sound: Some("minecraft:item.spear.hit"),
        })
    );
    let wooden = ItemKind::WoodenSpear.kinetic_weapon().unwrap();
    assert_eq!(wooden.sound, Some("minecraft:item.spear_wood.use"));
}

#[test]
fn zombie_head_mob_visibility_targets_the_zombie() {
    assert_eq!(
        ItemKind::ZombieHead.mob_visibility(),
        Some(MobVisibility {
            targets: &["minecraft:zombie"],
            tag: None,
            visibility: 0.5
        })
    );
    assert!(ItemKind::CreeperHead.mob_visibility().is_some());
    assert!(ItemKind::PiglinHead.mob_visibility().is_some());
    assert!(ItemKind::SkeletonSkull.mob_visibility().is_some());
}

#[test]
fn stick_has_none_of_the_four_components() {
    assert_eq!(ItemKind::Stick.block_transformer(), None);
    assert_eq!(ItemKind::Stick.brewing_fuel(), None);
    assert_eq!(ItemKind::Stick.kinetic_weapon(), None);
    assert_eq!(ItemKind::Stick.mob_visibility(), None);
}
