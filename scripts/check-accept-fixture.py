#!/usr/bin/env python3
"""Validate the committed, redacted Orca worktree-list response fixture."""

import json
import re
import sys
from pathlib import Path

REQUIRED = ("id", "displayName", "path", "head", "branch")
SECRET_PATTERNS = (
    re.compile(r"-----BEGIN (?:OPENSSH |RSA |EC |DSA )?PRIVATE KEY-----", re.I),
    re.compile(r"\b(?:gh[pousr]_[A-Za-z0-9_]{12,}|github_pat_[A-Za-z0-9_]{12,}|glpat-[A-Za-z0-9_-]{12,}|sk-[A-Za-z0-9_-]{12,})\b", re.I),
    re.compile(r"\b(?:token|password|passwd|secret|credential)\s*[:=]\s*\S+", re.I),
)
HOME_PATH = re.compile(r"(?:^|[\s\"'])/(?:home|Users)/[^/\s\"']+", re.I)
REMOTE_SCHEME = re.compile(r"\b(?:https?|ssh|git)://", re.I)
REF = re.compile(r"^refs/.+")

def fail(message):
    raise ValueError(message)


def require_object(value, name):
    if not isinstance(value, dict):
        fail(f"{name} must be an object")


def validate(value):
    require_object(value, "top-level response")
    if not isinstance(value.get("id"), str) or not value["id"]:
        fail("response id must be a non-empty string")
    if not isinstance(value.get("ok"), bool):
        fail("response ok must be boolean")
    result = value.get("result")
    require_object(result, "result")
    if not isinstance(result.get("truncated"), bool):
        fail("result.truncated must be boolean")
    if result["truncated"]:
        fail("baseline worktree response must not be truncated")
    worktrees = result.get("worktrees")
    if not isinstance(worktrees, list):
        fail("result.worktrees must be an array")
    if "totalCount" in result and (not isinstance(result["totalCount"], int) or isinstance(result["totalCount"], bool) or result["totalCount"] < 0):
        fail("result.totalCount must be a non-negative integer")
    if "hostScope" in result:
        scope = result["hostScope"]
        require_object(scope, "result.hostScope")
        for field in ("hostIds", "omittedHostIds"):
            if field in scope and (not isinstance(scope[field], list) or not all(isinstance(item, str) for item in scope[field])):
                fail(f"result.hostScope.{field} must be an array of strings")
    for index, worktree in enumerate(worktrees):
        require_object(worktree, f"worktrees[{index}]")
        for field in REQUIRED:
            if not isinstance(worktree.get(field), str):
                fail(f"worktrees[{index}].{field} must be a string")
        path = worktree["path"]
        if not path.startswith("/") or "\\" in path or ".." in path.split("/"):
            fail(f"worktrees[{index}].path must be a normalized absolute path")
        repo_id, separator, id_path = worktree["id"].partition("::")
        if not separator or not repo_id or id_path != path:
            fail(f"worktrees[{index}].id must be repoId:: followed by its exact path")
        if not worktree["head"]:
            fail(f"worktrees[{index}].head must be non-empty")
        if worktree["branch"] and not REF.fullmatch(worktree["branch"]):
            fail(f"worktrees[{index}].branch must be empty or a full refs/... name")
    text = json.dumps(value, ensure_ascii=False)
    if HOME_PATH.search(text):
        fail("response contains a local home path or account name")
    if REMOTE_SCHEME.search(text):
        fail("response contains a remote URL")
    for pattern in SECRET_PATTERNS:
        if pattern.search(text):
            fail("response contains credential or private-key material")


def self_test():
    def row(branch="refs/heads/main"):
        path = "/workspace/fixture/repo"
        return {"id": f"synthetic-repo::{path}", "displayName": "fixture", "path": path,
                "head": "0" * 40, "branch": branch}

    good = {"id": "synthetic-response", "ok": True,
            "result": {"truncated": False, "worktrees": [row(), row("")],
                       "totalCount": 2,
                       "hostScope": {"hostIds": ["synthetic-host"], "omittedHostIds": []}}}
    validate(good)

    def rejects(name, mutate):
        candidate = json.loads(json.dumps(good))
        mutate(candidate)
        try:
            validate(candidate)
        except ValueError:
            return
        fail(f"negative self-test unexpectedly accepted {name}")

    rejects("truncated response", lambda c: c["result"].__setitem__("truncated", True))
    rejects("wrong truncated type", lambda c: c["result"].__setitem__("truncated", "false"))
    rejects("missing required field", lambda c: c["result"]["worktrees"][0].pop("head"))
    rejects("mismatched composite id", lambda c: c["result"]["worktrees"][0].__setitem__("id", "repo::/other/path"))
    rejects("malformed composite id", lambda c: c["result"]["worktrees"][0].__setitem__("id", "::/workspace/fixture/repo"))
    rejects("home path", lambda c: c["result"]["worktrees"][0].__setitem__("path", "/home/alice/private"))
    rejects("credential", lambda c: c["result"]["worktrees"][0].__setitem__("displayName", "token=synthetic-secret"))
    rejects("remote URL", lambda c: c["result"]["worktrees"][0].__setitem__("branch", "https://example.invalid/repo"))
    rejects("private key", lambda c: c["result"]["worktrees"][0].__setitem__("displayName", "-----BEGIN PRIVATE KEY-----"))
    rejects("malformed total count", lambda c: c["result"].__setitem__("totalCount", "2"))
    rejects("malformed host scope", lambda c: c["result"]["hostScope"].__setitem__("hostIds", "host"))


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
