use rand::Rng;
use rspigot_blocks::BlockKind;
use rspigot_domain::chunk::BlockEntity;
use rspigot_domain::entity::reward;
use rspigot_domain::player::PlayerId;
use rspigot_domain::sculk_spread::{self as spread, Cursor, SculkLevel};
use rspigot_domain::{BlockPos, BlockStateId, EntityId, Identifier, Vec3};
use rspigot_entities::SoundSource;
use rspigot_nbt::Compound;

use crate::advancements::AdvancementEvent;
use crate::game_events::TimerKind;
use crate::mobs::ServerRandom;
use crate::plugins::events::SculkBloom;
use crate::plugins::gaps::{BloomStep, GapStep};
use crate::plugins::steps::SpreadEffects;
use crate::plugins::{EventPayload, Lane};
use crate::ports::ClientLink;
use crate::server::Server;

const DEATH_LIFT: f64 = 0.5;
const BLOOM: &str = "bloom";
fn centre(pos: BlockPos) -> Vec3 {
    Vec3::new(
        f64::from(pos.x) + 0.5,
        f64::from(pos.y) + 0.5,
        f64::from(pos.z) + 0.5,
    )
}

impl<L: ClientLink> Server<L> {
    pub(crate) fn sculk_catalyst_death(&mut self, victim: EntityId, killer: Option<PlayerId>) {
        let Some(entity) = self.entities.store.get(victim) else {
            return;
        };
        if entity.living().is_none() || !reward::should_drop_experience(entity) {
            return;
        }
        let at = entity.base.position;
        let Some(catalyst) = self.catalyst_listening(at) else {
            return;
        };
        let Some(entity) = self.entities.store.get(victim) else {
            return;
        };
        let experience = reward::base_experience_reward(entity, &mut ServerRandom(&mut self.rng));
        if experience <= 0 {
            return;
        }
        let step = BloomStep {
            catalyst,
            at,
            experience,
            killer,
            victim,
        };
        self.fire_gap(Lane::Block(catalyst), GapStep::Bloom(step), move |_| {
            Some(EventPayload::SculkBloom(SculkBloom {
                block: catalyst,
                charge: experience,
            }))
        });
    }

    pub(crate) fn finish_catalyst_death(&mut self, step: BloomStep) {
        let BloomStep {
            catalyst,
            at,
            experience,
            killer,
            victim,
        } = step;
        if experience <= 0 {
            return;
        }
        let start = Vec3::new(at.x, at.y + DEATH_LIFT, at.z).block();
        let mut cursors = self.catalyst_cursors(catalyst);
        spread::add_cursors(&mut cursors, start, experience);
        self.store_catalyst_cursors(catalyst, &cursors);
        self.schedule_sculk(catalyst, 1, TimerKind::Catalyst);
        if let Some(player) = killer {
            let from = self.players.get(&player).map_or(at, |p| p.position);
            let mut event = AdvancementEvent::named("minecraft:kill_mob_near_sculk_catalyst");
            event.entities = self.slot_near("entity", victim, from).into_iter().collect();
            self.trigger_event(player, event);
        }
        self.catalyst_bloom(catalyst);
    }

    fn catalyst_listening(&self, at: Vec3) -> Option<BlockPos> {
        let origin = at.block();
        let range = spread::CATALYST_RANGE;
        let limit = f64::from(range * range);
        let mut best: Option<(f64, BlockPos)> = None;
        for dx in -range..=range {
            for dy in -range..=range {
                for dz in -range..=range {
                    let pos = origin.offset(dx, dy, dz);
                    let distance = centre(pos).distance_squared(at);
                    if distance > limit || best.is_some_and(|(nearest, _)| nearest <= distance) {
                        continue;
                    }
                    if self
                        .world
                        .chunks
                        .block(pos)
                        .is_some_and(|state| state.kind() == Some(BlockKind::SculkCatalyst))
                    {
                        best = Some((distance, pos));
                    }
                }
            }
        }
        best.map(|(_, pos)| pos)
    }

