use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use crossbeam_channel::{RecvTimeoutError, Sender as Waiter, bounded};
use rspigot_core::plugins::generation::{
    GeneratedChunk, GenerationDimension, GenerationError, build_column, failed_column,
};
use rspigot_core::ports::ChunkGenerator;
use rspigot_domain::chunk::ChunkColumn;
use rspigot_domain::world::Dimension;
use rspigot_domain::{ChunkPos, Vec3};
use rspigot_plugin_protocol::v1;
use tokio::sync::mpsc;
use tokio::sync::mpsc::error::TrySendError;

pub const GENERATION_DEADLINE: Duration = Duration::from_secs(10);
pub const GENERATION_QUEUE: usize = 4096;
pub const BREAKER_COOLDOWN: Duration = Duration::from_secs(30);
const SPAWN_COLUMN: f64 = 0.5;

pub(crate) type Requests = mpsc::Sender<v1::GenerateChunk>;

pub(crate) enum Outcome {
    Chunk(GeneratedChunk),
    Failed(String),
}

enum Wake {
    Reply(Outcome),
    Gone,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Breaker {
    Healthy,
    Broken { retry_at: Instant, probing: bool },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Admission {
    Normal,
    Probe,
}

impl Breaker {
    fn admit(&mut self, now: Instant) -> Option<Admission> {
        match self {
            Self::Healthy => Some(Admission::Normal),
            Self::Broken { retry_at, probing } if !*probing && now >= *retry_at => {
                *probing = true;
                Some(Admission::Probe)
            }
            Self::Broken { .. } => None,
        }
    }

    fn missed(&mut self, now: Instant, admission: Admission) -> bool {
        match (*self, admission) {
            (Self::Healthy, _) => {
                *self = Self::Broken {
                    retry_at: now + BREAKER_COOLDOWN,
                    probing: false,
                };
                true
            }
            (Self::Broken { .. }, Admission::Probe) => {
                *self = Self::Broken {
                    retry_at: now + BREAKER_COOLDOWN,
                    probing: false,
                };
                false
            }
            (Self::Broken { .. }, Admission::Normal) => false,
        }
    }

    fn released(&mut self, admission: Admission) {
        if let (Self::Broken { probing, .. }, Admission::Probe) = (self, admission) {
            *probing = false;
        }
    }
}

struct Provider {
    plugin: String,
    connection: u64,
    requests: Requests,
    spawn: Option<Vec3>,
    breaker: Breaker,
}

struct Pending {
    connection: u64,
    reply: Waiter<Wake>,
}

#[derive(Default)]
struct State {
    providers: HashMap<String, Provider>,
    pending: HashMap<u64, Pending>,
}

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    next_request: AtomicU64,
}

#[derive(Clone, Default)]
pub struct GeneratorHub {
    shared: Arc<Shared>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum Refusal {
    #[error("`{0}` is not a generator name")]
    Name(String),
    #[error("generator {name} is already provided by plugin {plugin}")]
    Taken { name: String, plugin: String },
}

#[derive(Debug, thiserror::Error)]
enum Failure {
    #[error("no plugin provides the generator {0}")]
    NotRegistered(String),
    #[error("the plugin cannot take the request: its queue is full or gone")]
    Unreachable,
    #[error("the generator is marked broken after a missed deadline, no request was sent")]
    Broken,
    #[error("the plugin did not answer within {0:?}")]
    Deadline(Duration, bool),
    #[error("the plugin disconnected before it answered")]
    Gone,
    #[error("the plugin reported: {0}")]
    Reported(String),
    #[error("malformed reply: {0}")]
    Malformed(#[from] GenerationError),
}

impl GeneratorHub {
    fn state(&self) -> MutexGuard<'_, State> {
        self.shared
            .state
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn register(
        &self,
        plugin: &str,
        connection: u64,
        name: &str,
        spawn: Option<Vec3>,
        requests: &Requests,
    ) -> Result<(), Refusal> {
        if !rspigot_core::worlds::GeneratorName::parse(name).is_some() {
            return Err(Refusal::Name(name.to_owned()));
        }
        let mut state = self.state();
        if let Some(held) = state.providers.get(name)
            && held.plugin != plugin
            && !held.requests.is_closed()
        {
            return Err(Refusal::Taken {
                name: name.to_owned(),
                plugin: held.plugin.clone(),
            });
        }
        state.providers.insert(
            name.to_owned(),
            Provider {
                plugin: plugin.to_owned(),
                connection,
                requests: requests.clone(),
                spawn,
                breaker: Breaker::Healthy,
            },
        );
        Ok(())
    }

