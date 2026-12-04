//! The pace of the requests to each host. A server that states a rate limit gets a gap between two
//! requests that keeps it, and a server that sends `Retry-After` gets that wait. One pace holds for the
//! process: every client and every download thread takes its turn here.

use std::collections::BTreeMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long the first request to a host holds the next ones back while it has no answer. A server that
/// takes longer has told no limit yet, and the next requests go.
const FIRST: Duration = Duration::from_secs(30);
/// The gap over the gap that the stated limit gives: two requests can arrive closer together than they
/// left. Chosen, not measured.
const MARGIN: f64 = 1.5;
/// The longest `Retry-After` that a request waits for. A host that asks for more gets no request until
/// then: it would not answer within the retries of one run.
const PATIENCE: Duration = Duration::from_secs(60);
/// The longest wait that a host can ask for. It keeps the sum with an `Instant` from overflowing.
const LONGEST: Duration = Duration::from_secs(24 * 3600);
/// The windows of the `x-ratelimit-limit-*` headers, in seconds.
const WINDOWS: [(&str, f64); 3] = [("second", 1.0), ("minute", 60.0), ("hour", 3600.0)];

struct Host {
    /// When the next request may start.
    free: Instant,
    gap: Duration,
    answered: bool,
    /// Until when the host asked for no request at all.
    shut: Option<Instant>,
}

impl Host {
    fn new(now: Instant) -> Self {
        Self { free: now, gap: Duration::ZERO, answered: false, shut: None }
    }
}

pub struct Pace(Mutex<BTreeMap<String, Host>>);

impl Pace {
    pub const fn new() -> Self {
        Self(Mutex::new(BTreeMap::new()))
    }

    /// How long a request to `host` still waits at `now`. Zero takes the turn. The first request to a
    /// host goes alone: its answer tells the gap before a second one starts. The error is the time for
    /// which the host asked for no request.
    pub fn wait(&self, host: &str, now: Instant) -> Result<Duration, Duration> {
        let mut hosts = self.0.lock().unwrap();
        let known = hosts.entry(host.into()).or_insert(Host::new(now));
        if let Some(left) = known.shut.map(|shut| shut.saturating_duration_since(now)).filter(|left| !left.is_zero()) {
            return Err(left);
        }
        let wait = known.free.saturating_duration_since(now);
        if wait.is_zero() {
            known.free = now + if known.answered { known.gap } else { FIRST };
        }
        Ok(wait)
    }

    /// An answer of `host` came at `now`. `gap` is what its headers ask for, and `hold` the wait of its
    /// `Retry-After`. The gap of a host only grows: two of its paths can state two limits. Returns the
    /// gap when it grew.
    pub fn heard(&self, host: &str, now: Instant, gap: Option<Duration>, hold: Duration) -> Option<Duration> {
        let mut hosts = self.0.lock().unwrap();
        let known = hosts.entry(host.into()).or_insert(Host::new(now));
        let new = gap.filter(|gap| *gap > known.gap);
        known.gap = new.unwrap_or(known.gap);
        let hold = hold.min(LONGEST);
        if hold > PATIENCE {
            known.shut = Some(known.shut.map_or(now + hold, |shut| shut.max(now + hold)));
        }
        let hold = if hold > PATIENCE { Duration::ZERO } else { hold };
        // The first answer and a larger gap count from this answer, not from the request before it.
        let after = if new.is_some() || !known.answered { hold.max(known.gap) } else { hold };
        known.free = if known.answered { known.free.max(now + after) } else { now + after };
        known.answered = true;
        new
    }

    /// A request to `host` got no answer by `now`: a host that never answered lets the next request try.
    pub fn silent(&self, host: &str, now: Instant) {
        if let Some(known) = self.0.lock().unwrap().get_mut(host).filter(|known| !known.answered) {
            known.free = now;
        }
    }
}