    fn catalyst_bloom(&mut self, pos: BlockPos) {
        let Some(state) = self.world.chunks.block(pos) else {
            return;
        };
        if let Some(bloomed) = state.with_property(BLOOM, "true") {
            self.set_block(pos, bloomed);
        }
        let pitch = 0.6 + self.rng.random::<f32>() * 0.4;
        self.play_sound(
            None,
            centre(pos),
            spread::BLOOM_SOUND,
            SoundSource::Blocks,
            2.0,
            pitch,
        );
        self.schedule_sculk(pos, spread::BLOOM_TICKS, TimerKind::CatalystBloom);
    }

    pub(crate) fn catalyst_bloom_end(&mut self, pos: BlockPos) {
        let Some(state) = self.world.chunks.block(pos) else {
            return;
        };
        if state.kind() == Some(BlockKind::SculkCatalyst)
            && let Some(calm) = state.with_property(BLOOM, "false")
        {
            self.set_block(pos, calm);
        }
    }

    fn catalyst_cursors(&self, pos: BlockPos) -> Vec<Cursor> {
        self.world
            .chunks
            .get(pos.chunk())
            .and_then(|chunk| chunk.block_entity(pos))
            .map(|entity| spread::load(entity.data.get(spread::CURSORS_KEY)))
            .unwrap_or_default()
    }

    fn store_catalyst_cursors(&mut self, pos: BlockPos, cursors: &[Cursor]) {
        let Some(chunk) = self.world.chunks.chunk_mut(pos.chunk()) else {
            return;
        };
        let mut entity = chunk
            .block_entity(pos)
            .cloned()
            .unwrap_or_else(|| BlockEntity {
                pos,
                kind: Identifier::minecraft("sculk_catalyst"),
                data: Compound::new(),
            });
        entity
            .data
            .insert(spread::CURSORS_KEY, spread::save(cursors));
        chunk.set_block_entity(entity);
    }

    pub(crate) fn catalyst_tick(&mut self, pos: BlockPos) {
        if self
            .world
            .chunks
            .block(pos)
            .is_none_or(|state| state.kind() != Some(BlockKind::SculkCatalyst))
        {
            return;
        }
        let cursors = self.catalyst_cursors(pos);
        let mut level = CatalystLevel { server: self };
        let outcome = spread::update_cursors(cursors, &mut level, pos);
        self.store_catalyst_cursors(pos, &outcome.cursors);
        for (at, data) in outcome.events {
            self.level_event(spread::CHARGE_LEVEL_EVENT, at, data);
        }
        if !outcome.cursors.is_empty() {
            self.schedule_sculk(pos, 1, TimerKind::Catalyst);
        }
    }
}

struct CatalystLevel<'a, L: ClientLink> {
    server: &'a mut Server<L>,
}

impl<L: ClientLink> SculkLevel for CatalystLevel<'_, L> {
    fn state(&self, pos: BlockPos) -> Option<BlockStateId> {
        self.server.world.chunks.block(pos)
    }

    fn place_spread(&mut self, source: BlockPos, pos: BlockPos, state: BlockStateId) -> bool {
        let block_entity = match state.kind() {
            Some(BlockKind::SculkSensor) => Some("sculk_sensor"),
            Some(BlockKind::SculkShrieker) => Some("sculk_shrieker"),
            _ => None,
        };
        let effects = SpreadEffects {
            block_entity,
            ..SpreadEffects::default()
        };
        self.server
            .spread_block(source, pos, state, Vec::new(), effects);
        self.server.world.chunks.block(pos) == Some(state)
    }

    fn set(&mut self, pos: BlockPos, state: BlockStateId) {
        self.server.set_block(pos, state);
    }

    fn play(&mut self, pos: BlockPos, sound: &'static str) {
        self.server
            .play_sound(None, centre(pos), sound, SoundSource::Blocks, 1.0, 1.0);
    }

    fn roll(&mut self, bound: i32) -> i32 {
        self.server.rng.random_range(0..bound)
    }
}