    pub(crate) fn deliver(&self, connection: u64, request: u64, outcome: Outcome) -> bool {
        let mut state = self.state();
        if state
            .pending
            .get(&request)
            .is_none_or(|pending| pending.connection != connection)
        {
            return false;
        }
        let pending = state.pending.remove(&request);
        drop(state);
        pending.is_some_and(|pending| pending.reply.send(Wake::Reply(outcome)).is_ok())
    }

    pub(crate) fn retire(&self, connection: u64) {
        let mut state = self.state();
        state
            .providers
            .retain(|_, provider| provider.connection != connection);
        let gone: Vec<u64> = state
            .pending
            .iter()
            .filter(|(_, pending)| pending.connection == connection)
            .map(|(id, _)| *id)
            .collect();
        let waiting: Vec<Pending> = gone
            .iter()
            .filter_map(|id| state.pending.remove(id))
            .collect();
        drop(state);
        for pending in waiting {
            let _ = pending.reply.send(Wake::Gone);
        }
    }

    pub fn provides(&self, name: &str) -> bool {
        self.state()
            .providers
            .get(name)
            .is_some_and(|provider| !provider.requests.is_closed())
    }

    pub fn generator(&self, name: &str, seed: i64) -> PluginGenerator {
        PluginGenerator {
            hub: self.clone(),
            name: name.to_owned(),
            seed,
            deadline: GENERATION_DEADLINE,
            unregistered_reported: AtomicBool::new(false),
        }
    }

    fn submit(
        &self,
        now: Instant,
        name: &str,
        request: impl FnOnce(u64) -> v1::GenerateChunk,
    ) -> Result<(u64, Admission, crossbeam_channel::Receiver<Wake>), Failure> {
        let id = self.shared.next_request.fetch_add(1, Ordering::Relaxed) + 1;
        let (waiter, wake) = bounded(1);
        let mut state = self.state();
        let Some(provider) = state.providers.get_mut(name) else {
            return Err(Failure::NotRegistered(name.to_owned()));
        };
        let admission = provider.breaker.admit(now).ok_or(Failure::Broken)?;
        let connection = provider.connection;
        match provider.requests.try_send(request(id)) {
            Ok(()) => {}
            Err(TrySendError::Full(_) | TrySendError::Closed(_)) => {
                provider.breaker.released(admission);
                return Err(Failure::Unreachable);
            }
        }
        state.pending.insert(
            id,
            Pending {
                connection,
                reply: waiter,
            },
        );
        Ok((id, admission, wake))
    }

    fn forget(&self, request: u64) {
        self.state().pending.remove(&request);
    }

    fn missed(&self, name: &str, now: Instant, admission: Admission) -> bool {
        self.state()
            .providers
            .get_mut(name)
            .is_some_and(|provider| provider.breaker.missed(now, admission))
    }

    fn answered(&self, name: &str) {
        if let Some(provider) = self.state().providers.get_mut(name) {
            provider.breaker = Breaker::Healthy;
        }
    }

    fn released(&self, name: &str, admission: Admission) {
        if let Some(provider) = self.state().providers.get_mut(name) {
            provider.breaker.released(admission);
        }
    }

    fn spawn_of(&self, name: &str) -> Option<Vec3> {
        self.state()
            .providers
            .get(name)
            .and_then(|provider| provider.spawn)
    }

    #[cfg(test)]
    fn pending_count(&self) -> usize {
        self.state().pending.len()
    }
}

pub struct PluginGenerator {
    hub: GeneratorHub,
    name: String,
    seed: i64,
    deadline: Duration,
    unregistered_reported: AtomicBool,
}

impl PluginGenerator {
    #[must_use]
    pub fn with_deadline(mut self, deadline: Duration) -> Self {
        self.deadline = deadline;
        self
    }

