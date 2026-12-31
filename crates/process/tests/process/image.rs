#[cfg(target_os = "linux")]
use std::{
    io::{BufRead, Read, Write},
    process::{Command, Stdio},
};

#[test]
#[cfg(target_os = "linux")]
fn fixture_process() {
    if std::env::var_os("AIT_PROCESS_IMAGE_FIXTURE").is_none() {
        return;
    }
    println!("image-ready");
    std::io::stdout().flush().expect("ready");
    let _ = std::io::stdin()
        .read(&mut [0_u8; 1])
        .expect("parent lifetime pipe");
}

#[test]
#[cfg(target_os = "linux")]
fn running_image_identity_matches_another_process_of_the_same_executable() {
    let mut child = Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", "image::fixture_process", "--nocapture"])
        .env("AIT_PROCESS_IMAGE_FIXTURE", "1")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("same executable");
    let mut output = std::io::BufReader::new(child.stdout.take().expect("output"));
    let mut line = String::new();
    while !line.contains("image-ready") {
        line.clear();
        assert!(output.read_line(&mut line).expect("ready") > 0);
    }
    let own = ait_process::executable_instance(std::process::id()).expect("own image");
    assert_eq!(
        ait_process::executable_instance(child.id()).expect("child image"),
        own
    );
    drop(child.stdin.take());
    assert!(child.wait().expect("reap").success());
}

#[test]
#[cfg(target_os = "linux")]
fn different_or_absent_running_images_do_not_match() {
    let mut child = Command::new("/bin/sh")
        .args(["-c", "read value"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .expect("different image");
    assert_ne!(
        ait_process::executable_instance(child.id()).expect("shell image"),
        ait_process::executable_instance(std::process::id()).expect("own image")
    );
    drop(child.stdin.take());
    child.wait().expect("reap shell");
    assert!(ait_process::executable_instance(u32::MAX).is_err());
}

#[test]
#[cfg(not(target_os = "linux"))]
fn only_the_own_image_is_reported() {
    assert!(ait_process::executable_instance(std::process::id()).is_ok());
    assert_eq!(
        ait_process::executable_instance(1)
            .expect_err("unqualified backend")
            .kind(),
        std::io::ErrorKind::Unsupported
    );
}
