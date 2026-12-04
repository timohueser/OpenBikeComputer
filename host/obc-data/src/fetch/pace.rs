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
/// The windows of the `x-ratelimit-limit-*` headers, in seconds.
const WINDOWS: [(&str, f64); 3] = [("second", 1.0), ("minute", 60.0), ("hour", 3600.0)];

struct Host {
    /// When the next request may start.
    free: Instant,
    gap: Duration,
    answered: bool,
}

pub struct Pace(Mutex<BTreeMap<String, Host>>);

impl Pace {
    pub const fn new() -> Self {
        Self(Mutex::new(BTreeMap::new()))
    }

    /// How long a request to `host` still waits at `now`. Zero takes the turn. The first request to a
    /// host goes alone: its answer tells the gap before a second one starts.
    pub fn wait(&self, host: &str, now: Instant) -> Duration {
        let mut hosts = self.0.lock().unwrap();
        let known = hosts.entry(host.into()).or_insert(Host { free: now, gap: Duration::ZERO, answered: false });
        let wait = known.free.saturating_duration_since(now);
        if wait.is_zero() {
            known.free = now + if known.answered { known.gap } else { FIRST };
        }
        wait
    }

    /// An answer of `host` came at `now`. `gap` is what its headers ask for, and `hold` the wait of its
    /// `Retry-After`. Returns the gap when it is new.
    pub fn heard(&self, host: &str, now: Instant, gap: Option<Duration>, hold: Duration) -> Option<Duration> {
        let mut hosts = self.0.lock().unwrap();
        let known = hosts.entry(host.into()).or_insert(Host { free: now, gap: Duration::ZERO, answered: false });
        let new = gap.filter(|gap| *gap != known.gap);
        known.gap = gap.unwrap_or(known.gap);
        known.free = match known.answered {
            true => known.free.max(now + hold),
            false => now + known.gap.max(hold),
        };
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
        assert_eq!(pace.wait("h", start), Duration::ZERO);
        assert_eq!(pace.wait("h", start), FIRST, "a second request waits for the first answer");
        assert_eq!(pace.wait("other", start), Duration::ZERO, "another host has its own pace");
        assert_eq!(pace.heard("h", start + SECOND, Some(2 * SECOND), Duration::ZERO), Some(2 * SECOND));
        assert_eq!(pace.wait("h", start + 2 * SECOND), SECOND);
        assert_eq!(pace.wait("h", start + 3 * SECOND), Duration::ZERO);
        assert_eq!(pace.wait("h", start + 4 * SECOND), SECOND, "each turn starts a gap after the one before");
    }

    #[test]
    fn a_retry_after_holds_the_host_and_a_later_answer_does_not_shorten_it() {
        let (pace, start) = (Pace::new(), Instant::now());
        pace.wait("h", start);
        pace.heard("h", start, None, Duration::ZERO);
        pace.heard("h", start, None, 30 * SECOND);
        assert_eq!(pace.heard("h", start + SECOND, None, Duration::ZERO), None);
        assert_eq!(pace.wait("h", start + SECOND), 29 * SECOND);
    }

    #[test]
    fn a_host_that_never_answered_lets_the_next_request_try() {
        let (pace, start) = (Pace::new(), Instant::now());
        pace.wait("h", start);
        pace.silent("h", start + SECOND);
        assert_eq!(pace.wait("h", start + SECOND), Duration::ZERO);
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
