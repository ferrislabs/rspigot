use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

const PURGE_AT: usize = 4096;

#[derive(Debug, Default)]
pub struct LoginLimiter {
    last: HashMap<IpAddr, Window>,
}

#[derive(Debug, Clone, Copy)]
struct Window {
    start: Instant,
    count: u32,
}

impl LoginLimiter {
    pub fn allow(&mut self, ip: IpAddr, now: Instant, window: Duration) -> bool {
        self.allow_within(ip, now, window, 1)
    }

    pub fn allow_within(&mut self, ip: IpAddr, now: Instant, window: Duration, limit: u32) -> bool {
        if window.is_zero() {
            return true;
        }
        if let Some(current) = self.last.get_mut(&ip)
            && now.saturating_duration_since(current.start) < window
        {
            if current.count >= limit.max(1) {
                return false;
            }
            current.count += 1;
            return true;
        }
        if self.last.len() >= PURGE_AT {
            self.last
                .retain(|_, entry| now.saturating_duration_since(entry.start) < window);
        }
        self.last.insert(
            ip,
            Window {
                start: now,
                count: 1,
            },
        );
        true
    }

    pub fn release(&mut self, ip: IpAddr, now: Instant, window: Duration) {
        if let Some(entry) = self.last.get_mut(&ip)
            && now.saturating_duration_since(entry.start) < window
        {
            entry.count = entry.count.saturating_sub(1);
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.last.len()
    }
}

#[derive(Debug, Default)]
pub struct ConnectionCounter {
    open: Mutex<HashMap<IpAddr, u32>>,
}

#[derive(Debug)]
pub struct ConnectionGuard {
    counter: Arc<ConnectionCounter>,
    ip: IpAddr,
}

impl ConnectionCounter {
    pub fn acquire(self: &Arc<Self>, ip: IpAddr, max: u32) -> Option<ConnectionGuard> {
        let mut open = self.open.lock().unwrap_or_else(PoisonError::into_inner);
        let count = open.entry(ip).or_insert(0);
        if max > 0 && *count >= max {
            return None;
        }
        *count += 1;
        Some(ConnectionGuard {
            counter: Arc::clone(self),
            ip,
        })
    }

    pub fn open_from(&self, ip: IpAddr) -> u32 {
        self.open
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&ip)
            .copied()
            .unwrap_or(0)
    }
}

impl Drop for ConnectionGuard {
    fn drop(&mut self) {
        let mut open = self
            .counter
            .open
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if let Some(count) = open.get_mut(&self.ip) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                open.remove(&self.ip);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::net::{IpAddr, Ipv4Addr};
    use std::time::{Duration, Instant};

    use super::*;

    const IP: IpAddr = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 7));

    #[test]
    fn a_refused_attempt_does_not_shift_the_window() {
        let mut limiter = LoginLimiter::default();
        let window = Duration::from_secs(3);
        let start = Instant::now();
        assert!(limiter.allow(IP, start, window));
        assert!(!limiter.allow(IP, start + Duration::from_secs(1), window));
        assert!(limiter.allow(IP, start + Duration::from_secs(3), window));
    }

    #[test]
    fn a_zero_window_always_allows() {
        let mut limiter = LoginLimiter::default();
        let now = Instant::now();
        assert!(limiter.allow(IP, now, Duration::ZERO));
        assert!(limiter.allow(IP, now, Duration::ZERO));
    }

    #[test]
    fn the_table_is_purged_when_it_reaches_the_cap() {
        let mut limiter = LoginLimiter::default();
        let window = Duration::from_secs(3);
        let start = Instant::now();
        for n in 0..4096u32 {
            assert!(limiter.allow(IpAddr::V4(Ipv4Addr::from(n)), start, window));
        }
        assert_eq!(limiter.len(), 4096);
        assert!(limiter.allow(IP, start + Duration::from_secs(10), window));
        assert_eq!(limiter.len(), 1);
    }

    #[test]
    fn the_table_keeps_recent_entries_when_purging() {
        let mut limiter = LoginLimiter::default();
        let window = Duration::from_secs(3);
        let start = Instant::now();
        for n in 0..4096u32 {
            limiter.allow(IpAddr::V4(Ipv4Addr::from(n)), start, window);
        }
        assert!(limiter.allow(IP, start + Duration::from_secs(1), window));
        assert_eq!(limiter.len(), 4097);
    }

    #[test]
    fn a_limit_of_three_allows_three_logins_per_window() {
        let mut limiter = LoginLimiter::default();
        let window = Duration::from_secs(4);
        let start = Instant::now();
        for _ in 0..3 {
            assert!(limiter.allow_within(IP, start, window, 3));
        }
        assert!(!limiter.allow_within(IP, start + Duration::from_secs(1), window, 3));
        assert!(limiter.allow_within(IP, start + Duration::from_secs(4), window, 3));
    }

    #[test]
    fn a_released_login_gives_its_slot_back_inside_the_window() {
        let mut limiter = LoginLimiter::default();
        let window = Duration::from_secs(4);
        let start = Instant::now();
        for _ in 0..10 {
            assert!(limiter.allow_within(IP, start, window, 1));
            limiter.release(IP, start, window);
        }
        assert!(limiter.allow_within(IP, start, window, 1));
        assert!(!limiter.allow_within(IP, start, window, 1));
        limiter.release(IP, start + Duration::from_secs(9), window);
        assert!(limiter.allow_within(IP, start + Duration::from_secs(9), window, 1));
    }

    #[test]
    fn the_limit_counts_each_address_apart() {
        let mut limiter = LoginLimiter::default();
        let window = Duration::from_secs(4);
        let start = Instant::now();
        let other = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 8));
        assert!(limiter.allow_within(IP, start, window, 1));
        assert!(!limiter.allow_within(IP, start, window, 1));
        assert!(limiter.allow_within(other, start, window, 1));
    }

    #[test]
    fn concurrent_connections_are_capped_per_address_and_released_on_drop() {
        let counter = Arc::new(ConnectionCounter::default());
        let first = counter.acquire(IP, 2).unwrap();
        let second = counter.acquire(IP, 2).unwrap();
        assert!(counter.acquire(IP, 2).is_none());
        let other = IpAddr::V4(Ipv4Addr::new(203, 0, 113, 8));
        assert!(counter.acquire(other, 2).is_some());
        drop(first);
        assert_eq!(counter.open_from(IP), 1);
        let third = counter.acquire(IP, 2).unwrap();
        drop((second, third));
        assert_eq!(counter.open_from(IP), 0);
    }

    #[test]
    fn a_zero_cap_never_refuses() {
        let counter = Arc::new(ConnectionCounter::default());
        let guards: Vec<_> = (0..100).filter_map(|_| counter.acquire(IP, 0)).collect();
        assert_eq!(guards.len(), 100);
    }
}
