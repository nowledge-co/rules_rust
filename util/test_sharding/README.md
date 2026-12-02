# Opt-in native test sharding (Nowledge fork)

This fork is based on rules_rust 0.75.0. It does not track a moving upstream
branch and does not replace Rust's libtest harness.

```starlark
rust_test(
    name = "tests",
    srcs = ["lib.rs"],
    experimental_enable_sharding = True,
    shard_count = 4,
)
```

The rule compiles one ordinary libtest binary and selects a Rust launcher as
its test executable only when explicitly enabled. The default output and
CrateInfo still refer to the original binary for linting and direct debugging.
The launcher asks libtest to list matching tests, assigns each UTF-8 name using
`u64::from_be_bytes(SHA256(name)[0..8]) % TEST_TOTAL_SHARDS`, and executes only
that shard with exact filters. Adding or filtering another test does not move
existing assignments. This is not duration-weighted scheduling.

Bazel owns the shard processes, resources, timeout and caching. On Unix the
launcher execs the original binary after listing, preserving signal semantics
and `current_exe()` in subprocess tests. Windows uses a child process and waits
for its exit status; debugger attachment and cancellation need separate Windows
qualification. The raw binary is available for direct debugging without an
extra launcher. This is not an in-process libtest implementation.

The launcher honors filters, skip and ignored selection, single-shard argument
passthrough, failure exit codes and the shard-status-file handshake. Empty
shards succeed without executing the complete suite. Unknown libtest options
fail explicitly in sharded mode; update the option table and tests when Rust
adds options. Arguments must be UTF-8 in sharded mode.

Custom harnesses and coverage are rejected when sharding is enabled. Use a
separate unwrapped target for coverage until the LLVM collector is qualified
against the original binary. No coverage success is implied by the smoke test.
Default-off targets keep the original behavior.

Validation targets:

- `//util/test_sharding:test_sharding_test`: parser, metadata and stable hash.
- `//test/test_sharding:integration_test`: real libtest inventory, execution,
  empty shards, skipped/ignored cases, failures and child identity.
- `//test/test_sharding:smoke_test`: actual native rust_test with four Bazel shards.

Consumers should pin a reviewed immutable fork SHA. Once equivalent upstream
support is available, qualify the same contracts and remove the fork delta.
