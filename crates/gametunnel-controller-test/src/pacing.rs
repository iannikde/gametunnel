//! Takt der Aufnahme: welche Bilder des Spiels gesendet werden, die Übergabe an
//! die Kodierung und die Messwerte dazu. Ohne Windows-Aufrufe überall testbar.
use std::collections::BTreeMap;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Wählt aus den ankommenden Bildern die mit dem passenden Abstand.
#[derive(Default)]
pub struct Pacer {
    due: Option<Instant>,
}

impl Pacer {
    /// So weit darf ein Bild vom Takt abweichen. Ohne Spielraum kostet
    /// normales Zittern des Spiels jedes Mal ein ganzes Bild.
    fn slack(interval: Duration) -> Duration {
        interval / 4
    }

    /// Restzeit, in der noch ein neueres Bild kommen darf. `None` heißt: jetzt senden.
    /// Ein frisches Bild darf etwas vor der Sollzeit hinaus. Ein liegen gebliebenes
    /// geht erst ein Intervall danach hinaus, wenn das Spiel nichts Neues mehr zeichnet.
    pub fn wait(&self, now: Instant, interval: Duration, fresh: bool) -> Option<Duration> {
        let due = self.due?;
        if fresh && now + Self::slack(interval) >= due {
            return None;
        }
        (due + interval)
            .checked_duration_since(now)
            .filter(|rest| !rest.is_zero())
    }

    /// Früh gesendete Bilder verschieben den Takt nicht, sonst läge die Rate über
    /// dem Ziel. Nach einer Lücke darf das nächste Bild früher kommen, aber der
    /// Takt holt höchstens zwei Drittel eines Intervalls auf, nie mehrere Bilder.
    pub fn sent(&mut self, now: Instant, interval: Duration) {
        self.due = Some(match self.due {
            Some(due) => (due + interval).max(now + interval / 3),
            None => now + interval,
        });
    }
}

/// Übergabe mit genau einem Platz. Kommt die Kodierung nicht nach, ersetzt das
/// neuere Bild das wartende. So entsteht nie eine Warteschlange mit alten Bildern.
pub struct Latest<T> {
    slot: Mutex<(Option<T>, bool)>,
    changed: Condvar,
}

impl<T> Default for Latest<T> {
    fn default() -> Self {
        Self {
            slot: Mutex::new((None, false)),
            changed: Condvar::new(),
        }
    }
}

impl<T> Latest<T> {
    pub fn put(&self, value: T) {
        let old = lock(&self.slot).0.replace(value);
        self.changed.notify_one();
        drop(old);
    }

    /// Wartet auf den nächsten Wert. Nach dem Schließen gibt es keinen mehr.
    pub fn take(&self) -> Option<T> {
        let mut slot = self
            .changed
            .wait_while(lock(&self.slot), |(value, closed)| {
                value.is_none() && !*closed
            })
            .unwrap_or_else(PoisonError::into_inner);
        if slot.1 { None } else { slot.0.take() }
    }

    pub fn closed(&self) -> bool {
        lock(&self.slot).1
    }

    /// Schließt am Ende des Threads, auch bei einem Fehler oder Absturz.
    /// Sonst würde die andere Seite für immer warten.
    pub fn close_on_drop(&self) -> impl Drop + '_ {
        Closer(self)
    }
}

struct Closer<'a, T>(&'a Latest<T>);

impl<T> Drop for Closer<'_, T> {
    fn drop(&mut self) {
        lock(&self.0.slot).1 = true;
        self.0.changed.notify_all();
    }
}

/// Zwei Bilder werden gleichzeitig kodiert. Wird das ältere später fertig,
/// darf es das neuere beim Gast nicht mehr ersetzen.
#[derive(Default)]
pub struct Order(Mutex<BTreeMap<usize, u64>>);

impl Order {
    pub fn send(&self, seat: usize, number: u64, send: impl FnOnce()) {
        // Bis nach dem Senden sperren, damit kein anderes Bild dazwischenkommt.
        let mut sent = lock(&self.0);
        if sent.get(&seat).is_none_or(|last| *last < number) {
            sent.insert(seat, number);
            send();
        }
    }
}

/// Mittelwerte der letzten Sekunde für die Stream-Statistik.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Timing {
    /// Bilder pro Sekunde, die Windows vom Spiel geliefert hat.
    pub fps: u32,
    /// Ein Bild von der Grafikkarte holen.
    pub copy: Duration,
    /// Ein Bild für alle Gäste zuschneiden, skalieren und komprimieren.
    pub encode: Duration,
}

