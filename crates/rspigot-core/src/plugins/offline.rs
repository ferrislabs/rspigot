use crossbeam_channel::Receiver;
use rspigot_domain::BlockPos;
use rspigot_domain::player::PlayerId;
use rspigot_domain::raid::MAX_RAID_OMEN_LEVEL;
use rspigot_domain::trial_spawner::Config as TrialConfig;
use rspigot_nbt::Compound;
use uuid::Uuid;

use crate::player_data::unix_millis;
use crate::plugins::actions::Reply;
use crate::plugins::extras::{OfflineView, RaidView, TrialConfigView, TrialSpawnerView};
use crate::plugins::{Answer, ExtraAnswer, ToPlugin};
use crate::ports::{ClientLink, StoreError};
use crate::server::Server;

const WAIT: std::time::Duration = std::time::Duration::from_secs(10);

type Loaded = Result<Option<Compound>, StoreError>;

struct Wait {
    reply: Reply,
    uuid: Uuid,
    loaded: Receiver<Loaded>,
    deadline: std::time::Instant,
}

impl std::fmt::Debug for Wait {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Wait")
            .field("reply", &self.reply)
            .field("uuid", &self.uuid)
            .finish_non_exhaustive()
    }
}

#[derive(Debug, Default)]
pub(crate) struct OfflineReads {
    waiting: Vec<Wait>,
}

fn view_of(uuid: Uuid, name: Option<String>, saved: Option<&Compound>) -> OfflineView {
    let bukkit = saved.and_then(|data| data.get_compound("bukkit"));
    let first = bukkit.and_then(|bukkit| bukkit.get_i64("firstPlayed"));
    let last = bukkit.and_then(|bukkit| bukkit.get_i64("lastPlayed"));
    OfflineView {
        uuid,
        name: name.or_else(|| {
            bukkit
                .and_then(|bukkit| bukkit.get_str("lastKnownName"))
                .map(str::to_owned)
        }),
        first_played_ms: first.unwrap_or(0),
        last_played_ms: last.unwrap_or(0),
        has_played_before: saved.is_some(),
        online: false,
    }
}

fn trial_view(config: &TrialConfig) -> TrialConfigView {
    TrialConfigView {
        spawn_range: config.spawn_range,
        total_mobs: config.total_mobs,
        simultaneous_mobs: config.simultaneous_mobs,
        total_mobs_per_player: config.total_mobs_added_per_player,
        simultaneous_mobs_per_player: config.simultaneous_mobs_added_per_player,
        ticks_between_spawn: config.ticks_between_spawn,
    }
}

impl<L: ClientLink> Server<L> {
    pub(super) fn begin_offline_read(
        &mut self,
        connection: u64,
        request: u64,
        uuid: Uuid,
    ) -> Option<Answer> {
        if let Some(player) = self.players.get(&PlayerId(uuid)) {
            return Some(Answer::Extra(ExtraAnswer::OfflinePlayer(OfflineView {
                uuid,
                name: Some(player.profile.name.clone()),
                first_played_ms: player.first_played_ms,
                last_played_ms: unix_millis(),
                has_played_before: true,
                online: true,
            })));
        }
        let Some(loaded) = self
            .player_io
            .as_ref()
            .and_then(|io| io.request_load(PlayerId(uuid)))
        else {
            return Some(Answer::Refused(
                "the player files cannot be read".to_owned(),
            ));
        };
        let deadline = std::time::Instant::now() + WAIT;
        self.plugins.offline_reads.waiting.push(Wait {
            reply: Reply {
                connection,
                request,
            },
            uuid,
            loaded,
            deadline,
        });
        None
    }

    pub(crate) fn poll_offline_reads(&mut self) {
        if self.plugins.offline_reads.waiting.is_empty() {
            return;
        }
        let now = std::time::Instant::now();
        let name_of = |server: &Self, uuid: Uuid| {
            server
                .config
                .user_cache
                .by_uuid(uuid, std::time::SystemTime::now())
                .map(|cached| cached.name)
        };
        let mut answers = Vec::new();
        let waiting = std::mem::take(&mut self.plugins.offline_reads.waiting);
        let mut kept = Vec::new();
        for wait in waiting {
            match wait.loaded.try_recv() {
                Ok(Ok(saved)) => {
                    let name = name_of(self, wait.uuid);
                    let view = view_of(wait.uuid, name, saved.as_ref());
                    answers.push((wait.reply, Answer::Extra(ExtraAnswer::OfflinePlayer(view))));
                }
                Ok(Err(error)) => answers.push((wait.reply, Answer::Refused(error.to_string()))),
                Err(crossbeam_channel::TryRecvError::Empty) if wait.deadline > now => {
                    kept.push(wait);
                }
                Err(_) => answers.push((
                    wait.reply,
                    Answer::Refused("the player file was not read in time".to_owned()),
                )),
            }
        }
        self.plugins.offline_reads.waiting = kept;
        for (reply, answer) in answers {
            self.plugins.send(
                reply.connection,
                ToPlugin::Answer {
                    request: reply.request,
                    answer,
                },
            );
        }
    }

