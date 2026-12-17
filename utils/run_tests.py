#!/usr/bin/env python3
"""Minimal lit-style test runner for Velo language tests."""

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

EXPECT_ERROR = re.compile(r"EXPECT-ERROR:\s*([A-Za-z0-9_]+)")


def run_test(velo: str, path: Path) -> list[str]:
    errors: list[str] = []
    text = path.read_text(encoding="utf-8")
    expected = EXPECT_ERROR.findall(text)

    result = subprocess.run(
        [velo, "check", "--diagnostics=json", str(path)],
        capture_output=True,
        text=True,
    )

    try:
        payload = json.loads(result.stdout or "{}")
    except json.JSONDecodeError as exc:
        return [f"invalid JSON output: {exc}: {result.stdout!r}"]

    diagnostics = payload.get("diagnostics", [])
    codes = [d.get("code", "") for d in diagnostics]

    if expected:
        for code in expected:
            if code not in codes:
                errors.append(f"expected error {code}, got {codes}")
        if result.returncode == 0:
            errors.append("expected non-zero exit code")
    else:
        if codes:
            errors.append(f"unexpected diagnostics: {codes}")
        if result.returncode != 0:
            errors.append(f"expected exit code 0, got {result.returncode}")

    return errors


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--velo", required=True)
    parser.add_argument("--test-dir", required=True)
    args = parser.parse_args()

    test_dir = Path(args.test_dir)
    files = sorted(test_dir.rglob("*.vl"))
    if not files:
        print("no .vl tests found", file=sys.stderr)
        return 1

    failed = 0
    for path in files:
        errors = run_test(args.velo, path)
        relative = path.relative_to(test_dir)
        if errors:
            failed += 1
            print(f"FAIL {relative}")
            for error in errors:
                print(f"  {error}")
        else:
            print(f"PASS {relative}")

    total = len(files)
    print(f"\n{total - failed}/{total} language tests passed")
    return 1 if failed else 0


if __name__ == "__main__":
    sys.exit(main())