#[derive(Default)]
struct Mean(Duration, u32);

impl Mean {
    fn add(&mut self, elapsed: Duration) {
        self.0 += elapsed;
        self.1 += 1;
    }

    fn value(&self) -> Duration {
        self.0 / self.1.max(1)
    }
}

pub struct Meter(Mutex<Sample>);

struct Sample {
    start: Instant,
    arrived: u32,
    copy: Mean,
    encode: Mean,
}

impl Meter {
    pub fn new(start: Instant) -> Self {
        Self(Mutex::new(Sample::new(start)))
    }

    pub fn arrived(&self, frames: u32) {
        lock(&self.0).arrived += frames;
    }

    pub fn copied(&self, elapsed: Duration) {
        lock(&self.0).copy.add(elapsed);
    }

    pub fn encoded(&self, elapsed: Duration) {
        lock(&self.0).encode.add(elapsed);
    }

    /// Einmal pro Sekunde ein Ergebnis, danach beginnt die nächste Messung.
    pub fn report(&self, now: Instant) -> Option<Timing> {
        let mut sample = lock(&self.0);
        let elapsed = now.saturating_duration_since(sample.start);
        if elapsed < Duration::from_secs(1) {
            return None;
        }
        let done = std::mem::replace(&mut *sample, Sample::new(now));
        Some(Timing {
            fps: (f64::from(done.arrived) / elapsed.as_secs_f64()).round() as u32,
            copy: done.copy.value(),
            encode: done.encode.value(),
        })
    }
}