    pub(crate) fn forget_offline_reads(&mut self, connection: u64) {
        self.plugins
            .offline_reads
            .waiting
            .retain(|wait| wait.reply.connection != connection);
    }

    pub(super) fn offline_listing(&self) -> Vec<(Uuid, String, bool)> {
        let mut found: Vec<(Uuid, String, bool)> = self
            .players
            .values()
            .map(|player| (player.profile.id.0, player.profile.name.clone(), true))
            .collect();
        let now = std::time::SystemTime::now();
        for cached in self.config.user_cache.snapshot() {
            if cached.expires > now && found.iter().all(|(uuid, _, _)| *uuid != cached.uuid) {
                found.push((cached.uuid, cached.name, false));
            }
        }
        found.sort_by_key(|entry| entry.1.to_lowercase());
        found
    }

    pub(super) fn raid_views(&self) -> Vec<RaidView> {
        self.raids()
            .iter()
            .map(|raid| RaidView {
                raid: self.raid_ref(raid.id, raid.center()),
                heroes: raid.heroes().collect(),
            })
            .collect()
    }

    pub(super) fn set_raid_omen(&mut self, id: i32, level: i32) -> Result<(), String> {
        if !(0..=MAX_RAID_OMEN_LEVEL).contains(&level) {
            return Err(format!(
                "the bad omen level must be between 0 and {MAX_RAID_OMEN_LEVEL}"
            ));
        }
        let raid = self
            .raids
            .set
            .get_mut(id)
            .ok_or_else(|| format!("there is no raid {id}"))?;
        raid.set_raid_omen_level(level);
        Ok(())
    }

    pub(super) fn trial_spawner_view(&self, pos: BlockPos) -> Option<TrialSpawnerView> {
        let block = self.world.chunks.block(pos)?;
        let (full, data) = self.trial_at(pos)?;
        let game_time = self.world.level.game_time;
        Some(TrialSpawnerView {
            state: crate::trial_spawner::state_of(block).name(),
            ominous: crate::trial_spawner::is_ominous(block),
            cooldown_length: full.target_cooldown_length,
            required_player_range: full.required_player_range,
            remaining_cooldown: (data.cooldown_ends_at - game_time).max(0),
            tracked_players: data.detected_players,
            tracked_entities: data.current_mobs,
            normal: trial_view(&full.normal.resolve()),
            ominous_config: trial_view(&full.ominous.resolve()),
        })
    }

    pub(super) fn edit_trial_spawner(
        &mut self,
        pos: BlockPos,
        cooldown_length: Option<i32>,
        required_player_range: Option<i32>,
    ) -> Result<(), String> {
        if cooldown_length.is_some_and(|ticks| ticks < 0)
            || required_player_range.is_some_and(|range| range < 1)
        {
            return Err("the cooldown or the player range is out of range".to_owned());
        }
        let (mut full, _) = self
            .trial_at(pos)
            .ok_or_else(|| "there is no trial spawner there".to_owned())?;
        if let Some(ticks) = cooldown_length {
            full.target_cooldown_length = ticks;
        }
        if let Some(range) = required_player_range {
            full.required_player_range = range;
        }
        let chunk = self
            .world
            .chunks
            .chunk_mut(pos.chunk())
            .ok_or_else(|| "the chunk is not loaded".to_owned())?;
        let existing = chunk
            .block_entity(pos)
            .ok_or_else(|| "the trial spawner has no data".to_owned())?;
        let (kind, mut data) = (existing.kind.clone(), existing.data.clone());
        full.write(&mut data);
        chunk.set_block_entity(rspigot_domain::chunk::BlockEntity { pos, kind, data });
        Ok(())
    }
}
