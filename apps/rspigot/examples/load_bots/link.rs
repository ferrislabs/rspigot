use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use rspigot_core::events::ClientEvent;
use rspigot_core::ports::ClientLink;
use rspigot_domain::Vec3;
use rspigot_domain::text::Component;

#[derive(Default)]
pub struct Counters {
    pub events: AtomicU64,
    pub shared: AtomicU64,
    pub entity_moves: AtomicU64,
    pub explosions: AtomicU64,
    pub disconnects: AtomicU64,
    pub teleports: AtomicU64,
}

impl Counters {
    pub fn reset(&self) {
        for counter in [
            &self.events,
            &self.shared,
            &self.entity_moves,
            &self.explosions,
            &self.disconnects,
            &self.teleports,
        ] {
            counter.store(0, Ordering::Relaxed);
        }
    }
}

#[derive(Default)]
pub struct Inbox {
    teleport: Mutex<Option<(i32, Vec3)>>,
    batches: AtomicU32,
}

#[derive(Clone, Default)]
pub struct BotLink {
    pub counters: Arc<Counters>,
    inbox: Arc<Inbox>,
}

impl BotLink {
    fn route(&self, event: &ClientEvent) {
        match event {
            ClientEvent::Teleport { id, position, .. } => {
                if let Ok(mut slot) = self.inbox.teleport.lock() {
                    *slot = Some((*id, *position));
                }
                self.counters.teleports.fetch_add(1, Ordering::Relaxed);
            }
            ClientEvent::ChunkBatchFinished { .. } => {
                self.inbox.batches.fetch_add(1, Ordering::Relaxed);
            }
            ClientEvent::EntityMoved { .. } => {
                self.counters.entity_moves.fetch_add(1, Ordering::Relaxed);
            }
            ClientEvent::Explode { .. } => {
                self.counters.explosions.fetch_add(1, Ordering::Relaxed);
            }
            ClientEvent::Disconnect(_) => {
                self.counters.disconnects.fetch_add(1, Ordering::Relaxed);
            }
            _ => {}
        }
    }

    pub fn take_teleport(&self) -> Option<(i32, Vec3)> {
        self.inbox.teleport.lock().ok()?.take()
    }

    pub fn take_batches(&self) -> u32 {
        self.inbox.batches.swap(0, Ordering::Relaxed)
    }
}

impl ClientLink for BotLink {
    fn send(&self, event: ClientEvent) {
        self.counters.events.fetch_add(1, Ordering::Relaxed);
        self.route(&event);
    }

    fn send_shared(&self, event: Arc<ClientEvent>) {
        self.counters.shared.fetch_add(1, Ordering::Relaxed);
        self.route(&event);
    }

    fn disconnect(&self, _: Component) {
        self.counters.disconnects.fetch_add(1, Ordering::Relaxed);
    }

    fn is_connected(&self) -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rspigot_domain::Rotation;

    fn teleport(id: i32, x: f64) -> ClientEvent {
        ClientEvent::Teleport {
            id,
            position: Vec3::new(x, 64.0, 0.0),
            rotation: Rotation::new(0.0, 0.0),
        }
    }

    #[test]
    fn teleport_keeps_the_last_one_and_counts_all() {
        let link = BotLink::default();
        link.send(teleport(1, 1.0));
        link.send_shared(Arc::new(teleport(2, 2.0)));
        assert_eq!(link.counters.teleports.load(Ordering::Relaxed), 2);
        assert_eq!(link.counters.events.load(Ordering::Relaxed), 1);
        assert_eq!(link.counters.shared.load(Ordering::Relaxed), 1);
        let (id, position) = link.take_teleport().expect("pending");
        assert_eq!(id, 2);
        assert_eq!(position.x, 2.0);
        assert!(link.take_teleport().is_none());
    }

    #[test]
    fn chunk_batches_are_counted_then_drained() {
        let link = BotLink::default();
        for _ in 0..3 {
            link.send(ClientEvent::ChunkBatchFinished { count: 9 });
        }
        assert_eq!(link.take_batches(), 3);
        assert_eq!(link.take_batches(), 0);
    }

    #[test]
    fn disconnects_are_counted_from_event_and_call() {
        let link = BotLink::default();
        link.disconnect(Component::text("bye"));
        link.send(ClientEvent::Disconnect(Component::text("bye")));
        assert_eq!(link.counters.disconnects.load(Ordering::Relaxed), 2);
        link.counters.reset();
        assert_eq!(link.counters.disconnects.load(Ordering::Relaxed), 0);
    }

    #[test]
    fn clones_share_state() {
        let link = BotLink::default();
        let other = link.clone();
        other.send(ClientEvent::ChunkBatchFinished { count: 1 });
        assert_eq!(link.take_batches(), 1);
    }
}
