// Copyright 2026 The rules_rust Authors.
// SPDX-License-Identifier: Apache-2.0

fn record(name: &str) {
    if let Some(directory) = std::env::var_os("SHARD_TEST_RECORDS") {
        // create_new makes duplicate execution an observable failure.
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(std::path::Path::new(&directory).join(name))
            .unwrap();
    }
}

#[test]
fn alpha() {
    record("alpha");
}
#[test]
fn alpha_extended() {
    record("alpha_extended");
}
#[test]
fn beta() {
    record("beta");
}
#[test]
fn child_identity() {
    if std::env::var_os("SHARD_TEST_CHILD").is_some() {
        return;
    }
    let result = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "child_identity"])
        .env("SHARD_TEST_CHILD", "1")
        .output()
        .unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
    record("child_identity");
}
#[test]
#[ignore]
fn ignored_case() {
    record("ignored_case");
}
#[test]
#[ignore]
fn failure() {
    panic!("intentional failure");
}

#[cfg(unix)]
#[test]
#[ignore]
fn wait_for_termination() {
    let directory = std::env::var_os("SHARD_TEST_RECORDS").unwrap();
    std::fs::write(
        std::path::Path::new(&directory).join("pid"),
        std::process::id().to_string(),
    )
    .unwrap();
    loop {
        std::thread::sleep(std::time::Duration::from_secs(60));
    }
}
