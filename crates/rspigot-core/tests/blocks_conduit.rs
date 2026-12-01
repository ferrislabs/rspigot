#[path = "blocks_common/mod.rs"]
mod blocks_common;
mod common;

use blocks_common::*;
use common::*;
use rspigot_blocks::BlockKind;
use rspigot_core::events::ClientEvent;
use rspigot_domain::effect::EffectDuration;
use rspigot_domain::{BlockPos, BlockStateId};
use rspigot_entities::EntityKind as Kind;
use rspigot_nbt::Compound;

const CONDUIT: BlockPos = BlockPos::new(14, 66, 8);
const PLAYER_WATER: BlockPos = BlockPos::new(8, 64, 8);
const POOL: BlockPos = BlockPos::new(17, 70, 8);

fn water() -> BlockStateId {
    BlockKind::Water.default_state()
}

fn conduit_cells(frame: usize) -> Cells {
    let mut cells = Cells::default();
    for dx in -1..=1 {
        for dy in -1..=1 {
            for dz in -1..=1 {
                cells.blocks.push((CONDUIT.offset(dx, dy, dz), water()));
            }
        }
    }
    let mut placed = 0;
    for dx in -2i32..=2 {
        for dy in -2i32..=2 {
            for dz in -2i32..=2 {
                let (ax, ay, az) = (dx.abs(), dy.abs(), dz.abs());
                let outside = ax > 1 || ay > 1 || az > 1;
                let ring = dx == 0 && (ay == 2 || az == 2)
                    || dy == 0 && (ax == 2 || az == 2)
                    || dz == 0 && (ax == 2 || ay == 2);
                if outside && ring && placed < frame {
                    cells.blocks.push((
                        CONDUIT.offset(dx, dy, dz),
                        BlockKind::Prismarine.default_state(),
                    ));
                    placed += 1;
                }
            }
        }
    }
    cells.blocks.push((
        CONDUIT,
        BlockKind::Conduit
            .state_with(&[("waterlogged", "true")])
            .unwrap(),
    ));
    cells.blocks.push((PLAYER_WATER, water()));
    cells.blocks.push((POOL, water()));
    cells.entity(CONDUIT, "conduit", Compound::new())
}

