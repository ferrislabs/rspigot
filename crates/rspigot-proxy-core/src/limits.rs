use std::collections::HashMap;
use std::net::IpAddr;
use std::time::{Duration, Instant};

const PURGE_AT: usize = 4096;

#[derive(Debug, Default)]
pub struct LoginLimiter {
    last: HashMap<IpAddr, Instant>,
}

impl LoginLimiter {
    pub fn allow(&mut self, ip: IpAddr, now: Instant, window: Duration) -> bool {
        if window.is_zero() {
            return true;
        }
        if let Some(previous) = self.last.get(&ip)
            && now.saturating_duration_since(*previous) < window
        {
            return false;
        }
        if self.last.len() >= PURGE_AT {
            self.last
                .retain(|_, at| now.saturating_duration_since(*at) < window);
        }
        self.last.insert(ip, now);
        true
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.last.len()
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
}
