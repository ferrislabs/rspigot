use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use rspigot_core::events::ClientEvent;
use rspigot_core::ports::ClientLink;
use rspigot_domain::text::Component;
use tokio::sync::mpsc::UnboundedSender;

use crate::lag::QueueLag;

#[derive(Debug)]
pub enum Outgoing {
    Event(Box<ClientEvent>),
    Shared(Arc<ClientEvent>),
    Disconnect(Component),
    Pong(i64),
    Packet { id: i32, body: Vec<u8> },
    Close,
}

#[derive(Clone)]
pub struct NetLink {
    sender: UnboundedSender<Outgoing>,
    connected: Arc<AtomicBool>,
    suspended: Arc<AtomicBool>,
    lag: Arc<QueueLag>,
}

impl NetLink {
    pub fn new(sender: UnboundedSender<Outgoing>, connected: Arc<AtomicBool>) -> Self {
        Self {
            sender,
            connected,
            suspended: Arc::new(AtomicBool::new(false)),
            lag: Arc::new(QueueLag::default()),
        }
    }

    pub(crate) fn lag(&self) -> Arc<QueueLag> {
        Arc::clone(&self.lag)
    }

    pub fn suspension(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.suspended)
    }

    pub fn is_suspended(&self) -> bool {
        self.suspended.load(Ordering::Acquire)
    }

    pub fn resume(&self) {
        self.suspended.store(false, Ordering::Release);
    }

    pub fn raw(&self, id: i32, body: Vec<u8>) {
        self.push(Outgoing::Packet { id, body });
    }

    pub fn close(&self) {
        self.push(Outgoing::Close);
    }

    pub fn pong(&self, payload: i64) {
        self.push(Outgoing::Pong(payload));
    }

    fn push(&self, message: Outgoing) -> bool {
        if self
            .lag
            .enqueue(Instant::now(), || self.sender.send(message).is_ok())
        {
            return true;
        }
        self.connected.store(false, Ordering::Release);
        false
    }
}

impl ClientLink for NetLink {
    fn send(&self, event: ClientEvent) {
        if self.suspended.load(Ordering::Acquire) {
            return;
        }
        let reconfigure = matches!(event, ClientEvent::Reconfigure);
        if self.connected.load(Ordering::Acquire)
            && self.push(Outgoing::Event(Box::new(event)))
            && reconfigure
        {
            self.suspended.store(true, Ordering::Release);
        }
    }

    fn send_shared(&self, event: Arc<ClientEvent>) {
        if self.suspended.load(Ordering::Acquire) || !self.connected.load(Ordering::Acquire) {
            return;
        }
        self.push(Outgoing::Shared(event));
    }

    fn disconnect(&self, reason: Component) {
        self.push(Outgoing::Disconnect(reason));
    }

    fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};

    use super::*;

    fn link() -> (NetLink, UnboundedReceiver<Outgoing>) {
        let (sender, receiver) = unbounded_channel();
        (
            NetLink::new(sender, Arc::new(AtomicBool::new(true))),
            receiver,
        )
    }

    #[test]
    fn a_shared_event_is_queued_without_being_copied() {
        let (link, mut receiver) = link();
        let event = Arc::new(ClientEvent::TickingStep(7));
        link.send_shared(Arc::clone(&event));
        assert!(
            matches!(receiver.try_recv(), Ok(Outgoing::Shared(shared)) if Arc::ptr_eq(&shared, &event))
        );
    }

    #[test]
    fn a_burst_of_events_keeps_the_client_connected_and_delivers_them_all() {
        let (link, mut receiver) = link();
        for step in 0..10_000 {
            link.send(ClientEvent::TickingStep(step));
        }
        assert!(link.is_connected());
        let mut delivered = 0;
        while let Ok(Outgoing::Event(event)) = receiver.try_recv() {
            assert_eq!(*event, ClientEvent::TickingStep(delivered));
            delivered += 1;
        }
        assert_eq!(delivered, 10_000);
    }

    #[test]
    fn a_hundred_thousand_queued_messages_drained_at_once_are_never_late() {
        const QUEUED: u32 = 100_000;
        let (link, mut receiver) = link();
        let lag = link.lag();
        for step in 0..QUEUED {
            link.send(ClientEvent::TickingStep(step as i32));
        }
        let drained = Instant::now();
        let mut taken = 0;
        while receiver.try_recv().is_ok() {
            assert!(!lag.dequeue(drained, std::time::Duration::from_secs(30)));
            taken += 1;
        }
        assert_eq!(taken, QUEUED);
        assert!(link.is_connected());
    }

    #[test]
    fn a_writer_that_stalls_past_the_limit_sees_the_first_message_late() {
        let (link, mut receiver) = link();
        let lag = link.lag();
        link.send(ClientEvent::TickingStep(1));
        link.send(ClientEvent::TickingStep(2));
        let stalled = Instant::now() + std::time::Duration::from_secs(31);
        assert!(receiver.try_recv().is_ok());
        assert!(lag.dequeue(stalled, std::time::Duration::from_secs(30)));
    }

    #[test]
    fn a_closed_writer_marks_the_link_disconnected() {
        let (link, receiver) = link();
        drop(receiver);
        link.send(ClientEvent::TickingStep(1));
        assert!(!link.is_connected());
    }

    #[test]
    fn reconfiguring_suspends_the_play_events_until_the_link_resumes() {
        let (link, mut receiver) = link();
        link.send(ClientEvent::Reconfigure);
        assert!(link.is_suspended());
        link.send(ClientEvent::TickingStep(1));
        link.raw(3, vec![]);
        assert!(
            matches!(receiver.try_recv(), Ok(Outgoing::Event(event)) if *event == ClientEvent::Reconfigure)
        );
        assert!(matches!(
            receiver.try_recv(),
            Ok(Outgoing::Packet { id: 3, .. })
        ));
        assert!(receiver.try_recv().is_err());
        link.resume();
        link.send(ClientEvent::TickingStep(2));
        assert!(
            matches!(receiver.try_recv(), Ok(Outgoing::Event(event)) if *event == ClientEvent::TickingStep(2))
        );
    }
}
