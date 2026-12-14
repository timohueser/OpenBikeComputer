//! Parse OSM `opening_hours` into a compact normalized weekly schedule at pack time. The
//! `opening_hours` grammar never touches the MCU: the device does a trivial weekday lookup on the
//! baked blob.
//!
//! This is a pragmatic subset parser, deliberately dependency-free and fully deterministic. It
//! covers weekday ranges and lists (`Mo-Fr`, `Mo,We,Fr`), `HH:MM-HH:MM` intervals, comma-separated
//! intervals, `;`-separated rules (day-scoped or time-only), `24/7`, `off` and `closed`, bare
//! intervals that apply to every day, and overnight wrap. Anything it cannot model it drops and
//! flags (see [`Schedule`]) rather than guessing.
//!
//! The encoding: a time of day is quarter-hours from midnight, `0..=96`, where `96` is 24:00. Each
//! weekday holds up to two open intervals. An unused slot is `(0, 0)`, so a closed day is both slots
//! `(0, 0)`, 24 hours is slot 0 `(0, 96)`, and an overnight interval (`close_q <= open_q`, both
//! nonzero) is stored as it is and never split across days. The blob is 29 bytes: `flags u8` then
//! 7 days x 2 slots x `(open_q u8, close_q u8)`, Monday first.
//!
//! A rule carrying a month, date or season selector is evaluated as if in season: the in-season
//! intervals are baked and the seasonal flag is set. Each `HH:MM` is rounded to the nearest
//! quarter-hour with round-half-to-even, the same convention as the packer's coordinate rounding.

use std::collections::HashMap;

// The normative hours-blob dimensions and flags are owned by `obc-formats`.
pub(crate) use obc_formats::obcm::{
    POI_HOURS_BLOB_LEN as BLOB_LEN, POI_HOURS_DAYS as DAYS, POI_HOURS_FLAG_SEASONAL as FLAG_SEASONAL,
    POI_HOURS_FLAG_TRUNCATED as FLAG_TRUNCATED, POI_HOURS_SLOTS_PER_DAY as SLOTS_PER_DAY,
};

/// One open interval, quarter-hours from midnight. `close_q <= open_q` (both
/// nonzero) is an overnight wrap; `(0, 0)` is an unused slot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Interval {
    pub open_q: u8,
    pub close_q: u8,
}

/// A normalized weekly schedule: seven days, up to two intervals each, plus the seasonal and
/// truncated flags. [`Schedule::encode`] renders the 29-byte blob.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Schedule {
    /// `days[0]` = Monday .. `days[6]` = Sunday; each up to two intervals.
    pub days: [[Interval; SLOTS_PER_DAY]; DAYS],
    /// [`FLAG_SEASONAL`] | [`FLAG_TRUNCATED`].
    pub flags: u8,
}

impl Schedule {
    /// Render the locked 29-byte blob: `flags` then Mon..Sun × 2 slots ×
    /// `(open_q, close_q)`.
    pub fn encode(&self) -> [u8; BLOB_LEN] {
        let mut out = [0u8; BLOB_LEN];
        out[0] = self.flags;
        let mut i = 1;
        for day in &self.days {
            for slot in day {
                out[i] = slot.open_q;
                out[i + 1] = slot.close_q;
                i += 2;
            }
        }
        out
    }

    /// The schedule of a blob of [`Schedule::encode`].
    pub fn decode(blob: &[u8; BLOB_LEN]) -> Self {
        let mut days = [[Interval::default(); SLOTS_PER_DAY]; DAYS];
        for (slot, &[open_q, close_q]) in days.iter_mut().flatten().zip(blob[1..].as_chunks().0) {
            *slot = Interval { open_q, close_q };
        }
        Self { days, flags: blob[0] }
    }
}

