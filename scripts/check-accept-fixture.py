#!/usr/bin/env python3
"""Validate the committed, redacted Orca worktree-list response fixture."""

import json
import re
import sys
from pathlib import Path
from urllib.parse import urlparse

REQUIRED = ("id", "displayName", "path", "head", "branch")
SECRET_PATTERNS = (
    re.compile(r"-----BEGIN (?:OPENSSH |RSA |EC |DSA )?PRIVATE KEY-----", re.I),
    re.compile(r"\b(?:gh[pousr]_[A-Za-z0-9_]{12,}|github_pat_[A-Za-z0-9_]{12,}|glpat-[A-Za-z0-9_-]{12,}|sk-[A-Za-z0-9_-]{12,})\b", re.I),
    re.compile(r"\b(?:token|password|passwd|secret|credential)\s*[:=]\s*\S+", re.I),
)
HOME_PATH = re.compile(r"(?:^|[\s\"'])/(?:home|Users)/[^/\s\"']+", re.I)
REMOTE_SCHEME = re.compile(r"\b(?:https?|ssh|git)://", re.I)


def fail(message):
    raise ValueError(message)


def validate(value):
    if not isinstance(value, dict):
        fail("top-level response must be an object")
    if not isinstance(value.get("id"), str) or not value["id"]:
        fail("response id must be a non-empty string")
    if not isinstance(value.get("ok"), bool):
        fail("response ok must be boolean")
    result = value.get("result")
    if not isinstance(result, dict):
        fail("result must be an object")
    if not isinstance(result.get("truncated"), bool):
        fail("result.truncated must be boolean")
    worktrees = result.get("worktrees")
    if not isinstance(worktrees, list):
        fail("result.worktrees must be an array")
    for index, worktree in enumerate(worktrees):
        if not isinstance(worktree, dict):
            fail(f"worktrees[{index}] must be an object")
        for field in REQUIRED:
            if not isinstance(worktree.get(field), str) or not worktree[field]:
                fail(f"worktrees[{index}].{field} must be a non-empty string")
        if not worktree["path"].startswith("/"):
            fail(f"worktrees[{index}].path must preserve absolute-path semantics")
        if not worktree["branch"].startswith("refs/"):
            fail(f"worktrees[{index}].branch must preserve full-ref semantics")
    text = json.dumps(value, ensure_ascii=False)
    if HOME_PATH.search(text):
        fail("response contains a local home path or account name")
    if REMOTE_SCHEME.search(text):
        fail("response contains a remote URL")
    for pattern in SECRET_PATTERNS:
        if pattern.search(text):
            fail("response contains credential or private-key material")


def self_test():
    good = {
        "id": "synthetic-response", "ok": True,
        "result": {"truncated": True, "worktrees": [{
            "id": "synthetic-worktree", "displayName": "fixture", "path": "/workspace/fixture/repo",
            "head": "0" * 40, "branch": "refs/heads/main",
        }]},
    }
    validate(good)
    bad_cases = []
    malformed = json.loads(json.dumps(good)); malformed["result"]["truncated"] = "true"; bad_cases.append(malformed)
    malformed = json.loads(json.dumps(good)); del malformed["result"]["worktrees"][0]["head"]; bad_cases.append(malformed)
    for field, value in (("path", "/home/alice/private/repo"), ("comment", "token=synthetic-secret"), ("branch", "https://example.invalid/repo"), ("displayName", "-----BEGIN PRIVATE KEY-----")):
        malicious = json.loads(json.dumps(good)); malicious["result"]["worktrees"][0][field] = value; bad_cases.append(malicious)
    for candidate in bad_cases:
        try:
            validate(candidate)
        except ValueError:
            continue
        fail("negative self-test unexpectedly accepted a malformed or sensitive input")


def main():
    if len(sys.argv) != 2:
        print(f"usage: {Path(sys.argv[0]).name} <fixture.json>", file=sys.stderr)
        return 2
    try:
        self_test()
        fixture = json.loads(Path(sys.argv[1]).read_text(encoding="utf-8"))
        validate(fixture)
    except (OSError, json.JSONDecodeError, ValueError) as error:
        print(f"fixture check failed: {error}", file=sys.stderr)
        return 1
    print("fixture valid; structure, redaction, and synthetic negative cases passed")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
