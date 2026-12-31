//! The one read of the wall clock, against the machine's own `date`, which this test does not
//! build. It starts a process, so it is of the tier process.

/// The one read of the wall clock agrees with the machine's `date` to within a second
/// each side, and its nanoseconds lie within the second.
#[test]
fn the_wall_clock_is_the_machines_time_to_the_second() {
    let date = |format: &str| {
        let out = std::process::Command::new("date")
            .args(["-u", format])
            .output()
            .expect("date runs");
        String::from_utf8(out.stdout)
            .expect("date writes text")
            .trim()
            .parse::<i64>()
            .expect("date writes seconds")
    };
    let before = date("+%s");
    let (second, nanoseconds) = ait_process::clock::wall_clock().expect("the clock is set after 1970");
    let after = date("+%s");
    assert!(
        (before..=after).contains(&second.unix_seconds()),
        "{before} <= {second} <= {after}"
    );
    assert!(nanoseconds < 1_000_000_000);
}