impl Sample {
    fn new(start: Instant) -> Self {
        Self {
            start,
            arrived: 0,
            copy: Mean::default(),
            encode: Mean::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::thread;

    const SIXTY: Duration = Duration::from_nanos(16_666_667);

    /// Spielt Ankunftszeiten in Mikrosekunden durch, einschließlich der Wartezeit
    /// auf ein neueres Bild. Liefert Sendezeit und Ankunft jedes gesendeten Bilds.
    fn play(arrivals: &[u64], interval: Duration) -> Vec<(u64, u64)> {
        let start = Instant::now();
        let at = |us| start + Duration::from_micros(us);
        let mut pacer = Pacer::default();
        let mut sent = Vec::new();
        for (i, &arrival) in arrivals.iter().enumerate() {
            let next = arrivals.get(i + 1).copied().unwrap_or(u64::MAX);
            let time = match pacer.wait(at(arrival), interval, true) {
                None => arrival,
                Some(rest) => {
                    let timer = arrival + rest.as_nanos().div_ceil(1000) as u64;
                    if timer >= next {
                        continue;
                    }
                    assert_eq!(pacer.wait(at(timer), interval, false), None);
                    timer
                }
            };
            pacer.sent(at(time), interval);
            sent.push((time, arrival));
        }
        sent
    }

    /// Ohne das liegen gebliebene Bild, wenn das Spiel am Ende stehen bleibt.
    fn running(arrivals: &[u64], interval: Duration) -> Vec<(u64, u64)> {
        let mut sent = play(arrivals, interval);
        sent.retain(|(time, _)| time <= arrivals.last().unwrap());
        sent
    }

    fn game(hz: f64, seconds: u32, jitter: &[i64]) -> Vec<u64> {
        (0..(hz * f64::from(seconds)) as usize)
            .map(|i| {
                let exact = 10_000. + i as f64 * 1e6 / hz;
                (exact as i64 + jitter[i % jitter.len()]) as u64
            })
            .collect()
    }

    #[test]
    fn a_sixty_fps_game_keeps_every_frame_without_waiting() {
        // Zittern bis 3 ms sowie Bildschirme knapp neben 60 Hz.
        for (hz, skipped) in [(59.94, 0), (60., 0), (60.05, 2), (61., 16)] {
            let arrivals = game(hz, 10, &[0, 2500, -3000, 1000, -2000, 3000, -1500]);
            let sent = running(&arrivals, SIXTY);
            assert!(
                sent.len() + skipped >= arrivals.len(),
                "{hz}: {}",
                sent.len()
            );
            let delayed = sent.iter().filter(|(time, arrival)| time != arrival);
            assert!(delayed.count() <= skipped, "{hz}");
        }
    }

    #[test]
    fn faster_games_are_limited_to_the_target_with_even_gaps() {
        for (hz, longest) in [
            (75., 27_000),
            (120., 16_800),
            (144., 21_000),
            (240., 21_000),
        ] {
            let sent = play(&game(hz, 10, &[0]), SIXTY);
            assert!((590..=602).contains(&sent.len()), "{hz}: {}", sent.len());
            for pair in sent.windows(2) {
                let gap = pair[1].1 - pair[0].1;
                assert!(gap <= longest, "{hz}: {gap}");
            }
        }
        // Bei 30 FPS das frische Bild nehmen, nicht das liegen gebliebene davor.
        let sent = running(&game(60., 10, &[0, 1000, -1000]), SIXTY * 2);
        assert_eq!(sent.len(), 300);
        assert!(sent.iter().all(|(time, arrival)| time == arrival));
    }

    #[test]
    fn the_last_frame_is_sent_even_if_the_game_stops_drawing() {
        let sent = play(&[1000, 6000], SIXTY);
        assert_eq!(sent.len(), 2);
        assert_eq!(sent[1].1, 6000);
        assert!((34_000..34_500).contains(&sent[1].0));
    }

    #[test]
    fn a_long_gap_restarts_the_rhythm_without_catching_up() {
        let mut arrivals = game(240., 1, &[0]);
        arrivals.extend(game(240., 1, &[0]).iter().map(|us| us + 5_000_000));
        let sent = play(&arrivals, SIXTY);
        assert!((119..=125).contains(&sent.len()), "{}", sent.len());
        // Nur ein Bild darf dem Nachzügler sofort folgen, danach gilt wieder der Takt.
        for three in sent.windows(3) {
            assert!(three[2].0 - three[0].0 >= 16_000);
        }
    }

    #[test]
    fn a_waiting_frame_is_replaced_and_closing_wakes_every_encoder() {
        let latest = Latest::default();
        latest.put(1);
        latest.put(2);
        assert_eq!(latest.take(), Some(2));
        let received = AtomicU32::new(0);
        thread::scope(|scope| {
            for _ in 0..2 {
                scope.spawn(|| {
                    while let Some(value) = latest.take() {
                        received.fetch_add(value, Ordering::Relaxed);
                    }
                });
            }
            latest.put(7);
            while received.load(Ordering::Relaxed) != 7 {
                thread::yield_now();
            }
            assert!(!latest.closed());
            drop(latest.close_on_drop());
        });
        // Ein nach dem Ende übergebenes Bild darf nicht mehr hinaus.
        latest.put(9);
        assert!(latest.closed());
        assert_eq!(latest.take(), None);
    }

    #[test]
    fn a_crashed_encoder_also_closes_the_handover() {
        let latest = Latest::<u8>::default();
        let crashed = thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _closing = latest.close_on_drop();
                    panic!("Absichtlich für den Test");
                })
                .join()
        });
        assert!(crashed.is_err());
        assert!(latest.closed());
    }

    #[test]
    fn a_late_older_frame_never_replaces_a_newer_one_on_the_same_seat() {
        let order = Order::default();
        let sent = Mutex::new(Vec::new());
        for (seat, number) in [(1, 0), (1, 2), (1, 1), (2, 1), (1, 2), (1, 3)] {
            order.send(seat, number, || lock(&sent).push((seat, number)));
        }
        assert_eq!(*lock(&sent), [(1, 0), (1, 2), (2, 1), (1, 3)]);
    }

    #[test]
    fn timing_reports_averages_once_per_second_and_starts_over() {
        let start = Instant::now();
        let meter = Meter::new(start);
        for ms in [10, 20] {
            meter.arrived(60);
            meter.copied(Duration::from_millis(ms / 5));
            meter.encoded(Duration::from_millis(ms));
        }
        assert_eq!(meter.report(start + Duration::from_millis(999)), None);
        let two = start + Duration::from_secs(2);
        assert_eq!(
            meter.report(two),
            Some(Timing {
                fps: 60,
                copy: Duration::from_millis(3),
                encode: Duration::from_millis(15),
            })
        );
        assert_eq!(meter.report(two), None);
        assert_eq!(
            meter.report(two + Duration::from_secs(1)),
            Some(Timing {
                fps: 0,
                copy: Duration::ZERO,
                encode: Duration::ZERO,
            })
        );
    }
}