/// Parse a raw OSM `opening_hours` value into a [`Schedule`], or `None` when the string is fully
/// unparseable, in which case the POI has no hours. A partially-parseable string returns `Some`
/// with [`FLAG_TRUNCATED`] set for whatever was dropped.
pub fn parse(raw: &str) -> Option<Schedule> {
    let raw = raw.trim();
    if raw.is_empty() {
        return None;
    }

    let mut sched = Schedule::default();
    let mut any_recognized = false;

    // `24/7` is its own top-level token (may appear alone or as the whole value).
    if raw == "24/7" {
        for day in &mut sched.days {
            day[0] = Interval { open_q: 0, close_q: 96 };
        }
        return Some(sched);
    }

    // Rules are `;`-separated. Each rule is either day-scoped (`Mo-Fr 08:00-18:00`,
    // `Sa off`) or time-only (`09:00-12:30` — applies to every day).
    for rule in raw.split(';') {
        let rule = rule.trim();
        if rule.is_empty() {
            continue;
        }
        match apply_rule(rule, &mut sched) {
            RuleOutcome::Applied => any_recognized = true,
            RuleOutcome::Dropped => sched.flags |= FLAG_TRUNCATED,
        }
    }

    // Nothing at all parsed (e.g. `"garbage;;"`) ⇒ no schedule.
    any_recognized.then_some(sched)
}

enum RuleOutcome {
    /// The rule set at least one interval or explicitly closed a day.
    Applied,
    /// The rule was recognized-as-out-of-scope or unparseable and dropped.
    Dropped,
}

/// Apply one `;`-delimited rule to the schedule in place.
fn apply_rule(rule: &str, sched: &mut Schedule) -> RuleOutcome {
    // A month, date or season selector prefixes the rule or stands as a bare token. Bake a
    // representative in-season week: strip the selector, evaluate the rest, and flag seasonal.
    let season = strip_season_selector(rule);
    let rule = match season {
        None => rule,
        Some(rest) => {
            sched.flags |= FLAG_SEASONAL;
            let rest = rest.trim();
            if rest.is_empty() {
                return RuleOutcome::Dropped;
            }
            rest
        }
    };

    // Split the rule into a leading selector (weekday/PH tokens) and the rest
    // (intervals or `off`/`closed`). The selector runs up to the first token that
    // looks like a time interval or an `off`/`closed`/`24/7` keyword.
    let (selector, body) = split_selector(rule);
    let sel = selector.trim();
    let body = body.trim();

    // Public- and school-holiday selectors, and unsupported named ones: `PH off` is a real closed
    // signal, but the weekly blob has no PH slot, so any such rule is dropped and flagged.
    if sel.eq_ignore_ascii_case("PH") || sel.eq_ignore_ascii_case("SH") {
        return RuleOutcome::Dropped;
    }

    // Resolve which weekdays this rule targets. An empty selector = every day
    // (bare time-only rule, or a bare `off`).
    let days = if sel.is_empty() { Some((0..DAYS as u8).collect::<Vec<u8>>()) } else { parse_weekday_selector(sel) };
    let Some(days) = days else {
        return RuleOutcome::Dropped;
    };
    if days.is_empty() {
        return RuleOutcome::Dropped;
    }

    // `off` / `closed`: explicitly clear those days (a closed day = both slots 0). A seasonal one
    // closes days outside the baked in-season week, so it is dropped.
    if body.eq_ignore_ascii_case("off") || body.eq_ignore_ascii_case("closed") {
        if season.is_some() {
            return RuleOutcome::Dropped;
        }
        for d in days {
            sched.days[d as usize] = [Interval::default(); SLOTS_PER_DAY];
        }
        return RuleOutcome::Applied;
    }

    // `24/7` after a weekday selector (`Mo-Su 24/7`).
    if body == "24/7" {
        for d in days {
            set_day_intervals(sched, d as usize, &[Interval { open_q: 0, close_q: 96 }]);
        }
        return RuleOutcome::Applied;
    }

    // Otherwise the body is comma-separated `HH:MM-HH:MM` intervals.
    let mut intervals = Vec::new();
    let mut dropped_any = false;
    for part in body.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        match parse_interval(part) {
            // `(0, 0)` is the unused-slot marker, so it cannot be stored as an interval.
            Some(iv) if iv == Interval::default() => dropped_any = true,
            Some(iv) => {
                if part.split('-').any(|time| {
                    time.trim().split_once(':').and_then(|(_, m)| m.parse::<u32>().ok()).is_some_and(|m| m % 15 != 0)
                }) {
                    dropped_any = true;
                }
                intervals.push(iv);
            }
            None => dropped_any = true,
        }
    }
    if intervals.is_empty() {
        // Body present but no interval parsed (e.g. `Mo sunrise-sunset`) ⇒ drop.
        return RuleOutcome::Dropped;
    }

    let mut truncated = dropped_any;
    for d in days {
        if set_day_intervals(sched, d as usize, &intervals) {
            truncated = true;
        }
    }
    if truncated {
        sched.flags |= FLAG_TRUNCATED;
    }
    RuleOutcome::Applied
}

