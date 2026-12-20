//! Bremse für Fehlversuche bei der Passwort-Anmeldung.
//!
//! Je Freund höchstens 5 Fehlversuche in 15 Minuten, insgesamt höchstens 30.
//! Die Gesamtgrenze zählt, weil sich neue Endpoint-IDs kostenlos erzeugen
//! lassen. Freunde in der Allowlist brauchen kein Passwort und sind nicht
//! betroffen.

use std::collections::{HashMap, HashSet, VecDeque};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use iroh::EndpointId;

pub const WINDOW: Duration = Duration::from_secs(15 * 60);
pub const PER_FRIEND_MAX: usize = 5;
pub const GLOBAL_MAX: usize = 30;
const MAX_PENDING: usize = 8;

#[derive(Debug, Default)]
pub struct AttemptLimiter {
    pending: HashSet<EndpointId>,
    per_friend: HashMap<EndpointId, VecDeque<Instant>>,
    global: VecDeque<Instant>,
}

/// Reserviert einen Versuch bis zum Ergebnis. Abbruch und Zeitüberschreitung
/// zählen wie ein Fehler, auch wenn die Anmeldung dabei verworfen wird.
pub(super) struct Attempt<'a> {
    limiter: &'a Mutex<AttemptLimiter>,
    friend: EndpointId,
    success: bool,
}

impl<'a> Attempt<'a> {
    pub fn reserve(limiter: &'a Mutex<AttemptLimiter>, friend: EndpointId) -> Option<Self> {
        let mut state = super::lock(limiter);
        if state.is_blocked(&friend, Instant::now()) {
            return None;
        }
        state.pending.insert(friend);
        Some(Self {
            limiter,
            friend,
            success: false,
        })
    }

    pub fn succeed(mut self) {
        self.success = true;
    }
}

impl Drop for Attempt<'_> {
    fn drop(&mut self) {
        let mut state = super::lock(self.limiter);
        state.pending.remove(&self.friend);
        if self.success {
            state.record_success(&self.friend);
        } else {
            state.record_failure(self.friend, Instant::now());
        }
    }
}

impl AttemptLimiter {
    pub fn is_blocked(&mut self, friend: &EndpointId, now: Instant) -> bool {
        self.prune(now);
        let own = self.per_friend.get(friend).map_or(0, VecDeque::len);
        own >= PER_FRIEND_MAX
            || self.pending.contains(friend)
            || self.pending.len() >= MAX_PENDING
            || self.global.len() + self.pending.len() >= GLOBAL_MAX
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

    #[test]
    fn pending_attempts_are_bounded_and_do_not_block_everyone() {
        let limiter = Mutex::new(AttemptLimiter::default());
        let a = id();
        let attempt = Attempt::reserve(&limiter, a).unwrap();
        assert!(Attempt::reserve(&limiter, a).is_none());
        let others: Vec<_> = (1..MAX_PENDING)
            .map(|_| Attempt::reserve(&limiter, id()).unwrap())
            .collect();
        assert!(Attempt::reserve(&limiter, id()).is_none());
        attempt.succeed();
        Attempt::reserve(&limiter, a).unwrap().succeed();
        drop(others);
        assert_eq!(limiter.lock().unwrap().global.len(), MAX_PENDING - 1);
    }

    #[test]
    fn last_slot_is_reserved_before_password_exchange() {
        let limiter = Mutex::new(AttemptLimiter::default());
        for _ in 1..GLOBAL_MAX {
            drop(Attempt::reserve(&limiter, id()).unwrap());
        }
        let last = Attempt::reserve(&limiter, id()).unwrap();
        assert!(Attempt::reserve(&limiter, id()).is_none());
        drop(last);
        assert!(Attempt::reserve(&limiter, id()).is_none());
    }
}
