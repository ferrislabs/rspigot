mod common;

use common::*;
use rspigot_core::events::Inbound;
use rspigot_core::plugins::{Answer, Question};
use rspigot_domain::BlockPos;
use rspigot_domain::dimension_type_info::{DimensionTypeInfo, OVERWORLD_INFO, register};

const FIRE: BlockPos = BlockPos::new(4, 64, 4);
const TICKS: u32 = 2400;

fn fire_after_burning_time() -> bool {
    let mut s = scene(&["Alice"]);
    stream_chunk_of(&mut s, FIRE);
    s.server
        .handle(Inbound::Console("setblock 4 64 4 fire".to_owned()));
    s.server.deliver();
    s.tick(TICKS);
    match s.ask(Question::Block(FIRE)) {
        Answer::Block(state) => state.kind == "minecraft:fire",
        other => panic!("expected a block, got {other:?}"),
    }
}

#[test]
fn fire_on_a_block_of_the_type_infiniburn_tag_never_burns_out() {
    assert!(
        !fire_after_burning_time(),
        "fire on plain stone should have died"
    );
    register(
        "minecraft:overworld",
        DimensionTypeInfo {
            infiniburn: "minecraft:base_stone_overworld",
            ..OVERWORLD_INFO
        },
    );
    assert!(fire_after_burning_time());
}
