use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use bytes::Bytes;
use rspigot_core::events::ClientEvent;
use rspigot_domain::{ChunkPos, Identifier};
use rspigot_protocol::Protocol;

pub type ChunkKey = (Identifier, ChunkPos, Protocol);

type FrameKey = (usize, Protocol);

const FRAME_OVERHEAD: u64 = 64;
const SWEEP_INTERVAL: Duration = Duration::from_secs(1);

struct Entry {
    revision: u64,
    frame: Bytes,
    last_used: Instant,
}

impl Entry {
    fn weight(&self) -> u64 {
        self.frame.len() as u64 + FRAME_OVERHEAD
    }
}

enum Outcome {
    Pending,
    Ready(Bytes),
    Failed,
}

struct Slot {
    revision: u64,
    outcome: Mutex<Outcome>,
    done: Condvar,
}

impl Slot {
    fn publish(&self, outcome: Outcome) {
        *self.outcome.lock().unwrap_or_else(PoisonError::into_inner) = outcome;
        self.done.notify_all();
    }

    fn wait(&self) -> Option<Bytes> {
        let mut outcome = self.outcome.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            match &*outcome {
                Outcome::Pending => {
                    outcome = self
                        .done
                        .wait(outcome)
                        .unwrap_or_else(PoisonError::into_inner);
                }
                Outcome::Ready(frame) => return Some(frame.clone()),
                Outcome::Failed => return None,
            }
        }
    }
}

struct State {
    entries: HashMap<ChunkKey, Entry>,
    inflight: HashMap<ChunkKey, Arc<Slot>>,
    bytes: u64,
    last_sweep: Option<Instant>,
}

impl State {
    fn sweep(&mut self, now: Instant, idle: Duration) {
        let due = self
            .last_sweep
            .is_none_or(|last| now.saturating_duration_since(last) >= SWEEP_INTERVAL);
        if !due {
            return;
        }
        self.last_sweep = Some(now);
        let mut freed = 0;
        self.entries.retain(|_, entry| {
            let keep = now.saturating_duration_since(entry.last_used) < idle;
            if !keep {
                freed += entry.weight();
            }
            keep
        });
        self.bytes -= freed;
    }

    fn evict_oldest(&mut self) -> bool {
        let victim = self
            .entries
            .iter()
            .min_by_key(|(_, entry)| entry.last_used)
            .map(|(key, _)| key.clone());
        match victim.and_then(|key| self.entries.remove(&key)) {
            Some(entry) => {
                self.bytes -= entry.weight();
                true
            }
            None => false,
        }
    }

    fn insert(&mut self, key: ChunkKey, entry: Entry, max_bytes: u64) {
        if let Some(stale) = self.entries.remove(&key) {
            self.bytes -= stale.weight();
        }
        let incoming = entry.weight();
        if incoming > max_bytes {
            return;
        }
        while self.bytes + incoming > max_bytes && self.evict_oldest() {}
        self.bytes += incoming;
        self.entries.insert(key, entry);
    }
}

pub struct ChunkPacketCache {
    state: Mutex<State>,
    max_bytes: u64,
    idle: Duration,
}

impl ChunkPacketCache {
    pub fn new(max_bytes: u64, idle: Duration) -> Self {
        Self {
            state: Mutex::new(State {
                entries: HashMap::new(),
                inflight: HashMap::new(),
                bytes: 0,
                last_sweep: None,
            }),
            max_bytes,
            idle,
        }
    }

    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get_or_build<E>(
        &self,
        key: ChunkKey,
        revision: u64,
        now: Instant,
        build: impl FnOnce() -> Result<Bytes, E>,
    ) -> Result<Bytes, E> {
        let slot = loop {
            let waiting = {
                let mut state = self.lock();
                let hit = match state.entries.get_mut(&key) {
                    Some(entry) if entry.revision == revision => {
                        entry.last_used = now;
                        Some(entry.frame.clone())
                    }
                    _ => None,
                };
                state.sweep(now, self.idle);
                if let Some(frame) = hit {
                    return Ok(frame);
                }
                match state.inflight.get(&key) {
                    Some(slot) if slot.revision == revision => Arc::clone(slot),
                    Some(_) => break None,
                    None => {
                        let slot = Arc::new(Slot {
                            revision,
                            outcome: Mutex::new(Outcome::Pending),
                            done: Condvar::new(),
                        });
                        state.inflight.insert(key.clone(), Arc::clone(&slot));
                        break Some(slot);
                    }
                }
            };
            if let Some(frame) = waiting.wait() {
                return Ok(frame);
            }
        };
        let Some(slot) = slot else {
            let frame = build()?;
            let entry = Entry {
                revision,
                frame: frame.clone(),
                last_used: now,
            };
            self.lock().insert(key, entry, self.max_bytes);
            return Ok(frame);
        };
        let mut guard = BuildGuard {
            cache: self,
            key: Some(key),
            slot,
        };
        let frame = build()?;
        guard.finish(frame.clone(), now);
        Ok(frame)
    }