/// Set a day to `intervals`, replacing whatever an earlier rule set: a later rule for a day
/// overrides it. Returns `true` if the day overflowed two slots and extra intervals were dropped
/// (truncated).
fn set_day_intervals(sched: &mut Schedule, day: usize, intervals: &[Interval]) -> bool {
    sched.days[day] = [Interval::default(); SLOTS_PER_DAY];
    for (slot, &iv) in sched.days[day].iter_mut().zip(intervals) {
        *slot = iv;
    }
    intervals.len() > SLOTS_PER_DAY
}

/// Month/date/season names that mark a rule as seasonal. A rule containing any of
/// these carries a date selector we don't model per-week; we bake a representative
/// (in-season) week and flag seasonal.
const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];

/// If a rule carries a month, date or season selector, strip it and return the in-season body to
/// bake. The selector is either `<selector>: <body>` or leading date tokens with no colon
/// (`Jun-Aug Sa 22:00-02:00`); a month token anywhere else is flagged seasonal with nothing
/// stripped.
fn strip_season_selector(rule: &str) -> Option<&str> {
    // Only treat the prefix as a season selector when it mentions a month, so a `HH:MM` time is
    // never mis-split.
    if let Some((prefix, rest)) = rule.split_once(':') {
        if MONTHS.iter().any(|m| prefix.contains(m)) {
            // A time's colon is followed by its minutes and then the interval's `-`, a `,` or the
            // end; a selector colon ending in a day number is followed by a body (`10:00`, `24/7`).
            let minutes = rest.bytes().take_while(u8::is_ascii_digit).count();
            let time_colon = prefix.ends_with(|c: char| c.is_ascii_digit())
                && minutes > 0
                && matches!(rest.as_bytes().get(minutes), None | Some(b'-' | b',' | b' '));
            return Some(if time_colon { after_date_tokens(rule).unwrap_or(rest) } else { rest });
        }
    }
    if has_month_token(rule) {
        return Some(after_date_tokens(rule).unwrap_or(rule));
    }
    None
}

fn has_month_token(s: &str) -> bool {
    s.split(|c: char| !c.is_ascii_alphanumeric()).any(|tok| MONTHS.contains(&tok))
}

/// The rule after its leading date tokens (`Jun-Aug`, `Jun 1-Aug 31`), or `None` when it does not
/// start with a date selector that names a month.
fn after_date_tokens(rule: &str) -> Option<&str> {
    let is_date = |tok: &str| has_month_token(tok) || tok.bytes().all(|b| b.is_ascii_digit() || b == b'-');
    let mut rest = rule;
    while let Some((tok, tail)) = rest.split_once(' ') {
        if !is_date(tok) {
            break;
        }
        rest = tail.trim_start();
    }
    has_month_token(&rule[..rule.len() - rest.len()]).then_some(rest)
}

/// Split a rule into its leading weekday/named selector and the body (intervals or
/// `off`). The split point is the first token that starts an interval (a digit or
/// `24/7`) or an `off`/`closed` keyword.
fn split_selector(rule: &str) -> (&str, &str) {
    let bytes = rule.as_bytes();
    // Walk to the first space-delimited token that looks like a time/keyword.
    let mut i = 0;
    while i < bytes.len() {
        while i < bytes.len() && bytes[i] == b' ' {
            i += 1;
        }
        let start = i;
        while i < bytes.len() && bytes[i] != b' ' {
            i += 1;
        }
        let token = &rule[start..i];
        if token_is_body_start(token) {
            return (&rule[..start], &rule[start..]);
        }
    }
    // No body token found ⇒ whole thing is the selector, empty body.
    (rule, "")
}

/// Does this token begin the body (an interval or an `off`/`closed`/`24/7`)?
fn token_is_body_start(token: &str) -> bool {
    let t = token.trim_start_matches(',');
    t.starts_with(|c: char| c.is_ascii_digit())
        || t == "24/7"
        || t.eq_ignore_ascii_case("off")
        || t.eq_ignore_ascii_case("closed")
}