/// The gap between two requests that keeps every limit of the `x-ratelimit-limit-second`, `-minute` and
/// `-hour` headers of an answer. `header` gives the value of a header.
pub fn gap(header: impl Fn(&str) -> Option<String>) -> Option<Duration> {
    let gaps = WINDOWS.iter().filter_map(|(window, seconds)| {
        let limit: u32 = header(&format!("x-ratelimit-limit-{window}"))?.trim().parse().ok()?;
        (limit > 0).then(|| Duration::from_secs_f64(seconds / f64::from(limit) * MARGIN))
    });
    gaps.max()
}

#[cfg(test)]
mod tests {
    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn the_first_request_goes_alone_and_its_answer_sets_the_gap() {
        let (pace, start) = (Pace::new(), Instant::now());
        assert_eq!(pace.wait("h", start), Ok(Duration::ZERO));
        assert_eq!(pace.wait("h", start), Ok(FIRST), "a second request waits for the first answer");
        assert_eq!(pace.wait("other", start), Ok(Duration::ZERO), "another host has its own pace");
        assert_eq!(pace.heard("h", start + SECOND, Some(2 * SECOND), Duration::ZERO), Some(2 * SECOND));
        assert_eq!(pace.wait("h", start + 2 * SECOND), Ok(SECOND));
        assert_eq!(pace.wait("h", start + 3 * SECOND), Ok(Duration::ZERO));
        assert_eq!(pace.wait("h", start + 4 * SECOND), Ok(SECOND), "each turn starts a gap after the one before");
    }

    #[test]
    fn a_gap_only_grows_and_a_larger_one_counts_from_its_answer() {
        let (pace, start) = (Pace::new(), Instant::now());
        pace.wait("h", start).unwrap();
        pace.heard("h", start, None, Duration::ZERO);
        assert_eq!(pace.heard("h", start, Some(4 * SECOND), Duration::ZERO), Some(4 * SECOND));
        assert_eq!(pace.wait("h", start + SECOND), Ok(3 * SECOND));
        assert_eq!(pace.heard("h", start + SECOND, Some(SECOND), Duration::ZERO), None);
        assert_eq!(pace.wait("h", start + 4 * SECOND), Ok(Duration::ZERO));
        assert_eq!(pace.wait("h", start + 5 * SECOND), Ok(3 * SECOND));
    }

    #[test]
    fn a_retry_after_holds_the_host_and_a_later_answer_does_not_shorten_it() {
        let (pace, start) = (Pace::new(), Instant::now());
        pace.wait("h", start).unwrap();
        pace.heard("h", start, None, Duration::ZERO);
        pace.heard("h", start, None, 30 * SECOND);
        assert_eq!(pace.heard("h", start + SECOND, None, Duration::ZERO), None);
        assert_eq!(pace.wait("h", start + SECOND), Ok(29 * SECOND));
    }

    #[test]
    fn a_host_that_asks_for_a_long_wait_gets_no_request_until_then() {
        let (pace, start) = (Pace::new(), Instant::now());
        pace.wait("h", start).unwrap();
        pace.heard("h", start, None, 2 * PATIENCE);
        assert_eq!(pace.wait("h", start + PATIENCE), Err(PATIENCE));
        assert_eq!(pace.wait("h", start + 2 * PATIENCE), Ok(Duration::ZERO));
        pace.heard("h", start, None, Duration::MAX);
        assert_eq!(pace.wait("h", start), Err(LONGEST));
    }

    #[test]
    fn a_host_that_never_answered_lets_the_next_request_try() {
        let (pace, start) = (Pace::new(), Instant::now());
        pace.wait("h", start).unwrap();
        pace.silent("h", start + SECOND);
        assert_eq!(pace.wait("h", start + SECOND), Ok(Duration::ZERO));
    }

    #[test]
    fn the_gap_keeps_the_strictest_stated_limit() {
        let header = |name: &str| match name {
            "x-ratelimit-limit-second" => Some("10".to_string()),
            "x-ratelimit-limit-minute" => Some(" 30 ".to_string()),
            _ => None,
        };
        assert_eq!(gap(header), Some(Duration::from_secs(3)));
        assert_eq!(gap(|name| (name == "x-ratelimit-limit-second").then(|| "0".to_string())), None);
        assert_eq!(gap(|_| None), None);
    }
}
