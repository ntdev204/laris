//! `now`: the date, time and machine (custom client tool).

use crate::args::object_schema;
use crate::names::NOW;
use crate::registry::LocalTool;
use serde_json::{Map, Value, json};

type Args = Map<String, Value>;

pub(crate) fn tool() -> LocalTool {
    LocalTool::new(
        NOW,
        "The current date and time (UTC), the time zone setting, and the operating system. Use it instead of guessing \
         the date.",
        object_schema(json!({}), &[]),
        false,
        false,
        |_args: &Args| {
            let seconds = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_secs());
            let (date, time, weekday) = civil(seconds);
            Ok(json!({
                "utc": format!("{date}T{time}Z"),
                "date": date,
                "weekday": weekday,
                "unix": seconds,
                "timezone": std::env::var("TZ").unwrap_or_default(),
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
            }))
        },
    )
}

/// (`YYYY-MM-DD`, `HH:MM:SS`, weekday) of a Unix time in UTC.
fn civil(seconds: u64) -> (String, String, &'static str) {
    let days = (seconds / 86_400) as i64;
    let rest = seconds % 86_400;
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    let names = [
        "Thursday",
        "Friday",
        "Saturday",
        "Sunday",
        "Monday",
        "Tuesday",
        "Wednesday",
    ];
    (
        format!("{year:04}-{month:02}-{day:02}"),
        format!(
            "{:02}:{:02}:{:02}",
            rest / 3600,
            rest % 3600 / 60,
            rest % 60
        ),
        names[(days.rem_euclid(7)) as usize],
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates_are_right() {
        assert_eq!(
            civil(0),
            ("1970-01-01".into(), "00:00:00".into(), "Thursday")
        );
        assert_eq!(civil(1_000_000_000).0, "2001-09-09");
        assert_eq!(
            civil(1_763_683_200),
            ("2025-11-21".into(), "00:00:00".into(), "Friday")
        );
        assert_eq!(civil(1_709_164_800).0, "2024-02-29");
    }
}