/// Parse a weekday selector: comma-separated single days or `Mo-Fr` ranges,
/// e.g. `Mo`, `Mo,We,Fr`, `Mo-Fr`, `Mo-Fr,Su`. Returns the 0-based weekday indices
/// (Mon = 0), or `None` if any token is unrecognized.
fn parse_weekday_selector(sel: &str) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    for part in sel.split(',') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        if let Some((a, b)) = part.split_once('-') {
            let (a, b) = (weekday_index(a.trim())?, weekday_index(b.trim())?);
            // Wrap-around ranges (`Sa-Su`, or even `Fr-Mo`) walk forward mod 7.
            let mut d = a;
            loop {
                if !out.contains(&d) {
                    out.push(d);
                }
                if d == b {
                    break;
                }
                d = (d + 1) % DAYS as u8;
            }
        } else {
            let d = weekday_index(part)?;
            if !out.contains(&d) {
                out.push(d);
            }
        }
    }
    Some(out)
}

/// Two-letter weekday abbreviation → 0-based index (Mon = 0). Case-insensitive.
fn weekday_index(s: &str) -> Option<u8> {
    Some(match s.to_ascii_lowercase().as_str() {
        "mo" => 0,
        "tu" => 1,
        "we" => 2,
        "th" => 3,
        "fr" => 4,
        "sa" => 5,
        "su" => 6,
        _ => return None,
    })
}

/// Parse one `HH:MM-HH:MM` interval into quarter-hour endpoints. Times run
/// `00:00..24:00`; `24:00` → `q=96`. Returns `None` if either endpoint is
/// unparseable (e.g. `sunrise`, a malformed time).
fn parse_interval(part: &str) -> Option<Interval> {
    let (open, close) = part.split_once('-')?;
    let open_q = parse_time_q(open.trim())?;
    let close_q = parse_time_q(close.trim())?;
    Some(Interval { open_q, close_q })
}

/// `HH:MM` → quarter-hours from midnight, `0..=96`, round-half-to-even. `24:00`
/// is the only hour past 23 we accept (→ 96). Rejects out-of-range or non-numeric.
fn parse_time_q(s: &str) -> Option<u8> {
    let (h, m) = s.split_once(':')?;
    let h: u32 = h.parse().ok()?;
    let m: u32 = m.parse().ok()?;
    if m >= 60 {
        return None;
    }
    if h == 24 {
        return if m == 0 { Some(96) } else { None };
    }
    if h > 23 {
        return None;
    }
    // Minutes from midnight to quarter-hours, round-half-to-even: 15 minutes per quarter, and a
    // boundary exactly on 7.5 minutes rounds to the even quarter.
    let minutes = h * 60 + m;
    let q = (minutes as f64 / 15.0).round_ties_even() as u32;
    // 00:00..23:59 rounds into 0..=96 (23:52+ rounds up to 96 = 24:00).
    Some(q.min(96) as u8)
}

