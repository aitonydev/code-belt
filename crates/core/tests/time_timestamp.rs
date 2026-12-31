//! Independent calendar oracles: GNU date 9.4 and Python 3.12 datetime for year 9999.
use ait_core::time::Timestamp;

const TIMES: [(&str, i64); 12] = [
    ("0000-01-01T00:00:00Z", -62_167_219_200),
    ("0000-02-29T00:00:00Z", -62_162_121_600),
    ("1969-12-31T23:59:59Z", -1),
    ("1970-01-01T00:00:00Z", 0),
    ("1999-12-31T23:59:59Z", 946_684_799),
    ("2000-02-29T00:00:00Z", 951_782_400),
    ("2000-02-29T23:59:59Z", 951_868_799),
    ("2024-02-29T12:00:00Z", 1_709_208_000),
    ("2026-12-31T23:59:59Z", 1_798_761_599),
    ("2100-02-28T00:00:00Z", 4_107_456_000),
    ("2100-03-01T00:00:00Z", 4_107_542_400),
    ("9999-12-31T23:59:59Z", 253_402_300_799),
];

#[test]
fn a_time_reads_and_writes_the_seconds_that_another_calendar_gives() {
    for (text, seconds) in TIMES {
        let time = Timestamp::parse(text);
        assert_eq!(time.map(Timestamp::unix_seconds), Ok(seconds), "{text}");
        let written = Timestamp::from_unix_seconds(seconds).map(|at| at.to_string());
        assert_eq!(written.as_deref(), Some(text));
    }
}

#[test]
fn a_time_in_another_form_or_on_no_day_of_the_calendar_is_refused() {
    for text in [
        "2026-11-18T09:30:00+00:00",
        "2026-11-18T09:30:00.5Z",
        "2026-11-18 09:30:00Z",
        "2026-11-18T09:30:00z",
        "2025-02-29T00:00:00Z",
        "2100-02-29T00:00:00Z",
        "2026-13-01T00:00:00Z",
        "2026-00-01T00:00:00Z",
        "2026-04-31T00:00:00Z",
        "2026-11-00T00:00:00Z",
        "2026-11-18T24:00:00Z",
        "2026-11-18T09:60:00Z",
        "2026-11-18T09:30:60Z",
        "+026-11-18T09:30:00Z",
        "-001-12-31T23:59:59Z",
        "10000-01-01T00:00:00Z",
        "",
    ] {
        assert!(Timestamp::parse(text).is_err(), "{text}");
    }
}

#[test]
fn an_instant_outside_the_years_0_to_9999_has_no_form() {
    assert_eq!(Timestamp::from_unix_seconds(-62_167_219_201), None);
    assert_eq!(Timestamp::from_unix_seconds(253_402_300_800), None);
    let last = Timestamp::from_unix_seconds(253_402_300_799);
    assert_eq!(last.and_then(|at| at.plus_seconds(1)), None);
    assert_eq!(last.and_then(|at| at.plus_seconds(i64::MAX)), None);
}

#[test]
fn seconds_until_a_later_instant_count_up_and_an_earlier_one_down() {
    let (Ok(early), Ok(late)) = (
        Timestamp::parse("2026-11-18T09:30:00Z"),
        Timestamp::parse("2026-11-18T09:35:00Z"),
    ) else {
        panic!("both times are of the one form");
    };
    assert_eq!(early.seconds_until(late), 300);
    assert_eq!(late.seconds_until(early), -300);
    assert_eq!(early.plus_seconds(300), Some(late));
    assert!(early < late);
}

#[test]
fn its_wire_form_is_its_text() {
    let time = Timestamp::parse("2000-02-29T23:59:59Z").ok();
    let wire = time.map(|at| serde_json::to_string(&at).ok());
    assert_eq!(wire.flatten().as_deref(), Some("\"2000-02-29T23:59:59Z\""));
    let read: Result<Timestamp, _> = serde_json::from_str("\"2000-02-30T00:00:00Z\"");
    assert!(read.is_err());
}
