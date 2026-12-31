//! Run with --release. Warm process-start floor against the bounded supervisor, no private data.
use ait_process::{Bounds, End, Input, NativeRunner, Request, Runner};
use std::{
    collections::BTreeMap,
    process::Command,
    time::{Duration, Instant},
};

type Fault = Box<dyn std::error::Error>;

fn main() -> Result<(), Fault> {
    for sample in 0..6 {
        let (floor, expected) = floor()?;
        let report = NativeRunner.run(
            Request {
                program: "/bin/echo".into(),
                args: vec!["runner-floor".into()],
                cwd: "/".into(),
                environment: BTreeMap::new(),
                stdin: Input::Closed,
            },
            Bounds {
                deadline: Instant::now() + Duration::from_secs(1),
                grace: Duration::from_millis(20),
                settlement: Duration::from_millis(100),
                poll_interval: Duration::from_micros(100),
                stdout_limit: 1024,
                stderr_limit: 1024,
                stderr_tail: 128,
            },
            &|| false,
        );
        let finished = matches!(report.end, End::Finished(status) if status.success());
        let counted = report.stdout_bytes == u64::try_from(expected.len())?;
        if !(finished && counted && report.stdout == expected) {
            return Err("invalid Runner output".into());
        }
        let usage = report.usage.ok_or("missing native measurement")?;
        println!(
            "sample={sample} floor_us={} runner_us={} peak_resident_bytes={} user_us={} system_us={} disk_read_bytes={:?} disk_written_bytes={:?}",
            floor.as_micros(),
            report.elapsed.as_micros(),
            usage.peak_resident_bytes,
            usage.user.as_micros(),
            usage.system.as_micros(),
            usage.disk_read_bytes,
            usage.disk_written_bytes
        );
    }
    Ok(())
}

/// The floor: the same echo started by the standard library, with its time and its output.
fn floor() -> Result<(Duration, Vec<u8>), Fault> {
    let start = Instant::now();
    let output = Command::new("/bin/echo")
        .arg("runner-floor")
        .env_clear()
        .current_dir("/")
        .output()?;
    if !output.status.success() || output.stdout != b"runner-floor\n" {
        return Err("invalid floor output".into());
    }
    Ok((start.elapsed(), output.stdout))
}
