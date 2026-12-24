"""Measure correctness and resource use for 0.2 specialization and match fixtures."""

import argparse
import os
from pathlib import Path
import subprocess
import tempfile

from acceptance import console


def fixture(root, name, program, imports=""):
    path = root / name
    console(path, program, imports)
    return path


def check(velo, path, command, expected_status=0, diagnostic=""):
    metrics = path / "time.txt"
    result = subprocess.run(
        ["/usr/bin/time", "--quiet", "-o", metrics, "-f", "elapsed=%e s peak_rss=%M KiB", velo, command],
        cwd=path, text=True, capture_output=True, timeout=120,
    )
    print(f"{path.name}: {command} -> {result.returncode}; {metrics.read_text().strip()}", flush=True)
    if result.returncode != expected_status or diagnostic not in result.stderr:
        raise AssertionError(result.stdout + result.stderr)


def pair(items):
    expression = items[-1]
    for item in reversed(items[:-1]):
        expression = f"({item}, {expression})"
    return expression


def main(velo, root):
    # Each edge increases type depth, but the call graph is finite.
    declarations = [
        f"fn Node{i}[T](Value: T) => Int {{ return Node{i + 1}([Value]); }}"
        for i in range(32)
    ]
    declarations.append("fn Node32[T](Value: T) => Int { return 7; }")
    declarations.append("fn Main() { CoreTesting.AssertEqual(Node0(0), 7); }")
    check(velo, fixture(root, "finite-specialization", "\n".join(declarations), "import CoreTesting;"), "Run")
    check(velo, fixture(root, "branching-specialization", """
        fn Expand[T](Value: T) { Expand((Value, Value)); }
        fn Main() { Expand(1); }
    """), "Check", 1, "E0354")

    # The first Some, if any, selects one of 48 arms. A final arm covers the
    # all-None tuple without overlapping any of the preceding arms.
    width = 48
    arms = [
        f"case {pair(['None'] * i + ['Some(Value)'] + ['_'] * (width - i - 1))} {{ return Value + {i}; }}"
        for i in range(width)
    ]
    fallback = f"case {pair(['None'] * width)} {{ return -1; }}"
    types = pair(["Option[Int]"] * width)
    actual = pair(["None"] * 23 + ["Some(7)"] + ["None"] * (width - 24))
    for name, branches, command, status, diagnostic in [
        ("nested-exhaustive", [*arms, fallback], "Run", 0, ""),
        ("nested-incomplete", arms, "Check", 1, "E0347"),
        ("nested-unreachable", [*arms, fallback, arms[23]], "Check", 1, "E0346"),
    ]:
        program = f"""
            fn Select(Value: {types}) => Int {{
                match Value {{ {" ".join(branches)} }}
            }}
            fn Main() {{ CoreTesting.AssertEqual(Select({actual}), 30); }}
        """
        check(velo, fixture(root, name, program, "import CoreTesting;"), command, status, diagnostic)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("velo", type=Path)
    parser.add_argument("--work-dir", type=Path)
    args = parser.parse_args()
    executable = args.velo.resolve(strict=True)
    os.environ.setdefault("VELO_RUNTIME_C", str(Path(__file__).resolve().parents[1] / "Sources/Runtime/runtime.c"))
    if args.work_dir is not None:
        directory = args.work_dir.resolve()
        directory.mkdir(parents=True)
        main(executable, directory)
    else:
        with tempfile.TemporaryDirectory(prefix="velo-02-stress-") as temporary:
            main(executable, Path(temporary))
