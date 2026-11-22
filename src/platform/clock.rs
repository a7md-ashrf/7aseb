use chrono::{Local, TimeZone, Utc};

use crate::domain::errors::{err_detail, AppResult};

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

pub fn format_time(ms: i64) -> String {
    local_from_ms(ms).format("%H:%M").to_string()
}

/// Business date used for receipt numbering: local midnight mode.
pub fn business_date(ms: i64) -> String {
    local_from_ms(ms).format("%Y%m%d").to_string()
}

/// UTC range for a local calendar day containing `ms`.
pub fn day_range_utc(ms: i64) -> (i64, i64) {
    let local = local_from_ms(ms);
    let start = local.date_naive().and_hms_opt(0, 0, 0).expect("midnight");
    let start_local = Local
        .from_local_datetime(&start)
        .single()
        .unwrap_or_else(|| Local.from_local_datetime(&start).earliest().expect("local"));
    let end_local = start_local
        .checked_add_signed(chrono::Duration::days(1))
        .unwrap_or(start_local);
    (start_local.timestamp_millis(), end_local.timestamp_millis())
}

pub fn return_deadline(created_at: i64, days: i64) -> i64 {
    created_at + days.clamp(0, 3650) * 24 * 60 * 60 * 1000
}

/// Report clock tampering only when time moved backwards by more than 60s.
/// Forward elapsed time between launches is normal and never an anomaly.
pub fn detect_clock_anomaly(last_seen: Option<i64>, now: i64) -> Option<String> {
    let last = last_seen?;
    let delta = now - last;
    if delta < -60_000 {
        Some(format!(
            "clock moved backwards by {} ms since last recorded activity",
            -delta
        ))
    } else {
        None
    }
}

pub fn parse_date_start(input: &str) -> AppResult<i64> {
    let date = chrono::NaiveDate::parse_from_str(input.trim(), "%Y-%m-%d")
        .or_else(|_| chrono::NaiveDate::parse_from_str(input.trim(), "%d/%m/%Y"))
        .map_err(|_| err_detail("error.invalid_date", input.to_string()))?;
    let naive = date.and_hms_opt(0, 0, 0).expect("midnight");
    let local = Local
        .from_local_datetime(&naive)
        .single()
        .ok_or_else(|| err_detail("error.invalid_date", input.to_string()))?;
    Ok(local.timestamp_millis())
}

pub fn parse_date_end(input: &str) -> AppResult<i64> {
    let start = parse_date_start(input)?;
    Ok(start + 24 * 60 * 60 * 1000)
}

#[cfg(test)]
mod tests {
    use super::detect_clock_anomaly;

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
}
