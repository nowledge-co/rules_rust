// Copyright 2026 The rules_rust Authors.
// SPDX-License-Identifier: Apache-2.0

//! Adapt the stable libtest CLI to Bazel's test sharding protocol.

use sha2::{Digest, Sha256};
use std::env;
use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::process::{self, Command};

const BINARY_ENV: &str = "RULES_RUST_SHARD_BINARY";
const VALUE_OPTIONS: &[&str] = &[
    "--logfile",
    "--test-threads",
    "--skip",
    "--color",
    "--format",
    "--shuffle-seed",
    "-Z",
];
const FLAG_OPTIONS: &[&str] = &[
    "--include-ignored",
    "--ignored",
    "--force-run-in-process",
    "--exclude-should-panic",
    "--test",
    "--bench",
    "--list",
    "--fail-fast",
    "--help",
    "--nocapture",
    "--no-capture",
    "--quiet",
    "--exact",
    "--show-output",
    "--report-time",
    "--ensure-time",
    "--shuffle",
    "-h",
    "-q",
];

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Debug, PartialEq)]
struct Arguments {
    options: Vec<(String, Option<String>)>,
    filters: Vec<String>,
}

impl Arguments {
    fn parse(args: &[OsString]) -> Result<Self> {
        let mut result = Self {
            options: Vec::new(),
            filters: Vec::new(),
        };
        let mut args = args.iter();
        while let Some(arg) = args.next() {
            let arg = arg
                .to_str()
                .ok_or("libtest arguments must be UTF-8 when sharding")?;
            if arg == "--" {
                for filter in args {
                    result.filters.push(
                        filter
                            .to_str()
                            .ok_or("libtest filters must be UTF-8")?
                            .to_owned(),
                    );
                }
                break;
            }
            if !arg.starts_with('-') {
                result.filters.push(arg.to_owned());
                continue;
            }
            let arg = if arg.starts_with("-Z") && arg.len() > 2 && !arg.starts_with("-Z=") {
                result
                    .options
                    .push(("-Z".to_owned(), Some(arg[2..].to_owned())));
                continue;
            } else {
                arg
            };
            let (name, inline) = arg
                .split_once('=')
                .map_or((arg, None), |(a, b)| (a, Some(b)));
            if VALUE_OPTIONS.contains(&name) {
                let value = match inline {
                    Some(value) => value,
                    None => args
                        .next()
                        .and_then(|v| v.to_str())
                        .ok_or_else(|| format!("missing value for {name}"))?,
                };
                result
                    .options
                    .push((name.to_owned(), Some(value.to_owned())));
            } else if FLAG_OPTIONS.contains(&name) && inline.is_none() {
                result.options.push((name.to_owned(), None));
            } else {
                return Err(format!("unsupported libtest option for sharding: {arg}").into());
            }
        }
        Ok(result)
    }

    fn has(&self, name: &str) -> bool {
        self.options.iter().any(|(key, _)| key == name)
    }

    fn without(&self, removed: &[&str]) -> Vec<String> {
        let mut args = Vec::new();
        for (key, value) in &self.options {
            if !removed.contains(&key.as_str()) {
                args.push(key.clone());
                args.extend(value.iter().cloned());
            }
        }
        args
    }
}

fn shard_index(name: &str, total: u64) -> u64 {
    let hash = Sha256::digest(name.as_bytes());
    u64::from_be_bytes(
        hash[..8]
            .try_into()
            .expect("SHA-256 has at least eight bytes"),
    ) % total
}

fn shard_metadata(total: Option<String>, index: Option<String>) -> Result<(u64, u64)> {
    let total = total.as_deref().unwrap_or("1").parse::<u64>()?;
    let index = index.as_deref().unwrap_or("0").parse::<u64>()?;
    if total == 0 || index >= total {
        return Err(format!("invalid shard index/count: {index}/{total}").into());
    }
    Ok((total, index))
}

// The binary and launcher are declared siblings. Resolve from argv[0], not
// current_exe(): Bazel's executable symlink points at the shared launcher.
fn test_binary() -> Result<PathBuf> {
    let path = env::var_os(BINARY_ENV).ok_or("missing RULES_RUST_SHARD_BINARY")?;
    let path = PathBuf::from(path);
    if path.is_absolute() {
        return Ok(path);
    }
    let launcher = PathBuf::from(env::args_os().next().ok_or("missing argv[0]")?);
    Ok(launcher
        .parent()
        .ok_or("launcher has no parent")?
        .join(path))
}

