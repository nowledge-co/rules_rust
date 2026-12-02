"""Ensure the opt-in launcher preserves native Rust providers and defaults."""

load("@bazel_skylib//lib:unittest.bzl", "analysistest", "asserts")
load("//rust:rust_common.bzl", "rust_common")

def _native_provider_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    binary = target[rust_common.crate_info].output
    default = target[DefaultInfo]
    asserts.equals(env, [binary], default.files.to_list())
    asserts.true(env, binary in default.default_runfiles.files.to_list())
    expected = binary.basename[:-4] + ".shard_runner.exe" if binary.basename.endswith(".exe") else binary.basename + ".shard_runner"
    asserts.equals(env, expected, default.files_to_run.executable.basename)
    asserts.equals(env, binary.basename, target[RunEnvironmentInfo].environment["RULES_RUST_SHARD_BINARY"])
    return analysistest.end(env)

native_provider_test = analysistest.make(_native_provider_test_impl)

def _unwrapped_test_impl(ctx):
    env = analysistest.begin(ctx)
    target = analysistest.target_under_test(env)
    asserts.equals(env, target[rust_common.crate_info].output, target[DefaultInfo].files_to_run.executable)
    asserts.false(env, "RULES_RUST_SHARD_BINARY" in target[RunEnvironmentInfo].environment)
    return analysistest.end(env)

unwrapped_test = analysistest.make(_unwrapped_test_impl)

def _custom_harness_refusal_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.expect_failure(env, "experimental_enable_sharding requires use_libtest_harness")
    return analysistest.end(env)

custom_harness_refusal_test = analysistest.make(
    _custom_harness_refusal_impl,
    expect_failure = True,
)

def _coverage_refusal_impl(ctx):
    env = analysistest.begin(ctx)
    asserts.expect_failure(env, "experimental_enable_sharding does not yet support coverage")
    return analysistest.end(env)

coverage_refusal_test = analysistest.make(
    _coverage_refusal_impl,
    expect_failure = True,
    config_settings = {"//command_line_option:collect_code_coverage": True},
)
