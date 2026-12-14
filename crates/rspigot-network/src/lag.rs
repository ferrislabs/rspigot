use std::collections::VecDeque;
use std::time::{Duration, Instant};

use parking_lot::Mutex;

#[derive(Default)]
pub(crate) struct QueueLag {
    queued_at: Mutex<VecDeque<Instant>>,
}

impl QueueLag {
    pub(crate) fn enqueue(&self, now: Instant, send: impl FnOnce() -> bool) -> bool {
        let mut queued_at = self.queued_at.lock();
        let sent = send();
        if sent {
            queued_at.push_back(now);
        }
        sent
    }

    pub(crate) fn dequeue(&self, now: Instant, limit: Duration) -> bool {
        self.queued_at
            .lock()
            .pop_front()
            .is_some_and(|queued| now.saturating_duration_since(queued) > limit)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMIT: Duration = Duration::from_secs(30);
    const BURST: u32 = 100_000;

    #[test]
    fn a_stalled_writer_sees_the_oldest_message_exceed_the_limit() {
        let lag = QueueLag::default();
        let t0 = Instant::now();
        for second in 0..40 {
            assert!(lag.enqueue(t0 + Duration::from_secs(second), || true));
        }
        assert!(!lag.dequeue(t0 + Duration::from_secs(30), LIMIT));
        assert!(lag.dequeue(t0 + Duration::from_secs(62), LIMIT));
    }

    #[test]
    fn a_message_exactly_at_the_limit_is_not_late() {
        let lag = QueueLag::default();
        let t0 = Instant::now();
        lag.enqueue(t0, || true);
        assert!(!lag.dequeue(t0 + LIMIT, LIMIT));
    }

    #[test]
    fn a_large_burst_drained_promptly_is_never_late() {
        let lag = QueueLag::default();
        let t0 = Instant::now();
        for _ in 0..BURST {
            lag.enqueue(t0, || true);
        }
        let drained = t0 + Duration::from_millis(500);
        assert!((0..BURST).all(|_| !lag.dequeue(drained, LIMIT)));
    }

    #[test]
    fn a_failed_send_leaves_no_stamp_behind() {
        let lag = QueueLag::default();
        let t0 = Instant::now();
        assert!(!lag.enqueue(t0, || false));
        lag.enqueue(t0 + Duration::from_secs(100), || true);
        assert!(!lag.dequeue(t0 + Duration::from_secs(100), LIMIT));
    }

    #[test]
    fn an_empty_queue_is_never_late() {
        let lag = QueueLag::default();
        assert!(!lag.dequeue(Instant::now(), LIMIT));
    }
}