    pub fn name(&self) -> &str {
        &self.name
    }

    fn ask(
        &self,
        now: Instant,
        dimension: &Dimension,
        pos: ChunkPos,
    ) -> Result<ChunkColumn, Failure> {
        let (id, admission, wake) = self.hub.submit(now, &self.name, |id| v1::GenerateChunk {
            request: id,
            generator: self.name.clone(),
            world: dimension.key.to_string(),
            seed: self.seed,
            dimension: wire_dimension(GenerationDimension::of(dimension)) as i32,
            min_y: dimension.height.min_y,
            height: dimension.height.height,
            x: pos.x,
            z: pos.z,
        })?;
        let wake = match wake.recv_timeout(self.deadline) {
            Ok(wake) => wake,
            Err(RecvTimeoutError::Timeout) => {
                self.hub.forget(id);
                let newly = self.hub.missed(&self.name, now, admission);
                return Err(Failure::Deadline(self.deadline, newly));
            }
            Err(RecvTimeoutError::Disconnected) => {
                self.hub.released(&self.name, admission);
                return Err(Failure::Gone);
            }
        };
        match wake {
            Wake::Gone => {
                self.hub.released(&self.name, admission);
                Err(Failure::Gone)
            }
            Wake::Reply(reply) => {
                self.hub.answered(&self.name);
                match reply {
                    Outcome::Failed(reason) => Err(Failure::Reported(reason)),
                    Outcome::Chunk(chunk) => Ok(build_column(dimension, pos, &chunk)?),
                }
            }
        }
    }
}

fn wire_dimension(dimension: GenerationDimension) -> v1::WorldDimension {
    match dimension {
        GenerationDimension::Overworld => v1::WorldDimension::Overworld,
        GenerationDimension::Nether => v1::WorldDimension::Nether,
        GenerationDimension::End => v1::WorldDimension::End,
    }
}

impl ChunkGenerator for PluginGenerator {
    fn generate(&self, dimension: &Dimension, pos: ChunkPos) -> ChunkColumn {
        self.generate_at(Instant::now(), dimension, pos)
    }

