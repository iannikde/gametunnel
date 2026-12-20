//! Bremse für Fehlversuche bei der Passwort-Anmeldung.
//!
//! Je Freund höchstens 5 Fehlversuche in 15 Minuten, insgesamt höchstens 30.
//! Die Gesamtgrenze zählt, weil sich neue Endpoint-IDs kostenlos erzeugen
//! lassen. Freunde in der Allowlist brauchen kein Passwort und sind nicht
//! betroffen.

use std::collections::{HashMap, VecDeque};
use std::time::{Duration, Instant};

use iroh::EndpointId;

pub const WINDOW: Duration = Duration::from_secs(15 * 60);
pub const PER_FRIEND_MAX: usize = 5;
pub const GLOBAL_MAX: usize = 30;

#[derive(Debug, Default)]
pub struct AttemptLimiter {
    per_friend: HashMap<EndpointId, VecDeque<Instant>>,
    global: VecDeque<Instant>,
}

impl AttemptLimiter {
    pub fn is_blocked(&mut self, friend: &EndpointId, now: Instant) -> bool {
        self.prune(now);
        let own = self.per_friend.get(friend).map_or(0, VecDeque::len);
        own >= PER_FRIEND_MAX || self.global.len() >= GLOBAL_MAX
    }

    pub fn record_failure(&mut self, friend: EndpointId, now: Instant) {
        self.per_friend.entry(friend).or_default().push_back(now);
        self.global.push_back(now);
    }

    pub fn record_success(&mut self, friend: &EndpointId) {
        self.per_friend.remove(friend);
    }

    fn prune(&mut self, now: Instant) {
        let fresh = |t: &Instant| now.saturating_duration_since(*t) < WINDOW;
        while self.global.front().is_some_and(|t| !fresh(t)) {
            self.global.pop_front();
        }
        self.per_friend.retain(|_, times| {
            while times.front().is_some_and(|t| !fresh(t)) {
                times.pop_front();
            }
            !times.is_empty()
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iroh::SecretKey;

    fn id() -> EndpointId {
        SecretKey::generate().public()
    }

    #[test]
    fn blocks_after_five_failures_per_friend() {
        let mut l = AttemptLimiter::default();
        let (a, b) = (id(), id());
        let now = Instant::now();
        for _ in 0..PER_FRIEND_MAX {
            assert!(!l.is_blocked(&a, now));
            l.record_failure(a, now);
        }
        assert!(l.is_blocked(&a, now));
        assert!(!l.is_blocked(&b, now), "andere Freunde bleiben frei");
    }

    #[test]
    fn block_ends_after_window() {
        let mut l = AttemptLimiter::default();
        let a = id();
        let start = Instant::now();
        for _ in 0..PER_FRIEND_MAX {
            l.record_failure(a, start);
        }
        assert!(l.is_blocked(&a, start + WINDOW - Duration::from_secs(1)));
        assert!(!l.is_blocked(&a, start + WINDOW));
    }

    #[test]
    fn global_limit_catches_many_new_ids() {
        let mut l = AttemptLimiter::default();
        let now = Instant::now();
        for _ in 0..GLOBAL_MAX {
            l.record_failure(id(), now);
        }
        assert!(l.is_blocked(&id(), now));
    }

    #[test]
    fn success_clears_own_failures() {
        let mut l = AttemptLimiter::default();
        let a = id();
        let now = Instant::now();
        for _ in 0..PER_FRIEND_MAX - 1 {
            l.record_failure(a, now);
        }
        l.record_success(&a);
        l.record_failure(a, now);
        assert!(!l.is_blocked(&a, now));
    }
}
