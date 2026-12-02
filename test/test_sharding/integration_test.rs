// Copyright 2026 The rules_rust Authors.
// SPDX-License-Identifier: Apache-2.0

use std::collections::BTreeSet;
use std::env;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

fn runfile(variable: &str) -> PathBuf {
    let key = env::var(variable).unwrap();
    let files = runfiles::Runfiles::create().unwrap();
    files
        .rlocation_from(&key, "")
        .unwrap_or_else(|| panic!("missing runfile {key}"))
}

static NEXT: AtomicU64 = AtomicU64::new(0);

struct Harness {
    directory: PathBuf,
}

impl Harness {
    fn new() -> Self {
        let directory = env::var_os("TEST_TMPDIR")
            .map(PathBuf::from)
            .unwrap_or_else(env::temp_dir)
            .join(format!(
                "rust-shards-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
        fs::create_dir(&directory).unwrap();
        fs::create_dir(directory.join("records")).unwrap();
        Self { directory }
    }

    fn run(&self, count: &str, index: &str, args: &[&str]) -> Output {
        let binary = fs::canonicalize(runfile("SHARD_TEST_BINARY")).unwrap();
        Command::new(runfile("SHARD_TEST_LAUNCHER"))
            .args(args)
            .env("RULES_RUST_SHARD_BINARY", binary)
            .env("TEST_TOTAL_SHARDS", count)
            .env("TEST_SHARD_INDEX", index)
            .env(
                "TEST_SHARD_STATUS_FILE",
                self.directory.join(format!("status-{index}")),
            )
            .env("SHARD_TEST_RECORDS", self.directory.join("records"))
            .output()
            .unwrap()
    }

    fn all(&self, count: u64, args: &[&str]) -> Vec<Output> {
        (0..count)
            .map(|index| {
                let output = self.run(&count.to_string(), &index.to_string(), args);
                assert!(output.status.success(), "{output:?}");
                assert!(self.directory.join(format!("status-{index}")).exists());
                output
            })
            .collect()
    }

    fn records(&self) -> BTreeSet<String> {
        fs::read_dir(self.directory.join("records"))
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }
}

impl Drop for Harness {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.directory).unwrap();
    }
}

fn names(values: &[&str]) -> BTreeSet<String> {
    values.iter().map(|s| (*s).to_owned()).collect()
}

#[test]
fn complete_disjoint_execution_and_child_identity() {
    let h = Harness::new();
    h.all(4, &[]);
    assert_eq!(
        h.records(),
        names(&["alpha", "alpha_extended", "beta", "child_identity"])
    );
}

#[test]
fn empty_shards_do_not_execute_unfiltered_tests() {
    let h = Harness::new();
    let results = h.all(8, &["alpha", "--exact"]);
    assert_eq!(h.records(), names(&["alpha"]));
    assert_eq!(
        results
            .iter()
            .filter(|r| String::from_utf8_lossy(&r.stdout).contains("0 passed; 0 failed"))
            .count(),
        7
    );
}

#[test]
fn substring_skip_is_applied_before_exact_selection() {
    let h = Harness::new();
    h.all(3, &["alpha", "--skip", "extended"]);
    assert_eq!(h.records(), names(&["alpha"]));
}

#[test]
fn ignored_policy_is_preserved() {
    let h = Harness::new();
    h.all(
        3,
        &["--ignored", "--skip=failure", "--skip=wait_for_termination"],
    );
    assert_eq!(h.records(), names(&["ignored_case"]));
    let h = Harness::new();
    h.all(
        3,
        &[
            "--include-ignored",
            "--skip",
            "failure",
            "--skip=wait_for_termination",
        ],
    );
    assert_eq!(
        h.records(),
        names(&[
            "alpha",
            "alpha_extended",
            "beta",
            "child_identity",
            "ignored_case"
        ])
    );
}

#[test]
fn failure_status_is_preserved() {
    let h = Harness::new();
    let results: Vec<_> = (0..4)
        .map(|i| h.run("4", &i.to_string(), &["failure", "--ignored", "--exact"]))
        .collect();
    assert_eq!(
        results
            .iter()
            .filter(|r| r.status.code() == Some(101))
            .count(),
        1
    );
    assert_eq!(results.iter().filter(|r| r.status.success()).count(), 3);
}

#[test]
fn listing_is_complete_without_execution() {
    let h = Harness::new();
    let results = h.all(4, &["--list"]);
    let mut listed = BTreeSet::new();
    for r in results {
        for line in String::from_utf8(r.stdout).unwrap().lines() {
            assert!(listed.insert(line.to_owned()), "duplicate {line}");
        }
    }
    #[cfg(unix)]
    assert!(listed.remove("wait_for_termination: test"));
    assert_eq!(
        listed,
        names(&[
            "alpha: test",
            "alpha_extended: test",
            "beta: test",
            "child_identity: test",
            "failure: test",
            "ignored_case: test"
        ])
    );
    assert!(h.records().is_empty());
}

#[test]
fn single_shard_passes_arguments_through() {
    let h = Harness::new();
    h.all(1, &["--exact", "alpha", "--test-threads=1"]);
    assert_eq!(h.records(), names(&["alpha"]));
}

#[test]
fn invalid_metadata_fails_without_advertising_support() {
    let h = Harness::new();
    assert!(!h.run("2", "2", &[]).status.success());
    assert!(!h.directory.join("status-2").exists());
    assert!(h.records().is_empty());
}

#[cfg(unix)]
#[test]
fn cancellation_targets_original_test_process() {
    let h = Harness::new();
    let binary = fs::canonicalize(runfile("SHARD_TEST_BINARY")).unwrap();
    // A one-shard invocation still goes through the launcher's exec boundary.
    let mut child = Command::new(runfile("SHARD_TEST_LAUNCHER"))
        .args(["--ignored", "--exact", "wait_for_termination"])
        .env("RULES_RUST_SHARD_BINARY", binary)
        .env("TEST_TOTAL_SHARDS", "1")
        .env("TEST_SHARD_INDEX", "0")
        .env_remove("TEST_SHARD_STATUS_FILE")
        .env("SHARD_TEST_RECORDS", h.directory.join("records"))
        .stdout(std::process::Stdio::null())
        .spawn()
        .unwrap();
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    let marker = h.directory.join("records/pid");
    let mut observed = None;
    while std::time::Instant::now() < deadline {
        if let Ok(value) = fs::read_to_string(&marker) {
            if let Ok(pid) = value.parse::<u32>() {
                observed = Some(pid);
                break;
            }
        }
        if child.try_wait().unwrap().is_some() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let expected = child.id();
    let _ = child.kill();
    let status = child.wait().unwrap();
    assert_eq!(
        observed,
        Some(expected),
        "launcher must exec, not leave a child running"
    );
    assert!(!status.success());
}