    fn spawn_point(&self, dimension: &Dimension) -> Vec3 {
        self.hub.spawn_of(&self.name).unwrap_or_else(|| {
            Vec3::new(SPAWN_COLUMN, f64::from(dimension.sea_level), SPAWN_COLUMN)
        })
    }
}

impl PluginGenerator {
    pub(crate) fn generate_at(
        &self,
        now: Instant,
        dimension: &Dimension,
        pos: ChunkPos,
    ) -> ChunkColumn {
        match self.ask(now, dimension, pos) {
            Ok(column) => {
                self.unregistered_reported.store(false, Ordering::Relaxed);
                column
            }
            Err(error) => {
                let repeated = match &error {
                    Failure::NotRegistered(_) => {
                        self.unregistered_reported.swap(true, Ordering::Relaxed)
                    }
                    Failure::Broken | Failure::Deadline(_, false) => true,
                    _ => false,
                };
                if repeated {
                    tracing::debug!(generator = %self.name, "chunk served empty: {error}");
                } else {
                    tracing::error!(
                        generator = %self.name,
                        world = %dimension.key,
                        chunk_x = pos.x,
                        chunk_z = pos.z,
                        "chunk served empty and never saved, it is asked again on its next load: {error}"
                    );
                }
                failed_column(dimension, pos)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Barrier;
    use std::time::Instant;

    use rspigot_core::plugins::BlockState;
    use rspigot_core::plugins::generation::{
        GeneratedBiomes, GeneratedBlocks, GeneratedSection, is_failed_column,
    };

    use super::*;

    const PLUGIN: &str = "islands-plugin";
    const SHORT: Duration = Duration::from_millis(80);
    const LONG: Duration = Duration::from_secs(30);

    fn chunk_of(block: &str, sections: usize) -> GeneratedChunk {
        GeneratedChunk {
            sections: (0..sections)
                .map(|_| GeneratedSection {
                    blocks: GeneratedBlocks {
                        palette: vec![BlockState {
                            kind: block.to_owned(),
                            properties: Vec::new(),
                        }],
                        indices: Vec::new(),
                    },
                    biomes: GeneratedBiomes {
                        palette: vec!["minecraft:plains".to_owned()],
                        indices: Vec::new(),
                    },
                })
                .collect(),
        }
    }

    fn registered(
        hub: &GeneratorHub,
        connection: u64,
        spawn: Option<Vec3>,
    ) -> mpsc::Receiver<v1::GenerateChunk> {
        let (requests, received) = mpsc::channel(8);
        hub.register(PLUGIN, connection, "islands", spawn, &requests)
            .expect("registered");
        std::mem::forget(requests);
        received
    }

    fn answering(
        hub: &GeneratorHub,
        connection: u64,
        mut received: mpsc::Receiver<v1::GenerateChunk>,
        reply: impl Fn(&v1::GenerateChunk) -> Outcome + Send + 'static,
    ) -> std::thread::JoinHandle<()> {
        let hub = hub.clone();
        std::thread::spawn(move || {
            while let Some(request) = received.blocking_recv() {
                hub.deliver(connection, request.request, reply(&request));
            }
        })
    }

    fn overworld() -> Dimension {
        Dimension::overworld()
    }

    #[test]
    fn a_chunk_is_requested_with_its_world_info_and_built_from_the_reply() {
        let hub = GeneratorHub::default();
        let received = registered(&hub, 1, None);
        let seen = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&seen);
        let _plugin = answering(&hub, 1, received, move |request| {
            log.lock().unwrap().push(request.clone());
            Outcome::Chunk(chunk_of("minecraft:stone", 24))
        });
        let mut dimension = overworld();
        dimension.key = rspigot_domain::Identifier::parse("rspigot:arena").unwrap();
        let column = hub
            .generator("islands", 77)
            .generate(&dimension, ChunkPos::new(-3, 5));
        assert!(!is_failed_column(&column));
        assert_eq!(column.pos(), ChunkPos::new(-3, 5));
        let seen = seen.lock().unwrap();
        assert_eq!(seen.len(), 1);
        let request = &seen[0];
        assert_eq!(request.generator, "islands");
        assert_eq!(request.world, "rspigot:arena");
        assert_eq!(request.seed, 77);
        assert_eq!(request.dimension, v1::WorldDimension::Overworld as i32);
        assert_eq!((request.min_y, request.height), (-64, 384));
        assert_eq!((request.x, request.z), (-3, 5));
        assert_eq!(hub.pending_count(), 0);
    }

    #[test]
    fn an_unregistered_generator_serves_a_failed_chunk_without_waiting() {
        let hub = GeneratorHub::default();
        let started = Instant::now();
        let column = hub
            .generator("nobody", 1)
            .with_deadline(LONG)
            .generate(&overworld(), ChunkPos::new(0, 0));
        assert!(is_failed_column(&column));
        assert!(started.elapsed() < Duration::from_secs(5));
    }

    #[test]
    fn a_plugin_that_never_answers_costs_one_deadline_and_leaves_nothing_pending() {
        let hub = GeneratorHub::default();
        let _received = registered(&hub, 1, None);
        let started = Instant::now();
        let column = hub
            .generator("islands", 1)
            .with_deadline(SHORT)
            .generate(&overworld(), ChunkPos::new(0, 0));
        assert!(is_failed_column(&column));
        assert!(started.elapsed() >= SHORT);
        assert_eq!(hub.pending_count(), 0);
    }

    #[test]
    fn a_late_reply_after_the_deadline_is_dropped() {
        let hub = GeneratorHub::default();
        let mut received = registered(&hub, 1, None);
        let column = hub
            .generator("islands", 1)
            .with_deadline(SHORT)
            .generate(&overworld(), ChunkPos::new(0, 0));
        assert!(is_failed_column(&column));
        let request = received.try_recv().expect("the request was sent");
        assert!(!hub.deliver(
            1,
            request.request,
            Outcome::Chunk(chunk_of("minecraft:air", 24))
        ));
    }

    #[test]
    fn a_plugin_that_disconnects_mid_request_fails_the_chunk_at_once() {
        let hub = GeneratorHub::default();
        let mut received = registered(&hub, 1, None);
        let leaving = hub.clone();
        let plugin = std::thread::spawn(move || {
            received.blocking_recv().expect("a request");
            leaving.retire(1);
        });
        let started = Instant::now();
        let column = hub
            .generator("islands", 1)
            .with_deadline(LONG)
            .generate(&overworld(), ChunkPos::new(0, 0));
        plugin.join().unwrap();
        assert!(is_failed_column(&column));
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(!hub.provides("islands"));
        assert_eq!(hub.pending_count(), 0);
    }

    #[test]
    fn a_reply_the_plugin_reports_as_failed_or_malformed_serves_a_failed_chunk() {
        let hub = GeneratorHub::default();
        let received = registered(&hub, 1, None);
        let calls = Arc::new(Mutex::new(0usize));
        let counter = Arc::clone(&calls);
        let _plugin = answering(&hub, 1, received, move |_| {
            let mut calls = counter.lock().unwrap();
            *calls += 1;
            match *calls {
                1 => Outcome::Failed("boom".to_owned()),
                2 => Outcome::Chunk(chunk_of("minecraft:stone", 23)),
                3 => Outcome::Chunk(chunk_of("minecraft:not_a_block", 24)),
                _ => Outcome::Chunk(chunk_of("minecraft:stone", 24)),
            }
        });
        let generator = hub.generator("islands", 1).with_deadline(LONG);
        for _ in 0..3 {
            assert!(is_failed_column(
                &generator.generate(&overworld(), ChunkPos::new(0, 0))
            ));
        }
        assert!(!is_failed_column(
            &generator.generate(&overworld(), ChunkPos::new(0, 0))
        ));
    }

    #[test]
    fn a_reply_from_another_connection_does_not_answer_the_request() {
        let hub = GeneratorHub::default();
        let mut received = registered(&hub, 1, None);
        let intruder = hub.clone();
        let plugin = std::thread::spawn(move || {
            let request = received.blocking_recv().expect("a request");
            assert!(!intruder.deliver(
                2,
                request.request,
                Outcome::Chunk(chunk_of("minecraft:stone", 24))
            ));
            assert!(intruder.deliver(
                1,
                request.request,
                Outcome::Chunk(chunk_of("minecraft:stone", 24))
            ));
        });
        let column = hub
            .generator("islands", 1)
            .with_deadline(LONG)
            .generate(&overworld(), ChunkPos::new(0, 0));
        plugin.join().unwrap();
        assert!(!is_failed_column(&column));
    }

    #[test]
    fn two_requests_are_in_flight_at_the_same_time() {
        let hub = GeneratorHub::default();
        let received = registered(&hub, 1, None);
        let meeting = Arc::new(Barrier::new(2));
        let at = Arc::clone(&meeting);
        let replies = hub.clone();
        let mut received = received;
        let _plugin = std::thread::spawn(move || {
            let mut workers = Vec::new();
            while let Some(request) = received.blocking_recv() {
                let (meeting, replies) = (Arc::clone(&at), replies.clone());
                workers.push(std::thread::spawn(move || {
                    meeting.wait();
                    replies.deliver(
                        1,
                        request.request,
                        Outcome::Chunk(chunk_of("minecraft:stone", 24)),
                    );
                }));
            }
        });
        let generator = Arc::new(hub.generator("islands", 1).with_deadline(LONG));
        let askers: Vec<_> = (0..2)
            .map(|x| {
                let generator = Arc::clone(&generator);
                std::thread::spawn(move || generator.generate(&overworld(), ChunkPos::new(x, 0)))
            })
            .collect();
        for asker in askers {
            assert!(!is_failed_column(&asker.join().unwrap()));
        }
    }

    #[test]
    fn a_second_plugin_cannot_take_a_name_but_the_same_plugin_replaces_itself() {
        let hub = GeneratorHub::default();
        let (first, _kept) = mpsc::channel(1);
        let (second, _other) = mpsc::channel(1);
        hub.register("one", 1, "islands", None, &first).unwrap();
        assert_eq!(
            hub.register("two", 2, "islands", None, &second),
            Err(Refusal::Taken {
                name: "islands".to_owned(),
                plugin: "one".to_owned()
            })
        );
        hub.register("one", 3, "islands", None, &second).unwrap();
        hub.retire(1);
        assert!(hub.provides("islands"));
        hub.retire(3);
        assert!(!hub.provides("islands"));
        assert_eq!(
            hub.register("one", 4, "Bad Name", None, &first),
            Err(Refusal::Name("Bad Name".to_owned()))
        );
    }

    #[test]
    fn a_name_held_by_a_dead_connection_can_be_taken() {
        let hub = GeneratorHub::default();
        let (first, closing) = mpsc::channel(1);
        let (second, _alive) = mpsc::channel(1);
        hub.register("one", 1, "islands", None, &first).unwrap();
        drop(closing);
        assert!(!hub.provides("islands"));
        hub.register("two", 2, "islands", None, &second).unwrap();
        assert!(hub.provides("islands"));
    }

    #[test]
    fn the_spawn_is_the_fixed_one_when_given_and_a_column_at_sea_level_otherwise() {
        let hub = GeneratorHub::default();
        let fixed = Vec3::new(10.5, 90.0, -3.5);
        let _received = registered(&hub, 1, Some(fixed));
        assert_eq!(hub.generator("islands", 1).spawn_point(&overworld()), fixed);
        let other = GeneratorHub::default();
        let _received = registered(&other, 1, None);
        let dimension = overworld();
        assert_eq!(
            other.generator("islands", 1).spawn_point(&dimension),
            Vec3::new(0.5, f64::from(dimension.sea_level), 0.5)
        );
        assert_eq!(
            GeneratorHub::default()
                .generator("islands", 1)
                .spawn_point(&dimension),
            Vec3::new(0.5, f64::from(dimension.sea_level), 0.5)
        );
    }

    fn at(base: Instant, seconds: u64) -> Instant {
        base + Duration::from_secs(seconds)
    }

    fn broken_generator(
        hub: &GeneratorHub,
        base: Instant,
    ) -> (mpsc::Receiver<v1::GenerateChunk>, PluginGenerator) {
        let mut received = registered(hub, 1, None);
        let missing = hub.generator("islands", 1).with_deadline(SHORT);
        assert!(is_failed_column(&missing.generate_at(
            base,
            &overworld(),
            ChunkPos::new(0, 0)
        )));
        received.try_recv().expect("the missed request was sent");
        (received, hub.generator("islands", 1).with_deadline(LONG))
    }

    #[test]
    fn after_a_deadline_miss_the_next_requests_fail_at_once_without_reaching_the_plugin() {
        let hub = GeneratorHub::default();
        let base = Instant::now();
        let (mut received, generator) = broken_generator(&hub, base);
        let started = Instant::now();
        for second in 1..60 {
            let column = generator.generate_at(
                at(base, second % 29),
                &overworld(),
                ChunkPos::new(second as i32, 0),
            );
            assert!(is_failed_column(&column));
        }
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(received.try_recv().is_err());
        assert_eq!(hub.pending_count(), 0);
    }

    #[test]
    fn after_the_cool_down_one_probe_is_in_flight_and_the_others_still_fail_at_once() {
        let hub = GeneratorHub::default();
        let base = Instant::now();
        let (mut received, generator) = broken_generator(&hub, base);
        let generator = Arc::new(generator);
        let probing = Arc::clone(&generator);
        let probe = std::thread::spawn(move || {
            probing.generate_at(at(base, 30), &overworld(), ChunkPos::new(0, 0))
        });
        let request = received
            .blocking_recv()
            .expect("the probe reaches the plugin");
        let started = Instant::now();
        for x in 1..20 {
            assert!(is_failed_column(&generator.generate_at(
                at(base, 31),
                &overworld(),
                ChunkPos::new(x, 0)
            )));
        }
        assert!(started.elapsed() < Duration::from_secs(5));
        assert!(received.try_recv().is_err());
        assert!(hub.deliver(
            1,
            request.request,
            Outcome::Chunk(chunk_of("minecraft:stone", 24))
        ));
        assert!(!is_failed_column(&probe.join().unwrap()));
    }

    #[test]
    fn a_reply_to_the_probe_restores_normal_service() {
        let hub = GeneratorHub::default();
        let base = Instant::now();
        let (mut received, generator) = broken_generator(&hub, base);
        let generator = Arc::new(generator);
        let probing = Arc::clone(&generator);
        let probe = std::thread::spawn(move || {
            probing.generate_at(at(base, 30), &overworld(), ChunkPos::new(0, 0))
        });
        let request = received.blocking_recv().unwrap();
        hub.deliver(
            1,
            request.request,
            Outcome::Chunk(chunk_of("minecraft:stone", 24)),
        );
        assert!(!is_failed_column(&probe.join().unwrap()));
        let first = Arc::clone(&generator);
        let second = Arc::clone(&generator);
        let askers: Vec<_> = [first, second]
            .into_iter()
            .enumerate()
            .map(|(x, generator)| {
                std::thread::spawn(move || {
                    generator.generate_at(at(base, 31), &overworld(), ChunkPos::new(x as i32, 1))
                })
            })
            .collect();
        for _ in 0..2 {
            let request = received.blocking_recv().expect("both are let through");
            hub.deliver(
                1,
                request.request,
                Outcome::Chunk(chunk_of("minecraft:stone", 24)),
            );
        }
        for asker in askers {
            assert!(!is_failed_column(&asker.join().unwrap()));
        }
    }

    #[test]
    fn a_probe_that_misses_the_deadline_breaks_the_generator_for_another_cool_down() {
        let hub = GeneratorHub::default();
        let base = Instant::now();
        let (mut received, generator) = broken_generator(&hub, base);
        let probing = hub.generator("islands", 1).with_deadline(SHORT);
        assert!(is_failed_column(&probing.generate_at(
            at(base, 30),
            &overworld(),
            ChunkPos::new(0, 0)
        )));
        received.try_recv().expect("the probe was sent");
        assert!(is_failed_column(&generator.generate_at(
            at(base, 59),
            &overworld(),
            ChunkPos::new(1, 0)
        )));
        assert!(received.try_recv().is_err());
        let again = Arc::new(generator);
        let asking = Arc::clone(&again);
        let probe = std::thread::spawn(move || {
            asking.generate_at(at(base, 60), &overworld(), ChunkPos::new(2, 0))
        });
        let request = received
            .blocking_recv()
            .expect("a new probe after the cool-down");
        hub.deliver(1, request.request, Outcome::Failed("no".to_owned()));
        assert!(is_failed_column(&probe.join().unwrap()));
        let healthy = at(base, 61);
        let asking = Arc::clone(&again);
        let next = std::thread::spawn(move || {
            asking.generate_at(healthy, &overworld(), ChunkPos::new(3, 0))
        });
        let request = received
            .blocking_recv()
            .expect("any reply restores service");
        hub.deliver(
            1,
            request.request,
            Outcome::Chunk(chunk_of("minecraft:stone", 24)),
        );
        assert!(!is_failed_column(&next.join().unwrap()));
    }

    #[test]
    fn a_plugin_that_registers_again_is_healthy_at_once() {
        let hub = GeneratorHub::default();
        let base = Instant::now();
        let (_old, generator) = broken_generator(&hub, base);
        assert!(is_failed_column(&generator.generate_at(
            at(base, 1),
            &overworld(),
            ChunkPos::new(0, 0)
        )));
        let fresh = registered(&hub, 2, None);
        let _plugin = answering(&hub, 2, fresh, |_| {
            Outcome::Chunk(chunk_of("minecraft:stone", 24))
        });
        assert!(!is_failed_column(&generator.generate_at(
            at(base, 2),
            &overworld(),
            ChunkPos::new(0, 0)
        )));
    }
}
