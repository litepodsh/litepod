pub mod cookie;
pub mod http;
pub mod security;
pub mod totp;

pub(crate) fn now_secs() -> i64 {
    jiff::Timestamp::now().as_second()
}

pub(crate) fn now_ms() -> i64 {
    jiff::Timestamp::now().as_millisecond()
}

// Jiff also accepts compact dates, omitted seconds and bracketed zone names.
pub(crate) fn parse_rfc3339(value: &str) -> Option<jiff::Timestamp> {
    let (datetime, suffix) = value.as_bytes().split_at_checked(19)?;
    if datetime[4] != b'-' || datetime[7] != b'-' || datetime[13] != b':' || datetime[16] != b':' {
        return None;
    }
    let fraction = match suffix {
        [fraction @ .., b'Z' | b'z'] => fraction,
        [fraction @ .., b'+' | b'-', h, m, b':', _, _] if [*h, *m] <= *b"23" => fraction,
        _ => return None,
    };
    if !fraction.is_empty() {
        let digits = fraction.strip_prefix(b".")?;
        if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
    }
    value.parse().ok()
}

#[test]
fn rfc3339_requires_seconds_and_an_explicit_offset() {
    assert_eq!(
        parse_rfc3339("1970-01-01T01:00:00.123+01:00")
            .unwrap()
            .as_millisecond(),
        123
    );
    assert_eq!(
        parse_rfc3339("1970-01-01T00:00:00Z"),
        Some(jiff::Timestamp::UNIX_EPOCH)
    );
    assert!(parse_rfc3339("1970-01-01T00:00:00+24:00").is_none());
    assert!(parse_rfc3339("1970-01-01T00:00Z").is_none());
    assert!(parse_rfc3339("1970-01-01T00:00:00").is_none());
    assert!(parse_rfc3339("1970-01-01T00:00:00Z[UTC]").is_none());
}

const SQLITE_TIMESTAMP: &str = "%Y-%m-%d %H:%M:%S";

pub(crate) fn sqlite_timestamp(at: jiff::Timestamp) -> String {
    at.strftime(SQLITE_TIMESTAMP).to_string()
}

pub(crate) fn parse_sqlite_timestamp(value: &str) -> Result<jiff::Timestamp, jiff::Error> {
    let at = jiff::civil::DateTime::strptime(SQLITE_TIMESTAMP, value)?;
    jiff::tz::Offset::UTC.to_timestamp(at)
}

#[test]
fn sqlite_timestamps_are_utc_and_truncate_subseconds() {
    let at = "2024-03-01T01:02:03.456+02:00".parse().unwrap();
    let stored = sqlite_timestamp(at);
    assert_eq!(stored, "2024-02-29 23:02:03");
    assert_eq!(
        parse_sqlite_timestamp(&stored).unwrap().as_second(),
        at.as_second()
    );
    assert!(parse_sqlite_timestamp("2025-02-29 00:00:00").is_err());
    assert!(parse_sqlite_timestamp("2024-02-29 23:02:03Z").is_err());
}