    pub fn len(&self) -> usize {
        self.lock().entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lock().entries.is_empty()
    }

    pub fn bytes(&self) -> u64 {
        self.lock().bytes
    }
}

struct BuildGuard<'a> {
    cache: &'a ChunkPacketCache,
    key: Option<ChunkKey>,
    slot: Arc<Slot>,
}

impl BuildGuard<'_> {
    fn finish(&mut self, frame: Bytes, now: Instant) {
        let Some(key) = self.key.take() else {
            return;
        };
        let entry = Entry {
            revision: self.slot.revision,
            frame: frame.clone(),
            last_used: now,
        };
        {
            let mut state = self.cache.lock();
            state.insert(key.clone(), entry, self.cache.max_bytes);
            state.inflight.remove(&key);
        }
        self.slot.publish(Outcome::Ready(frame));
    }
}

impl Drop for BuildGuard<'_> {
    fn drop(&mut self) {
        if let Some(key) = self.key.take() {
            self.cache.lock().inflight.remove(&key);
            self.slot.publish(Outcome::Failed);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::time::{Duration, Instant};

    use super::*;

    const IDLE: Duration = Duration::from_secs(10);

    fn key(x: i32) -> ChunkKey {
        (
            Identifier::minecraft("overworld"),
            ChunkPos::new(x, 0),
            Protocol::V26_3,
        )
    }

    fn frame(len: usize) -> Bytes {
        Bytes::from(vec![7u8; len])
    }

    fn fetch(
        cache: &ChunkPacketCache,
        x: i32,
        revision: u64,
        now: Instant,
        len: usize,
    ) -> (Bytes, bool) {
        let built = Cell::new(false);
        let result: Result<Bytes, ()> = cache.get_or_build(key(x), revision, now, || {
            built.set(true);
            Ok(frame(len))
        });
        (result.unwrap(), built.get())
    }

    #[test]
    fn builds_once_per_revision() {
        let cache = ChunkPacketCache::new(1 << 20, IDLE);
        let now = Instant::now();
        let builds = Cell::new(0);
        for _ in 0..3 {
            let frame: Result<Bytes, ()> = cache.get_or_build(key(1), 3, now, || {
                builds.set(builds.get() + 1);
                Ok(Bytes::from_static(b"frame"))
            });
            assert_eq!(frame.as_deref(), Ok(&b"frame"[..]));
        }
        assert_eq!(builds.get(), 1);
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn new_revision_replaces_old_frame() {
        let cache = ChunkPacketCache::new(1 << 20, IDLE);
        let now = Instant::now();
        let builds = Cell::new(0);
        let first: Result<Bytes, ()> = cache.get_or_build(key(1), 3, now, || {
            builds.set(builds.get() + 1);
            Ok(Bytes::from_static(b"frame"))
        });
        assert!(first.is_ok());
        assert_eq!(cache.bytes(), 5 + 64);
        let next: Result<Bytes, ()> = cache.get_or_build(key(1), 4, now, || {
            builds.set(builds.get() + 1);
            Ok(Bytes::from_static(b"frame-two"))
        });
        assert_eq!(next.as_deref(), Ok(&b"frame-two"[..]));
        assert_eq!(builds.get(), 2);
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.bytes(), 9 + 64);
    }

    #[test]
    fn build_error_is_returned_and_nothing_is_cached() {
        let cache = ChunkPacketCache::new(1 << 20, IDLE);
        let result: Result<Bytes, &str> =
            cache.get_or_build(key(1), 1, Instant::now(), || Err("boom"));
        assert_eq!(result, Err("boom"));
        assert!(cache.is_empty());
        assert_eq!(cache.bytes(), 0);
    }

    #[test]
    fn idle_entry_is_evicted_on_a_later_call() {
        let cache = ChunkPacketCache::new(1 << 20, IDLE);
        let t0 = Instant::now();
        fetch(&cache, 1, 1, t0, 10);
        fetch(&cache, 2, 1, t0, 10);
        assert_eq!(cache.len(), 2);
        fetch(&cache, 3, 1, t0 + Duration::from_secs(11), 10);
        assert_eq!(cache.len(), 1);
        assert_eq!(cache.bytes(), 10 + 64);
        let (_, rebuilt) = fetch(&cache, 1, 1, t0 + Duration::from_secs(11), 10);
        assert!(rebuilt);
    }

    #[test]
    fn entry_used_within_idle_survives() {
        let cache = ChunkPacketCache::new(1 << 20, IDLE);
        let t0 = Instant::now();
        fetch(&cache, 1, 1, t0, 10);
        fetch(&cache, 2, 1, t0, 10);
        let (_, rebuilt) = fetch(&cache, 1, 1, t0 + Duration::from_secs(8), 10);
        assert!(!rebuilt);
        fetch(&cache, 3, 1, t0 + Duration::from_secs(12), 10);
        assert_eq!(cache.len(), 2);
        let (_, rebuilt) = fetch(&cache, 1, 1, t0 + Duration::from_secs(12), 10);
        assert!(!rebuilt);
        let (_, rebuilt) = fetch(&cache, 2, 1, t0 + Duration::from_secs(12), 10);
        assert!(rebuilt);
    }

    #[test]
    fn sweeps_at_most_once_per_second() {
        let cache = ChunkPacketCache::new(1 << 20, Duration::from_millis(100));
        let t0 = Instant::now();
        fetch(&cache, 1, 1, t0, 10);
        fetch(&cache, 2, 1, t0 + Duration::from_millis(500), 10);
        assert_eq!(cache.len(), 2);
        fetch(&cache, 3, 1, t0 + Duration::from_millis(1000), 10);
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn least_recently_used_entry_is_evicted_first() {
        let weight = 10 + 64;
        let cache = ChunkPacketCache::new(3 * weight, Duration::from_secs(3600));
        let t0 = Instant::now();
        fetch(&cache, 1, 1, t0, 10);
        fetch(&cache, 2, 1, t0 + Duration::from_secs(1), 10);
        fetch(&cache, 3, 1, t0 + Duration::from_secs(2), 10);
        fetch(&cache, 1, 1, t0 + Duration::from_secs(3), 10);
        assert_eq!(cache.bytes(), 3 * weight);
        fetch(&cache, 4, 1, t0 + Duration::from_secs(4), 10);
        assert_eq!(cache.len(), 3);
        assert_eq!(cache.bytes(), 3 * weight);
        let at = t0 + Duration::from_secs(5);
        assert!(!fetch(&cache, 1, 1, at, 10).1);
        assert!(!fetch(&cache, 3, 1, at, 10).1);
        assert!(!fetch(&cache, 4, 1, at, 10).1);
        assert!(fetch(&cache, 2, 1, at, 10).1);
    }

    #[test]
    fn frame_heavier_than_the_cap_is_returned_but_not_cached() {
        let cache = ChunkPacketCache::new(100, IDLE);
        let t0 = Instant::now();
        let (bytes, built) = fetch(&cache, 1, 1, t0, 100);
        assert!(built);
        assert_eq!(bytes.len(), 100);
        assert!(cache.is_empty());
        assert_eq!(cache.bytes(), 0);
        let (_, built) = fetch(&cache, 1, 1, t0, 100);
        assert!(built);
    }

    #[test]
    fn simultaneous_callers_build_once_and_share_the_bytes() {
        use std::sync::Barrier;
        use std::sync::atomic::{AtomicUsize, Ordering};
        const CALLERS: usize = 8;
        let cache = ChunkPacketCache::new(1 << 20, IDLE);
        let barrier = Barrier::new(CALLERS);
        let builds = AtomicUsize::new(0);
        let now = Instant::now();
        let results: Vec<Bytes> = std::thread::scope(|scope| {
            let handles: Vec<_> = (0..CALLERS)
                .map(|_| {
                    scope.spawn(|| {
                        barrier.wait();
                        let frame: Result<Bytes, ()> = cache.get_or_build(key(1), 1, now, || {
                            builds.fetch_add(1, Ordering::SeqCst);
                            std::thread::yield_now();
                            Ok(frame(32))
                        });
                        frame.unwrap()
                    })
                })
                .collect();
            handles.into_iter().map(|h| h.join().unwrap()).collect()
        });
        assert_eq!(builds.load(Ordering::SeqCst), 1);
        assert!(results.iter().all(|bytes| *bytes == frame(32)));
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn waiters_get_the_result_of_a_build_still_running() {
        use std::sync::Barrier;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let cache = ChunkPacketCache::new(1 << 20, IDLE);
        let started = Barrier::new(2);
        let release = Barrier::new(2);
        let builds = AtomicUsize::new(0);
        let now = Instant::now();
        std::thread::scope(|scope| {
            let builder = scope.spawn(|| {
                let frame: Result<Bytes, ()> = cache.get_or_build(key(1), 1, now, || {
                    builds.fetch_add(1, Ordering::SeqCst);
                    started.wait();
                    release.wait();
                    Ok(frame(8))
                });
                frame.unwrap()
            });
            started.wait();
            let waiter = scope.spawn(|| {
                let frame: Result<Bytes, ()> = cache.get_or_build(key(1), 1, now, || {
                    builds.fetch_add(1, Ordering::SeqCst);
                    Ok(frame(99))
                });
                frame.unwrap()
            });
            while Arc::strong_count(cache.lock().inflight.get(&key(1)).unwrap()) < 3 {
                std::thread::yield_now();
            }
            release.wait();
            assert_eq!(builder.join().unwrap(), frame(8));
            assert_eq!(waiter.join().unwrap(), frame(8));
        });
        assert_eq!(builds.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn different_keys_build_in_parallel() {
        use std::sync::Barrier;
        let cache = ChunkPacketCache::new(1 << 20, IDLE);
        let overlap = Barrier::new(2);
        let now = Instant::now();
        std::thread::scope(|scope| {
            for x in [1, 2] {
                let cache = &cache;
                let overlap = &overlap;
                scope.spawn(move || {
                    let frame: Result<Bytes, ()> = cache.get_or_build(key(x), 1, now, || {
                        overlap.wait();
                        Ok(frame(4))
                    });
                    frame.unwrap();
                });
            }
        });
        assert_eq!(cache.len(), 2);
    }

    #[test]
    fn panicking_build_leaves_the_key_usable() {
        let cache = ChunkPacketCache::new(1 << 20, IDLE);
        let now = Instant::now();
        let panicked = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _: Result<Bytes, ()> = cache.get_or_build(key(1), 1, now, || panic!("boom"));
        }));
        assert!(panicked.is_err());
        assert!(cache.is_empty());
        let (bytes, built) = fetch(&cache, 1, 1, now, 6);
        assert!(built);
        assert_eq!(bytes, frame(6));
    }

    #[test]
    fn failed_build_frees_the_slot_for_the_next_caller() {
        let cache = ChunkPacketCache::new(1 << 20, IDLE);
        let now = Instant::now();
        let failed: Result<Bytes, &str> = cache.get_or_build(key(1), 1, now, || Err("boom"));
        assert!(failed.is_err());
        let (_, built) = fetch(&cache, 1, 1, now, 6);
        assert!(built);
    }

    #[test]
    fn waiter_rebuilds_when_the_builder_panics() {
        use std::sync::Barrier;
        let cache = ChunkPacketCache::new(1 << 20, IDLE);
        let started = Barrier::new(2);
        let now = Instant::now();
        std::thread::scope(|scope| {
            let builder = scope.spawn(|| {
                let _: Result<Bytes, ()> = cache.get_or_build(key(1), 1, now, || {
                    started.wait();
                    while Arc::strong_count(cache.lock().inflight.get(&key(1)).unwrap()) < 3 {
                        std::thread::yield_now();
                    }
                    panic!("boom")
                });
            });
            started.wait();
            let waiter = scope.spawn(|| fetch(&cache, 1, 1, now, 5));
            assert!(builder.join().is_err());
            let (bytes, built) = waiter.join().unwrap();
            assert!(built);
            assert_eq!(bytes, frame(5));
        });
    }

    #[test]
    fn oversized_new_revision_drops_the_stale_frame() {
        let cache = ChunkPacketCache::new(100, IDLE);
        let t0 = Instant::now();
        fetch(&cache, 1, 1, t0, 10);
        assert_eq!(cache.len(), 1);
        let (bytes, _) = fetch(&cache, 1, 2, t0, 100);
        assert_eq!(bytes.len(), 100);
        assert!(cache.is_empty());
        assert_eq!(cache.bytes(), 0);
    }
}

struct SharedFrame {
    frame: Bytes,
    keep: Arc<ClientEvent>,
    last_used: Instant,
}

struct SharedState {
    entries: HashMap<FrameKey, SharedFrame>,
    order: VecDeque<FrameKey>,
    bytes: u64,
    last_sweep: Option<Instant>,
}

pub struct SharedFrameCache {
    state: Mutex<SharedState>,
    max_bytes: u64,
    idle: Duration,
}

impl SharedFrameCache {
    pub fn new(max_bytes: u64, idle: Duration) -> Self {
        Self {
            state: Mutex::new(SharedState {
                entries: HashMap::new(),
                order: VecDeque::new(),
                bytes: 0,
                last_sweep: None,
            }),
            max_bytes,
            idle,
        }
    }

    fn lock(&self) -> MutexGuard<'_, SharedState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get_or_build<E>(
        &self,
        event: &Arc<ClientEvent>,
        protocol: Protocol,
        now: Instant,
        build: impl FnOnce() -> Result<Bytes, E>,
    ) -> Result<Bytes, E> {
        let key = (Arc::as_ptr(event) as usize, protocol);
        let hit = {
            let mut state = self.lock();
            let hit = state.entries.get_mut(&key).map(|entry| {
                entry.last_used = now;
                entry.frame.clone()
            });
            state.sweep(now, self.idle);
            hit
        };
        if let Some(frame) = hit {
            return Ok(frame);
        }
        let frame = build()?;
        self.lock().insert(
            key,
            SharedFrame {
                frame: frame.clone(),
                keep: Arc::clone(event),
                last_used: now,
            },
            self.max_bytes,
        );
        Ok(frame)
    }

    pub fn len(&self) -> usize {
        self.lock().entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn bytes(&self) -> u64 {
        self.lock().bytes
    }
}

impl SharedState {
    fn insert(&mut self, key: FrameKey, frame: SharedFrame, max_bytes: u64) {
        let weight = frame.frame.len() as u64 + FRAME_OVERHEAD;
        if let Some(previous) = self.entries.insert(key, frame) {
            self.bytes -= previous.frame.len() as u64 + FRAME_OVERHEAD;
        } else {
            self.order.push_back(key);
        }
        self.bytes += weight;
        while self.bytes > max_bytes {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(removed) = self.entries.remove(&oldest) {
                self.bytes -= removed.frame.len() as u64 + FRAME_OVERHEAD;
                drop(removed.keep);
            }
        }
    }

    fn sweep(&mut self, now: Instant, idle: Duration) {
        if self
            .last_sweep
            .is_some_and(|last| now.duration_since(last) < SWEEP_INTERVAL)
        {
            return;
        }
        self.last_sweep = Some(now);
        let mut kept = VecDeque::with_capacity(self.order.len());
        for key in self.order.drain(..) {
            let expired = self
                .entries
                .get(&key)
                .is_some_and(|entry| now.duration_since(entry.last_used) > idle);
            if expired {
                if let Some(removed) = self.entries.remove(&key) {
                    self.bytes -= removed.frame.len() as u64 + FRAME_OVERHEAD;
                }
            } else if self.entries.contains_key(&key) {
                kept.push_back(key);
            }
        }
        self.order = kept;
    }
}

#[cfg(test)]
mod shared_tests {
    use super::*;

    fn frame(size: usize) -> Bytes {
        Bytes::from(vec![1u8; size])
    }

    #[test]
    fn the_same_event_is_built_once_for_every_session() {
        let cache = SharedFrameCache::new(1024, Duration::from_secs(1));
        let event = Arc::new(ClientEvent::TickingStep(1));
        let now = Instant::now();
        let mut builds = 0;
        for _ in 0..3 {
            let got: Result<Bytes, ()> = cache.get_or_build(&event, Protocol::V26_3, now, || {
                builds += 1;
                Ok(frame(10))
            });
            assert_eq!(got.expect("built").len(), 10);
        }
        assert_eq!(builds, 1);
        assert_eq!(cache.len(), 1);
    }

    #[test]
    fn the_oldest_frames_leave_when_the_cache_is_full() {
        let cache = SharedFrameCache::new(300, Duration::from_secs(60));
        let now = Instant::now();
        let events: Vec<Arc<ClientEvent>> = (0..4)
            .map(|step| Arc::new(ClientEvent::TickingStep(step)))
            .collect();
        for event in &events {
            let _: Result<Bytes, ()> =
                cache.get_or_build(event, Protocol::V26_3, now, || Ok(frame(50)));
        }
        assert!(cache.bytes() <= 300);
        assert_eq!(cache.len(), 2);
        let mut rebuilt = false;
        let _: Result<Bytes, ()> = cache.get_or_build(&events[0], Protocol::V26_3, now, || {
            rebuilt = true;
            Ok(frame(50))
        });
        assert!(rebuilt);
    }

    #[test]
    fn frames_are_cached_per_protocol() {
        let now = Instant::now();
        let mut builds = 0;
        let shared = SharedFrameCache::new(1024, Duration::from_secs(1));
        let event = Arc::new(ClientEvent::TickingStep(1));
        let chunks = ChunkPacketCache::new(1024, Duration::from_secs(1));
        let key = (
            rspigot_domain::Identifier::minecraft("overworld"),
            rspigot_domain::ChunkPos::new(0, 0),
            Protocol::V26_3,
        );
        for _ in 0..2 {
            let _: Result<Bytes, ()> = shared.get_or_build(&event, Protocol::V26_3, now, || {
                builds += 1;
                Ok(frame(10))
            });
        }
        assert_eq!(builds, 1);
        for _ in 0..2 {
            let _: Result<Bytes, ()> = chunks.get_or_build(key.clone(), 1, now, || {
                builds += 1;
                Ok(frame(10))
            });
        }
        assert_eq!(builds, 2);
    }

    #[test]
    fn mv_20_each_protocol_builds_its_own_entry_once() {
        let now = Instant::now();
        let mut builds = Vec::new();
        let shared = SharedFrameCache::new(1024, Duration::from_secs(1));
        let event = Arc::new(ClientEvent::TickingStep(1));
        let chunks = ChunkPacketCache::new(1024, Duration::from_secs(1));
        for protocol in [
            Protocol::V26_3,
            Protocol::V26_4_1,
            Protocol::V26_3,
            Protocol::V26_4_1,
        ] {
            let _: Result<Bytes, ()> = shared.get_or_build(&event, protocol, now, || {
                builds.push(("frame", protocol));
                Ok(frame(10))
            });
            let key = (
                rspigot_domain::Identifier::minecraft("overworld"),
                rspigot_domain::ChunkPos::new(0, 0),
                protocol,
            );
            let _: Result<Bytes, ()> = chunks.get_or_build(key, 1, now, || {
                builds.push(("chunk", protocol));
                Ok(frame(10))
            });
        }
        assert_eq!(
            builds,
            [
                ("frame", Protocol::V26_3),
                ("chunk", Protocol::V26_3),
                ("frame", Protocol::V26_4_1),
                ("chunk", Protocol::V26_4_1),
            ]
        );
    }

    #[test]
    fn idle_frames_are_swept() {
        let cache = SharedFrameCache::new(1 << 20, Duration::from_millis(10));
        let start = Instant::now();
        let event = Arc::new(ClientEvent::TickingStep(1));
        let _: Result<Bytes, ()> =
            cache.get_or_build(&event, Protocol::V26_3, start, || Ok(frame(8)));
        let later = start + SWEEP_INTERVAL + Duration::from_millis(50);
        let other = Arc::new(ClientEvent::TickingStep(2));
        let _: Result<Bytes, ()> =
            cache.get_or_build(&other, Protocol::V26_3, later, || Ok(frame(8)));
        assert_eq!(cache.len(), 1);
    }
}
