"""Require executed test evidence, not only a successful launcher exit."""

import json
import sys
from pathlib import Path

TARGETS = {
    "//util/test_sharding:test_sharding_test",
    "//test/test_sharding:integration_test",
    "//test/test_sharding:smoke_test",
    "//test/test_sharding:native_provider_test",
    "//test/test_sharding:unwrapped_test",
    "//test/test_sharding:custom_harness_refusal_test",
    "//test/test_sharding:coverage_refusal_test",
}


def verify(events):
    passed = {
        event["id"]["testSummary"]["label"]
        for event in events
        if "testSummary" in event.get("id", {})
        and event.get("testSummary", {}).get("overallStatus") == "PASSED"
    }
    if passed != TARGETS:
        raise ValueError(f"Unexpected passing test inventory: {sorted(passed)}")
    shards = {
        event["id"]["testResult"].get("shard", 0)
        for event in events
        if event.get("id", {}).get("testResult", {}).get("label")
        == "//test/test_sharding:smoke_test"
        and event.get("testResult", {}).get("status") == "PASSED"
    }
    # BEP shard identifiers are one-based; TEST_SHARD_INDEX is zero-based.
    if shards != {1, 2, 3, 4}:
        raise ValueError(f"Missing native shard results: {sorted(shards)}")
    print("Verified seven passing targets and four native shard results")


if __name__ == "__main__":
    verify([json.loads(line) for line in Path(sys.argv[1]).read_text().splitlines()])
