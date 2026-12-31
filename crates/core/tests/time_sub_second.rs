//! The sub-second instant: its rules of reading and writing, and its wire form, against values
//! that the GNU date 9.4 command gives (`date -u -d @<seconds> +%FT%T.%NZ`).
use ait_core::time::SubSecondTimestamp;

#[test]
fn an_instant_is_written_with_the_fewest_digits_that_keep_its_value() {
    for (read, written) in [
        ("2026-03-04T09:15:20.125Z", "2026-03-04T09:15:20.125Z"),
        ("2026-03-04T09:15:20.125000Z", "2026-03-04T09:15:20.125Z"),
        ("2026-03-04T09:15:20.000Z", "2026-03-04T09:15:20Z"),
        ("2026-03-04T09:15:20Z", "2026-03-04T09:15:20Z"),
        (
            "2026-03-04T09:15:20.000000001Z",
            "2026-03-04T09:15:20.000000001Z",
        ),
        (
            "2026-03-04T09:15:20.999999999Z",
            "2026-03-04T09:15:20.999999999Z",
        ),
    ] {
        let parsed = SubSecondTimestamp::parse(read);
        assert_eq!(
            parsed.as_ref().map(ToString::to_string).as_deref(),
            Ok(written),
            "{read}"
        );
    }
}

#[test]
fn the_nanoseconds_since_1970_agree_with_gnu_date() {
    let cases = [
        ("1970-01-01T00:00:00.000000001Z", 1_i128),
        ("1969-12-31T23:59:59.5Z", -500_000_000),
        ("2026-03-04T09:15:20.125Z", 1_772_615_720_125_000_000),
    ];
    for (text, nanoseconds) in cases {
        let parsed = SubSecondTimestamp::parse(text).expect("an instant");
        assert_eq!(parsed.unix_nanoseconds(), nanoseconds, "{text}");
    }
}

#[test]
fn a_text_in_another_form_or_with_too_many_digits_is_refused() {
    for text in [
        "2026-03-04T09:15:20.125+01:00",
        "2026-03-04T09:15:20.Z",
        "2026-03-04T09:15:20.1234567890Z",
        "2026-03-04T09:15:20.12x4Z",
        "2026-03-04T09:15:20.125",
        "2026-03-04 09:15:20.125Z",
        "2025-02-29T00:00:00.5Z",
        "2026-03-04T24:00:00.5Z",
    ] {
        assert!(
            SubSecondTimestamp::parse(text).is_err(),
            "{text:?} was read"
        );
    }
}

#[test]
fn milliseconds_since_1970_give_the_instant_that_gnu_date_gives() {
    for (milliseconds, expected) in [
        (1_794_808_868_456, "2026-11-16T06:01:08.456Z"),
        (0, "1970-01-01T00:00:00Z"),
        (-1, "1969-12-31T23:59:59.999Z"),
        (253_402_300_799_999, "9999-12-31T23:59:59.999Z"),
    ] {
        let written = SubSecondTimestamp::from_unix_milliseconds(milliseconds).map(|at| at.to_string());
        assert_eq!(written.as_deref(), Some(expected), "{milliseconds}");
    }
    assert_eq!(
        SubSecondTimestamp::from_unix_milliseconds(253_402_300_800_000),
        None
    );
}

#[test]
fn serde_reads_and_writes_the_same_text_as_display() {
    let at = SubSecondTimestamp::parse("2026-03-04T09:15:20.125000Z").expect("an instant");
    let json = serde_json::to_string(&at).expect("JSON");
    assert_eq!(json, "\"2026-03-04T09:15:20.125Z\"");
    let back: SubSecondTimestamp = serde_json::from_str(&json).expect("a time");
    assert_eq!(back, at);
    assert!(serde_json::from_str::<SubSecondTimestamp>("\"2026-03-04T09:15:20+01:00\"").is_err());
}

#[test]
fn instants_order_by_time_and_not_by_their_text() {
    // As text, "...20.5Z" sorts before "...20Z", because "." comes before "Z"; in time it is later.
    let whole = SubSecondTimestamp::parse("2026-03-04T09:15:20Z").expect("an instant");
    let half = SubSecondTimestamp::parse("2026-03-04T09:15:20.5Z").expect("an instant");
    assert!(whole < half);
}