/// Build the dedup pool: collapse identical 29-byte blobs to one unique entry and return a per-POI
/// index aligned to the input slice.
///
/// Returns `(pool, refs)`, where a POI's blob is `pool[refs[k]]` when `refs[k]` is `Some`, and `None`
/// when that POI has no parseable hours. The `hours` accessor keeps the pool builder decoupled from
/// the `Poi` struct's other fields.
pub fn build_hours_pool<T>(
    items: &[T],
    hours: impl Fn(&T) -> Option<&Schedule>,
) -> (Vec<[u8; BLOB_LEN]>, Vec<Option<u16>>) {
    let mut pool: Vec<[u8; BLOB_LEN]> = Vec::new();
    let mut index: HashMap<[u8; BLOB_LEN], u16> = HashMap::new();
    let mut refs: Vec<Option<u16>> = Vec::with_capacity(items.len());
    for item in items {
        match hours(item) {
            Some(sched) => {
                let blob = sched.encode();
                let idx = *index.entry(blob).or_insert_with(|| {
                    let i = pool.len() as u16;
                    pool.push(blob);
                    i
                });
                refs.push(Some(idx));
            }
            None => refs.push(None),
        }
    }
    (pool, refs)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A week with `open` on `days` (Mon = 0) and every other day closed.
    fn week(days: &[usize], open: [(u8, u8); 2], flags: u8) -> Option<Schedule> {
        let mut sched = Schedule { flags, ..Schedule::default() };
        for &d in days {
            sched.days[d] = open.map(|(open_q, close_q)| Interval { open_q, close_q });
        }
        Some(sched)
    }

    #[test]
    fn opening_hours_parse_to_their_week() {
        const WEEK: [usize; 7] = [0, 1, 2, 3, 4, 5, 6];
        let one = |open, close| [(open, close), (0, 0)];
        let rows: [(&str, Option<Schedule>); 29] = [
            ("Mo-Fr 08:00-18:00", week(&WEEK[..5], one(32, 72), 0)),
            ("Mo-Fr 08:00-12:00,14:00-18:00", week(&WEEK[..5], [(32, 48), (56, 72)], 0)),
            ("24/7", week(&WEEK, one(0, 96), 0)),
            ("Mo-Su 00:00-24:00", week(&WEEK, one(0, 96), 0)),
            ("08:00-20:00", week(&WEEK, one(32, 80), 0)),
            // A later `off` closes a day that an earlier rule opened.
            ("Mo-Sa 08:00-18:00; Sa off", week(&WEEK[..5], one(32, 72), 0)),
            // A rule without a day applies to every day, and a later rule for a day replaces it.
            ("09:00-12:30; 14:30-19:00; Su off", week(&WEEK[..6], one(58, 76), 0)),
            ("Mo-Sa 08:00-18:00; Sa 08:00-12:00", {
                let mut s = week(&WEEK[..5], one(32, 72), 0);
                s.as_mut().unwrap().days[5][0] = Interval { open_q: 32, close_q: 48 };
                s
            }),
            ("Mo 08:00-12:00", week(&[0], one(32, 48), 0)),
            ("Mo,We,Fr 10:00-14:00", week(&[0, 2, 4], one(40, 56), 0)),
            ("Mo-Fr,Su 09:00-17:00", week(&[0, 1, 2, 3, 4, 6], one(36, 68), 0)),
            // A season is baked as its in-season week.
            ("Apr-Oct: Mo-Su 09:00-18:00", week(&WEEK, one(36, 72), FLAG_SEASONAL)),
            // A season selector without a colon reads like the one with it.
            ("Jun-Aug Sa 22:00-02:00", week(&[5], one(88, 8), FLAG_SEASONAL)),
            ("Dec 24:10:00-12:00", week(&WEEK, one(40, 48), FLAG_SEASONAL)),
            // An off-season `off` closes nothing of the in-season week.
            ("Apr-Oct: Mo-Su 09:00-18:00; Nov-Mar: off", week(&WEEK, one(36, 72), FLAG_SEASONAL | FLAG_TRUNCATED)),
            // A third interval is dropped.
            ("Mo 08:00-10:00,11:00-13:00,14:00-16:00", week(&[0], [(32, 40), (44, 52)], FLAG_TRUNCATED)),
            // An overnight interval stays on its start day, unsplit.
            ("Mo 22:00-02:00", week(&[0], one(88, 8), 0)),
            // `(0, 0)` is the unused slot, so an empty interval takes none.
            ("00:00-00:00,08:00-12:00", week(&WEEK, one(32, 48), FLAG_TRUNCATED)),
            // A rule that cannot be stored is dropped and flagged; the rest stays.
            ("Mo-Fr 08:00-18:00; PH off", week(&WEEK[..5], one(32, 72), FLAG_TRUNCATED)),
            ("Mo-Fr 08:00-18:00; xyzzy", week(&WEEK[..5], one(32, 72), FLAG_TRUNCATED)),
            // A time off the quarter hour rounds to the nearest one and flags the schedule.
            ("Mo 08:07-18:00", week(&[0], one(32, 72), FLAG_TRUNCATED)),
            ("Mo 08:00-18:08", week(&[0], one(32, 73), FLAG_TRUNCATED)),
            ("Mo 08:15-24:00", week(&[0], one(33, 96), 0)),
            ("Mo 08:00-24:01", None),
            ("Mo 25:00-26:00", None),
            ("Mo 08:60-12:00", None),
            ("garbage;;", None),
            ("   ", None),
            ("sunrise-sunset", None),
        ];
        for (raw, expected) in rows {
            assert_eq!(parse(raw), expected, "{raw}");
        }
    }

    #[test]
    fn encode_blob_layout() {
        let blob = week(&[0], [(32, 72), (0, 0)], FLAG_TRUNCATED).unwrap().encode();
        assert_eq!(blob[0], FLAG_TRUNCATED, "flags byte");
        assert_eq!(blob[1..5], [32, 72, 0, 0], "Monday's two slots");
        assert!(blob[5..].iter().all(|&b| b == 0), "the other days are closed");
    }
}
