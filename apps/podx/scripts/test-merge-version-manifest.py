#!/usr/bin/env python3
"""Executable regression tests for the release-manifest merge script."""

import json
import os
import subprocess
import sys
from pathlib import Path


SCRIPT = Path(__file__).with_name("merge-version-manifest.py")


def run_merge(current: dict, *, version: str, channel: str, caddy: str, dragonfly: str = "v1.39.0", digest: str | None = None) -> dict:
    env = os.environ | {
        "VERSION": version,
        "CHANNEL": channel,
        "CADDY_TAG": caddy,
        "DRAGONFLY_TAG": dragonfly,
    }
    if digest is not None:
        env["DIGEST"] = digest
    result = subprocess.run(
        [sys.executable, str(SCRIPT)],
        input=json.dumps(current),
        text=True,
        capture_output=True,
        env=env,
        check=True,
    )
    return json.loads(result.stdout)


def test_stable_updates_root_mirror_without_touching_a_newer_next() -> None:
    doc = run_merge(
        {
            "version": "v0.1.21",
            "channels": {"next": {"version": "v0.1.23-next.1"}},
        },
        version="v0.1.22",
        channel="stable",
        caddy="2.11.4",
    )
    assert doc["version"] == "v0.1.22"
    assert doc["channels"]["stable"]["version"] == "v0.1.22"
    assert doc["channels"]["stable"]["caddy"]["tag"] == "2.11.4"
    assert doc["channels"]["stable"]["dragonfly"]["tag"] == "v1.39.0"
    assert doc["channels"]["next"] == {"version": "v0.1.23-next.1"}


def test_stable_replaces_next_unless_next_is_newer() -> None:
    digest = "sha256:" + "b" * 64
    for old in ("v0.1.22-next.12", "v0.1.9", "v0.1.22"):
        doc = run_merge(
            {"channels": {"next": {"version": old, "digest": "sha256:" + "a" * 64}}},
            version="v0.1.22",
            channel="stable",
            caddy="2.11.4",
            digest=digest,
        )
        assert doc["channels"]["next"] == doc["channels"]["stable"], old
        assert doc["channels"]["next"]["digest"] == digest


def test_next_preserves_stable_and_root_mirror() -> None:
    doc = run_merge(
        {"version": "v0.1.22", "channels": {"stable": {"version": "v0.1.22", "caddy": {"tag": "2.11.4"}}}},
        version="v0.1.23-next.2",
        channel="next",
        caddy="2.12.0",
    )
    assert doc["version"] == "v0.1.22"
    assert doc["channels"]["stable"]["version"] == "v0.1.22"
    assert doc["channels"]["next"]["version"] == "v0.1.23-next.2"
    assert doc["channels"]["next"]["caddy"]["tag"] == "2.12.0"
    assert doc["channels"]["next"]["dragonfly"]["tag"] == "v1.39.0"


def test_merge_preserves_unknown_document_and_channel_fields() -> None:
    doc = run_merge(
        {
            "notes": "keep me",
            "channels": {"stable": {"url": "https://example.test/stable"}},
        },
        version="v0.1.22",
        channel="stable",
        caddy="2.11.4",
    )
    assert doc["notes"] == "keep me"
    assert doc["channels"]["stable"]["url"] == "https://example.test/stable"


def test_rejects_missing_or_invalid_channel() -> None:
    for channel in ("", "preview"):
        result = subprocess.run(
            [sys.executable, str(SCRIPT)],
            input="{}",
            text=True,
            capture_output=True,
            env=os.environ | {"VERSION": "v0.1.22", "CHANNEL": channel, "CADDY_TAG": "2.11.4", "DRAGONFLY_TAG": "v1.39.0"},
        )
        assert result.returncode == 1
        assert result.stderr == "CHANNEL must be stable or next\n"

def test_rejects_corrupt_or_non_object_current_manifest() -> None:
    for current in ("{broken", "[]", "null"):
        result = subprocess.run(
            [sys.executable, str(SCRIPT)],
            input=current,
            text=True,
            capture_output=True,
            env=os.environ | {"VERSION": "v0.1.22", "CHANNEL": "stable", "CADDY_TAG": "2.11.4", "DRAGONFLY_TAG": "v1.39.0"},
        )
        assert result.returncode == 1
        assert result.stderr.startswith("current manifest ")


def test_rejects_missing_or_latest_core_tags() -> None:
    for caddy in ["", "latest"]:
        result = subprocess.run(
            [sys.executable, str(SCRIPT)],
            input="{}",
            text=True,
            capture_output=True,
        env=os.environ | {"VERSION": "v0.1.22", "CHANNEL": "stable", "CADDY_TAG": caddy, "DRAGONFLY_TAG": "v1.39.0"},
        )
        assert result.returncode == 1


def test_publishes_a_valid_digest_and_rejects_a_bad_one() -> None:
    digest = "sha256:" + "a" * 64
    doc = run_merge({}, version="v0.1.22", channel="stable", caddy="2.11.4", digest=digest)
    assert doc["channels"]["stable"]["digest"] == digest

    # No digest env -> no digest key (falls back to the mutable tag).
    doc = run_merge({}, version="v0.1.22", channel="stable", caddy="2.11.4")
    assert "digest" not in doc["channels"]["stable"]

    for bad in ("not-a-digest", "sha256:short", "sha256:" + "g" * 64, "v0.1.22"):
        result = subprocess.run(
            [sys.executable, str(SCRIPT)],
            input="{}",
            text=True,
            capture_output=True,
            env=os.environ | {"VERSION": "v0.1.22", "CHANNEL": "stable", "CADDY_TAG": "2.11.4", "DRAGONFLY_TAG": "v1.39.0", "DIGEST": bad},
        )
        assert result.returncode == 1, bad


def main() -> int:
    tests = [
        test_stable_updates_root_mirror_without_touching_a_newer_next,
        test_stable_replaces_next_unless_next_is_newer,
        test_next_preserves_stable_and_root_mirror,
        test_merge_preserves_unknown_document_and_channel_fields,
        test_rejects_missing_or_invalid_channel,
        test_rejects_corrupt_or_non_object_current_manifest,
        test_rejects_missing_or_latest_core_tags,
        test_publishes_a_valid_digest_and_rejects_a_bad_one,
    ]
    for test in tests:
        test()
        print(f"PASS {test.__name__}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
