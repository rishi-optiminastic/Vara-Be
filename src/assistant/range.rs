//! Date ranges the model asks for: "YYYY-MM-DD", inclusive, at most 120 days.

use chrono::{Duration, NaiveDate};

pub const MAX_DAYS: i64 = 120;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Range {
    pub start: NaiveDate,
    pub end: NaiveDate,
}

fn parse(s: Option<&str>, name: &str) -> Result<Option<NaiveDate>, String> {
    match s.map(str::trim).filter(|s| !s.is_empty()) {
        None => Ok(None),
        Some(v) => NaiveDate::parse_from_str(v, "%Y-%m-%d")
            .map(Some)
            .map_err(|_| format!("{name} must be a date like 2026-12-01")),
    }
}

/// Defaults to the last 30 days ending today.
pub fn resolve(start: Option<&str>, end: Option<&str>, today: NaiveDate) -> Result<Range, String> {
    let end = parse(end, "end_date")?.unwrap_or(today).min(today);
    let start = parse(start, "start_date")?.unwrap_or(end - Duration::days(29));
    if start > end {
        return Err("start_date must be on or before end_date".into());
    }
    if (end - start).num_days() >= MAX_DAYS {
        return Err(format!("A range can cover at most {MAX_DAYS} days"));
    }
    Ok(Range { start, end })
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn d(s: &str) -> NaiveDate {
        NaiveDate::parse_from_str(s, "%Y-%m-%d").unwrap()
    }

    #[test]
    fn defaults_and_limits() {
        let today = d("2026-12-29");
        assert_eq!(resolve(None, None, today), Ok(Range { start: d("2026-11-30"), end: today }));
        assert_eq!(resolve(Some("2026-12-01"), Some("2027-01-05"), today).unwrap().end, today);
        assert!(resolve(Some("2026-12-10"), Some("2026-12-01"), today).is_err());
        assert!(resolve(Some("2026-01-01"), None, today).is_err());
        assert!(resolve(Some("01/12/2026"), None, today).is_err());
        assert_eq!(resolve(Some(" "), Some(""), today).unwrap().start, d("2026-11-30"));
    }
}
