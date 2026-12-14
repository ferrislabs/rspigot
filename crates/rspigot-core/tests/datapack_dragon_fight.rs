use rspigot_domain::dimension_type_info::{DimensionTypeInfo, END_INFO, OVERWORLD_INFO, register};
use rspigot_domain::world::Dimension;

#[test]
fn the_dragon_fight_follows_the_has_ender_dragon_fight_of_the_type() {
    assert!(Dimension::end().has_dragon_fight());
    assert!(!Dimension::overworld().has_dragon_fight());
    register(
        "minecraft:the_end",
        DimensionTypeInfo {
            has_ender_dragon_fight: false,
            ..END_INFO
        },
    );
    register(
        "minecraft:overworld",
        DimensionTypeInfo {
            has_ender_dragon_fight: true,
            ..OVERWORLD_INFO
        },
    );
    assert!(!Dimension::end().has_dragon_fight());
    assert!(Dimension::overworld().has_dragon_fight());
}
