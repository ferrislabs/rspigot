use super::state::{SPAWN_DISTANCE_CHUNK, SpawnPlayer};
use crate::ChunkPos;

fn fill(players: &[SpawnPlayer], chunks: &mut Vec<ChunkPos>) {
    chunks.clear();
    for player in players {
        let center = player.position.chunk();
        for dx in -SPAWN_DISTANCE_CHUNK..=SPAWN_DISTANCE_CHUNK {
            for dz in -SPAWN_DISTANCE_CHUNK..=SPAWN_DISTANCE_CHUNK {
                chunks.push(ChunkPos::new(center.x + dx, center.z + dz));
            }
        }
    }
    chunks.sort_unstable();
    chunks.dedup();
}

pub fn spawn_candidates(players: &[SpawnPlayer]) -> Vec<ChunkPos> {
    let mut chunks = Vec::new();
    fill(players, &mut chunks);
    chunks
}

#[derive(Debug, Clone, Default)]
pub struct SpawnCandidates {
    key: Vec<ChunkPos>,
    chunks: Vec<ChunkPos>,
    rebuilds: u64,
}

impl SpawnCandidates {
    pub fn refresh(&mut self, players: &[SpawnPlayer]) -> bool {
        let unchanged = self.key.len() == players.len()
            && self
                .key
                .iter()
                .zip(players)
                .all(|(chunk, player)| *chunk == player.position.chunk());
        if unchanged {
            return false;
        }
        self.key.clear();
        self.key
            .extend(players.iter().map(|player| player.position.chunk()));
        fill(players, &mut self.chunks);
        self.rebuilds += 1;
        true
    }

    pub fn chunks(&self) -> &[ChunkPos] {
        &self.chunks
    }

    pub fn contains(&self, chunk: ChunkPos) -> bool {
        self.chunks.binary_search(&chunk).is_ok()
    }

    pub fn rebuilds(&self) -> u64 {
        self.rebuilds
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Vec3;
    use crate::spawn::state::SpawnPlayer;
    use proptest::prelude::*;

    fn at(x: f64, z: f64) -> SpawnPlayer {
        SpawnPlayer {
            position: Vec3::new(x, 64.0, z),
            spectator: false,
        }
    }

    #[test]
    fn spawn_candidates_cover_seventeen_chunks_square_per_player() {
        let chunks = spawn_candidates(&[at(0.0, 0.0)]);
        assert_eq!(chunks.len(), 289);
        assert!(chunks.windows(2).all(|pair| pair[0] < pair[1]));
    }

    proptest! {
        #[test]
        fn chunks_match_fresh_candidates_after_every_step(
            steps in proptest::collection::vec(
                proptest::collection::vec((-400i32..400, -400i32..400), 0..5),
                1..20,
            )
        ) {
            let mut candidates = SpawnCandidates::default();
            for step in steps {
                let players: Vec<SpawnPlayer> =
                    step.iter().map(|(x, z)| at(f64::from(*x), f64::from(*z))).collect();
                candidates.refresh(&players);
                let fresh = spawn_candidates(&players);
                prop_assert_eq!(candidates.chunks(), fresh.as_slice());
                for chunk in candidates.chunks() {
                    prop_assert!(candidates.contains(*chunk));
                }
            }
        }
    }

    #[test]
    fn refresh_reports_rebuild_only_when_a_player_chunk_changes() {
        let mut candidates = SpawnCandidates::default();
        assert!(!candidates.refresh(&[]));
        assert!(candidates.refresh(&[at(1.0, 1.0)]));
        assert_eq!(candidates.rebuilds(), 1);
        assert!(!candidates.refresh(&[at(5.5, 9.0)]));
        assert!(!candidates.refresh(&[at(15.9, 0.1)]));
        assert_eq!(candidates.rebuilds(), 1);
        assert!(candidates.refresh(&[at(16.0, 0.0)]));
        assert!(candidates.refresh(&[at(16.0, 0.0), at(0.0, 0.0)]));
        assert!(candidates.refresh(&[at(16.0, 0.0)]));
        assert!(candidates.refresh(&[]));
        assert!(candidates.chunks().is_empty());
        assert_eq!(candidates.rebuilds(), 5);
    }
}