fn powers(events: &[ClientEvent]) -> Vec<(u8, EffectDuration, bool)> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::EffectApplied { effect, .. }
                if effect.effect.name() == Some("minecraft:conduit_power") =>
            {
                Some((effect.amplifier, effect.duration, effect.ambient))
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_framed_conduit_in_water_gives_conduit_power_to_a_swimmer_in_range() {
    let mut s = scene_of(conduit_cells(42), 3, 0);
    s.tick(45);
    assert_eq!(
        powers(&s.players[0].link.take()),
        vec![(0, EffectDuration::Ticks(260), true)]
    );
}

#[test]
fn a_conduit_with_too_few_frame_blocks_stays_idle() {
    let mut s = scene_of(conduit_cells(15), 3, 0);
    s.tick(45);
    assert!(powers(&s.players[0].link.take()).is_empty());
}

#[test]
fn the_effect_needs_water_or_rain_on_the_player() {
    let mut s = scene_of(conduit_cells(42), 3, 0);
    s.tick(2);
    console(&mut s, "setblock 8 64 8 air");
    s.players[0].link.take();
    s.tick(90);
    assert!(powers(&s.players[0].link.take()).is_empty());
}

#[test]
fn a_conduit_placed_in_the_world_gets_its_block_entity() {
    let mut s = scene_of(Cells::default(), 3, 0);
    console(&mut s, "setblock 3 64 3 conduit");
    assert!(s.server.block_entity_nbt(BlockPos::new(3, 64, 3)).is_some());
}

#[test]
fn a_full_conduit_hurts_a_hostile_mob_in_water_within_eight_blocks() {
    let mut s = scene_of(conduit_cells(42), 3, 0);
    s.tick(2);
    console(&mut s, "summon zombie 17.5 70 8.5 {NoAI:1b}");
    let before = s.server.entities_of(Kind::Zombie)[0].health.unwrap();
    s.tick(45);
    let after = s.server.entities_of(Kind::Zombie)[0].health.unwrap();
    assert_eq!(before - after, 4.0);
}

#[test]
fn a_conduit_with_less_than_forty_two_blocks_does_not_attack() {
    let mut s = scene_of(conduit_cells(41), 3, 0);
    s.tick(2);
    console(&mut s, "summon zombie 17.5 70 8.5 {NoAI:1b}");
    let before = s.server.entities_of(Kind::Zombie)[0].health.unwrap();
    s.tick(45);
    let after = s.server.entities_of(Kind::Zombie)[0].health.unwrap();
    assert_eq!(before, after);
}

fn conduit_updates(events: &[ClientEvent]) -> Vec<Compound> {
    events
        .iter()
        .filter_map(|event| match event {
            ClientEvent::BlockEntityUpdate { pos, kind, data } if *pos == CONDUIT => {
                assert_eq!(*kind, "conduit");
                Some(data.clone())
            }
            _ => None,
        })
        .collect()
}

fn stored_target(s: &common::Scene) -> Option<rspigot_nbt::Tag> {
    s.server
        .block_entity_nbt(CONDUIT)
        .and_then(|data| data.get("Target").cloned())
}

fn uuid_array(uuid: uuid::Uuid) -> rspigot_nbt::Tag {
    let value = uuid.as_u128();
    rspigot_nbt::Tag::IntArray(vec![
        (value >> 96) as i32,
        (value >> 64) as i32,
        (value >> 32) as i32,
        value as i32,
    ])
}

#[test]
fn a_new_conduit_target_is_stored_and_sent_to_chunk_viewers() {
    let mut s = scene_of(conduit_cells(42), 3, 0);
    s.tick(2);
    console(&mut s, "summon zombie 17.5 70 8.5 {NoAI:1b}");
    s.players[0].link.take();
    s.tick(45);
    let uuid = s.server.entities_of(Kind::Zombie)[0].uuid;
    assert_eq!(stored_target(&s), Some(uuid_array(uuid)));
    let updates = conduit_updates(&s.players[0].link.take());
    assert_eq!(updates.len(), 1);
    assert_eq!(updates[0].get("Target"), Some(&uuid_array(uuid)));
}

#[test]
fn a_living_target_within_range_is_kept_hurt_and_not_resent() {
    let mut s = scene_of(conduit_cells(42), 3, 0);
    s.tick(2);
    console(&mut s, "summon zombie 17.5 70 8.5 {NoAI:1b}");
    s.tick(45);
    let first = s.server.entities_of(Kind::Zombie)[0].uuid;
    console(&mut s, "summon zombie 17.5 70 9.5 {NoAI:1b}");
    let before: Vec<_> = s
        .server
        .entities_of(Kind::Zombie)
        .iter()
        .map(|z| (z.uuid, z.health.unwrap()))
        .collect();
    s.players[0].link.take();
    s.tick(40);
    assert_eq!(stored_target(&s), Some(uuid_array(first)));
    assert!(conduit_updates(&s.players[0].link.take()).is_empty());
    for zombie in s.server.entities_of(Kind::Zombie) {
        let was = before.iter().find(|(u, _)| *u == zombie.uuid).unwrap().1;
        let lost = was - zombie.health.unwrap();
        assert_eq!(lost, if zombie.uuid == first { 4.0 } else { 0.0 });
    }
}

#[test]
fn a_target_that_dies_is_removed_without_damage_and_resent_empty() {
    let mut s = scene_of(conduit_cells(42), 3, 0);
    s.tick(2);
    console(&mut s, "summon zombie 17.5 70 8.5 {NoAI:1b}");
    s.tick(45);
    console(&mut s, "summon zombie 17.5 70 9.5 {NoAI:1b}");
    console(
        &mut s,
        "kill @e[type=zombie,x=17.5,y=70,z=8.5,distance=..0.4]",
    );
    s.tick(1);
    let before: Vec<_> = s
        .server
        .entities_of(Kind::Zombie)
        .iter()
        .filter_map(|z| z.health.filter(|health| *health > 0.0))
        .collect();
    s.players[0].link.take();
    s.tick(40);
    assert_eq!(stored_target(&s), None);
    let updates = conduit_updates(&s.players[0].link.take());
    assert_eq!(updates, vec![Compound::new()]);
    let after: Vec<_> = s
        .server
        .entities_of(Kind::Zombie)
        .iter()
        .filter_map(|z| z.health.filter(|health| *health > 0.0))
        .collect();
    assert_eq!(before, after);
}

#[test]
fn a_target_at_eight_blocks_or_more_is_dropped_without_damage() {
    let mut s = scene_of(conduit_cells(42), 3, 0);
    s.tick(2);
    console(&mut s, "summon zombie 17.5 70 8.5 {NoAI:1b}");
    s.tick(45);
    assert!(stored_target(&s).is_some());
    console(&mut s, "tp @e[type=zombie] 22.5 66 8.5");
    let before = s.server.entities_of(Kind::Zombie)[0].health.unwrap();
    s.players[0].link.take();
    s.tick(40);
    assert_eq!(stored_target(&s), None);
    assert_eq!(
        conduit_updates(&s.players[0].link.take()),
        vec![Compound::new()]
    );
    assert_eq!(
        s.server.entities_of(Kind::Zombie)[0].health.unwrap(),
        before
    );
}
