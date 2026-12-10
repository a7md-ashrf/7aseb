use std::sync::{Mutex, OnceLock};
use std::time::Instant;

use chrono::{Local, TimeZone, Utc};

use crate::domain::errors::{err_detail, AppResult};

/// Wall/steady-time pair captured on first use. It lets the app notice a
/// forward wall-clock jump *while it is running*, which `last_seen_at` cannot
/// distinguish from ordinary elapsed time between launches.
static SESSION_ANCHOR: OnceLock<Mutex<(Instant, i64)>> = OnceLock::new();

/// Current UTC time in milliseconds.
pub fn now_ms() -> i64 {
    Utc::now().timestamp_millis()
}

pub fn local_from_ms(ms: i64) -> chrono::DateTime<Local> {
    match Local.timestamp_millis_opt(ms).single() {
        Some(dt) => dt,
        None => Utc
            .timestamp_millis_opt(ms)
            .single()
            .unwrap_or_else(|| Utc.timestamp_millis_opt(0).single().expect("epoch"))
            .with_timezone(&Local),
    }
}

/// dd/MM/yyyy HH:mm in local time.
pub fn format_datetime(ms: i64) -> String {
    local_from_ms(ms).format("%d/%m/%Y %H:%M").to_string()
}

/// Business date used for receipt numbering: local midnight mode.
pub fn business_date(ms: i64) -> String {
    local_from_ms(ms).format("%Y%m%d").to_string()
}

/// First representable local instant of a calendar date.
///
/// Some time zones skip midnight on a DST transition (for example Cairo on
/// 2026-04-24), so try the first few hours instead of assuming 00:00 exists.
fn local_day_start(date: chrono::NaiveDate) -> Option<chrono::DateTime<Local>> {
    for minutes in 0..=180 {
        let Some(naive) = date.and_hms_opt(minutes / 60, minutes % 60, 0) else {
            continue;
        };
        match Local.from_local_datetime(&naive) {
            chrono::LocalResult::Single(dt) => return Some(dt),
            chrono::LocalResult::Ambiguous(earliest, _) => return Some(earliest),
            chrono::LocalResult::None => continue,
        }
    }
    None
}

/// UTC range for a local calendar day containing `ms`.
///
/// The end is the first instant of the next calendar date, not a fixed
/// 24-hour offset, so 23- and 25-hour DST days are handled correctly.
pub fn day_range_utc(ms: i64) -> (i64, i64) {
    let local = local_from_ms(ms);
    let date = local.date_naive();
    let start = local_day_start(date)
        .unwrap_or_else(|| Local.from_utc_datetime(&date.and_hms_opt(0, 0, 0).unwrap_or_default()));
    let end = date
        .succ_opt()
        .and_then(local_day_start)
        .filter(|end| *end > start)
        .unwrap_or_else(|| start + chrono::Duration::hours(24));
    (start.timestamp_millis(), end.timestamp_millis())
}

pub fn return_deadline(created_at: i64, days: i64) -> i64 {
    let days = days.clamp(0, 3650);
    let window = days.checked_mul(24 * 60 * 60 * 1000).unwrap_or(i64::MAX);
    created_at.saturating_add(window)
}

/// Report clock tampering at startup only when time moved backwards by more
/// than 60s. Forward elapsed time between launches is normal and cannot be
/// distinguished from a tampered clock, so it is handled by the session guard.
pub fn detect_clock_anomaly(last_seen: Option<i64>, now: i64) -> Option<String> {
    let last = last_seen?;
    let delta = now.saturating_sub(last);
    if delta < -60_000 {
        Some(format!(
            "clock moved backwards by {} ms since last recorded activity",
            delta.unsigned_abs()
        ))
    } else {
        None
    }
}

/// Compare wall time against a steady clock captured at first use. Returns a
/// description when wall time jumps more than 5 minutes in either direction
/// during a running session. Audit-only: throttles still use wall time.
pub fn detect_session_clock_jump(now: i64) -> Option<String> {
    let anchor = SESSION_ANCHOR.get_or_init(|| Mutex::new((Instant::now(), now)));
    let mut guard = anchor.lock().ok()?;
    let (started, wall_at_start) = *guard;
    let elapsed_ms = i64::try_from(started.elapsed().as_millis()).unwrap_or(i64::MAX);
    let expected = wall_at_start.saturating_add(elapsed_ms);
    let delta = now.saturating_sub(expected);
    if delta.unsigned_abs() > 5 * 60 * 1000 {
        // AUD-12: re-anchor so a sleep-induced wall/steady divergence on macOS
        // (`mach_absolute_time` pauses during sleep) logs once, not on every
        // tick, and doesn't cascade. Audit-only; throttles still use wall time.
        *guard = (Instant::now(), now);
        Some(format!(
            "wall clock jumped {} ms relative to the steady clock during this session",
            delta
        ))
    } else {
        None
    }
}

pub fn parse_date_start(input: &str) -> AppResult<i64> {
    let date = chrono::NaiveDate::parse_from_str(input.trim(), "%Y-%m-%d")
        .or_else(|_| chrono::NaiveDate::parse_from_str(input.trim(), "%d/%m/%Y"))
        .map_err(|_| err_detail("error.invalid_date", input.to_string()))?;
    local_day_start(date)
        .map(|local| local.timestamp_millis())
        .ok_or_else(|| err_detail("error.invalid_date", input.to_string()))
}

/// Exclusive upper bound for a local calendar day.
pub fn parse_date_end(input: &str) -> AppResult<i64> {
    let start = parse_date_start(input)?;
    Ok(day_range_utc(start).1)
}

#[cfg(test)]
mod tests {
    use super::{
        day_range_utc, detect_clock_anomaly, detect_session_clock_jump, parse_date_end,
        parse_date_start, return_deadline,
    };

    #[test]
    fn date_end_uses_calendar_days_and_deadline_saturates() {
        let start = parse_date_start("2026-11-30").unwrap();
        assert_eq!(
            parse_date_end("2026-11-30").unwrap(),
            day_range_utc(start).1
        );
        assert_eq!(return_deadline(i64::MAX, 3), i64::MAX);
    }

    #[test]
    fn clock_anomaly_ignores_forward_time_and_detects_backward_jumps() {
        let t0 = 1_700_000_000_000i64;
        assert!(detect_clock_anomaly(None, t0).is_none());
        // Forward elapsed time between launches is normal, never an anomaly.
        assert!(detect_clock_anomaly(Some(t0), t0 + 10 * 60 * 1000).is_none());
        assert!(detect_clock_anomaly(Some(t0), t0 + 86_400_000).is_none());
        // Small backward jitter within 60s is tolerated.
        assert!(detect_clock_anomaly(Some(t0), t0 - 30_000).is_none());
        // Backward jumps beyond 60s are flagged.
        assert!(detect_clock_anomaly(Some(t0), t0 - 2 * 60 * 1000).is_some());
    }

    #[test]
    fn session_clock_jump_detects_a_forward_step() {
        let base = 1_700_000_000_000i64;
        // First call anchors the steady clock; small drift is not an anomaly.
        assert!(detect_session_clock_jump(base).is_none());
        assert!(detect_session_clock_jump(base + 30_000).is_none());
        assert!(detect_session_clock_jump(base + 6 * 60 * 1000).is_some());
    }
}