fn status_code(status: process::ExitStatus) -> i32 {
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        status
            .code()
            .unwrap_or_else(|| 128 + status.signal().unwrap_or(1))
    }
    #[cfg(not(unix))]
    {
        status.code().unwrap_or(1)
    }
}

fn execute(mut command: Command) -> Result<i32> {
    // Do not leak the launcher's private selector into nested test invocations.
    command.env_remove(BINARY_ENV);
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        Err(command.exec().into())
    }
    #[cfg(not(unix))]
    {
        Ok(status_code(command.status()?))
    }
}

fn run() -> Result<i32> {
    let binary = test_binary()?;
    let args: Vec<OsString> = env::args_os().skip(1).collect();
    let (total, index) = shard_metadata(
        env::var("TEST_TOTAL_SHARDS").ok(),
        env::var("TEST_SHARD_INDEX").ok(),
    )?;
    if let Some(path) = env::var_os("TEST_SHARD_STATUS_FILE") {
        fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
    }
    let mut command = Command::new(&binary);
    if total == 1 || args.iter().any(|arg| arg == "--help" || arg == "-h") {
        command.args(args);
        return execute(command);
    }
    let args = Arguments::parse(&args)?;
    let mut listing = Command::new(&binary);
    listing.args(args.without(&["--format", "--list", "--color", "--quiet", "-q"]));
    listing.args(["--list", "--format=terse", "--color=never", "--"]);
    listing.args(&args.filters);
    listing.env_remove(BINARY_ENV);
    let listing = listing.output()?;
    if !listing.status.success() {
        use std::io::Write;
        std::io::stderr().write_all(&listing.stderr)?;
        return Ok(status_code(listing.status));
    }
    let listing = String::from_utf8(listing.stdout)?;
    let mut selected = Vec::new();
    for line in listing.lines().filter(|line| !line.is_empty()) {
        let (name, kind) = line
            .rsplit_once(": ")
            .ok_or("unexpected libtest listing format")?;
        if kind != "test" && kind != "benchmark" {
            return Err("unexpected libtest listing entry".into());
        }
        if shard_index(name, total) == index {
            selected.push((name, kind));
        }
    }
    selected.sort_unstable();
    eprintln!(
        "Rust test shard {}/{}: {} selected cases",
        index + 1,
        total,
        selected.len()
    );
    if args.has("--list") {
        for (name, kind) in selected {
            println!("{name}: {kind}");
        }
        return Ok(0);
    }
    if selected.is_empty() {
        println!("\nrunning 0 tests\n\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n");
        return Ok(0);
    }
    // Listing already applied skips using the caller's matching semantics.
    // Reapplying them after --exact would change substring skip behavior.
    command.args(args.without(&["--skip", "--exact"]));
    command.args(["--exact", "--"]);
    command.args(selected.iter().map(|(name, _)| name));
    execute(command)
}

fn main() {
    match run() {
        Ok(code) => process::exit(code),
        Err(error) => {
            eprintln!("Rust test sharding: {error}");
            process::exit(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stable_sha256_partition() {
        assert_eq!(shard_index("alpha", 50), 24);
        assert_eq!(shard_index("beta", 50), 15);
        assert_eq!(shard_index("alpha", 1), 0);
    }

    #[test]
    fn invalid_metadata_is_rejected() {
        for (total, index) in [("0", "0"), ("2", "2"), ("2", "-1"), ("x", "0")] {
            assert!(shard_metadata(Some(total.into()), Some(index.into())).is_err());
        }
    }

    #[test]
    fn filters_and_option_values_stay_distinct() {
        let args = ["alpha", "--skip=beta", "--format", "json", "--", "-name"].map(OsString::from);
        let parsed = Arguments::parse(&args).unwrap();
        assert_eq!(parsed.filters, ["alpha", "-name"]);
        assert_eq!(parsed.without(&["--skip"]), ["--format", "json"]);
        assert!(Arguments::parse(&["--test-threads".into()]).is_err());
        assert!(Arguments::parse(&["--unknown".into()]).is_err());
    }
}
